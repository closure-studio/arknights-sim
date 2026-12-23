use super::assembly::{Assembly, Parameters};
use super::blackboard::Blackboard;
use super::grant::{Grant, Holder};
use super::prefab::{Broken, PUSH, PassivePrefab, PrefabData};
use super::read::{self, Field, Result};
use super::skill::{LIFETIME, REMAINING_TIME, modifiers, number};
use super::{GameData, LoadError, Member, SkillCast};
use crate::engine::{Attribute, Buff, Modifier, Operation, PUSH_FORCES, PUSH_ZERO_INDEX};
use crate::entity::{Effect, HitBuff, Reach};
use crate::trace::token;
use serde_core::Deserializer;
use serde_core::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A buff that a talent puts on an operator for as long as it lasts.
#[derive(Clone)]
pub(crate) struct Passive {
    pub buff: Buff,
    pub effect: Option<Effect>,
    /// Whether it shares its key: of the buffs that do, only the first acts.
    pub grouped: bool,
}

/// AuraAbility: what an operator puts on every other one in `reach`.
pub(crate) struct Aura {
    pub reach: Reach,
    pub buffs: Vec<Passive>,
}

/// What one active talent does in a battle, besides what it attaches to the heals.
pub(crate) struct ActiveTalent {
    /// The mode of its operator that it lasts with; `None` lasts as long as the deployment.
    pub mode: Option<usize>,
    /// What it puts on its own operator.
    pub passives: Vec<Passive>,
    pub aura: Option<Aura>,
}

/// What the talents of one member do in a battle. Loading builds it and nothing changes it.
#[derive(Default)]
pub(super) struct Talents {
    /// Character._GetDefaultModeIndex 2B6C990: that of the last unlocked talent that names one.
    pub default_mode: usize,
    /// In the order of the talents, which is that of Character.OnInit 2B6926C.
    pub active: Vec<ActiveTalent>,
    /// What each of its heals puts on the target, in the order in which the talents attach it.
    pub attached: Vec<HitBuff>,
    /// Every buff of these and of the skill.
    pub grants: Vec<Grant>,
}

impl Talents {
    /// The active talents of `unit`, which is `m`. An error names the first thing in them that a run
    /// does not execute.
    pub fn read(
        prefabs: &PrefabData,
        m: &Member,
        unit: &Assembly<'_>,
        reach: impl Fn(&str) -> Result<Reach>,
        templates: &mut Templates,
        file: &Path,
    ) -> Result<Self> {
        let Parameters::Member(parameters) = &unit.parameters else {
            unreachable!("only a member has a squad entry")
        };
        let mut talents = Self::default();
        if let (Some(row), Some(skill)) = (&parameters.skill, &unit.skill) {
            let source = format!("{}.{}", m.character, row.board.source);
            let first = match &skill.cast {
                SkillCast::Buff(cast) => Some(&cast.buff),
                SkillCast::Attack { .. } => None,
            };
            let buffs = first.into_iter().chain(&unit.after);
            let grants = buffs.map(|buff| Grant::skill(buff, source.clone()));
            talents.grants.extend(grants);
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            for (hit, independent) in &unit.hits {
                match hit {
                    HitBuff::Push(_) => templates.push()?.map_err(fail)?,
                    HitBuff::Lasting { buff, .. } => {
                        let mut hit = Grant::new(buff, true, Holder::Enemies, source.clone());
                        hit.independent = *independent;
                        talents.grants.push(hit);
                        templates.empty()?.map_err(fail)?;
                    }
                }
            }
            if unit.after.is_some() {
                templates.empty()?.map_err(fail)?;
            }
        }
        let source = format!("{}._commonAbilities", m.character);
        for Passive { buff, grouped, .. } in prefabs.commons(&m.character) {
            let own = Grant::new(buff, *grouped, Holder::Own, source.clone());
            talents.grants.push(own);
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            templates.empty()?.map_err(fail)?;
        }
        let known = prefabs.graph(&m.character)?.talents.iter();
        for (definition, prefab) in known.zip(prefabs.talents(&m.character)) {
            let Some(candidate) = parameters.keyed(&definition.key).next() else {
                continue;
            };
            talents.default_mode = definition.default_mode.unwrap_or(talents.default_mode);
            let mut active = unit.talents.iter();
            let Some(talent) = active.find(|t| t.definition.path_id == definition.path_id) else {
                continue;
            };
            let fail = |(field, rule): Broken| {
                m.reject(file, &format!("{} {field}", candidate.board.source), rule)
            };
            let range = candidate.range_id.as_deref().filter(|id| !id.is_empty());
            let prefab = match (prefab, range) {
                (Ok(prefab), Some(_)) if prefab.aura.is_none() => {
                    return Err(fail(("rangeId".into(), "require none")));
                }
                (Ok(prefab), _) => prefab,
                (Err(broken), _) => return Err(fail(broken.clone())),
            };
            let mut board = Blackboard::default();
            for entry in &talent.received {
                board.put(entry.key.clone(), entry.value.clone());
            }
            let source = &candidate.board.source;
            let mut read = |prefabs: &[PassivePrefab], holder| {
                let read = |p: &PassivePrefab| {
                    let passive = passive(p, holder, &board, templates, &fail)?;
                    let grant = |buff, grouped, holder| {
                        Grant::new(buff, grouped, holder, source.to_string())
                    };
                    let mut given = grant(&passive.buff, passive.grouped, holder);
                    given.independent = p.buff.independent;
                    talents.grants.push(given);
                    if let Some(Effect::Counter(buff)) = &passive.effect {
                        talents.grants.push(grant(buff, true, Holder::Enemies));
                    }
                    Ok(passive)
                };
                prefabs.iter().map(read).collect::<Result<Vec<_>>>()
            };
            let attached = read(&prefab.attached, Holder::Healed)?.into_iter();
            let hit = |Passive { buff, effect, .. }| HitBuff::Lasting {
                buff,
                effect,
                attached: true,
            };
            talents.attached.extend(attached.map(hit));
            let passives = read(&prefab.passives, Holder::Own)?;
            let aura = prefab.aura.as_ref().map(|buffs| {
                let range = range.ok_or_else(|| fail(("rangeId".into(), "require a range key")))?;
                Ok(Aura {
                    reach: reach(range)?,
                    buffs: read(buffs, Holder::Others)?,
                })
            });
            let aura = aura.transpose()?;
            let mode = definition.mode;
            let mut auras = talents.active.iter().filter(|other| other.aura.is_some());
            if aura.is_some() && auras.any(|other| other.mode == mode) {
                return Err(fail(("AuraAbility".into(), "require one aura per mode")));
            }
            talents.active.push(ActiveTalent {
                mode,
                passives,
                aura,
            });
        }
        Ok(talents)
    }
}

/// The buff of `prefab` for `holder` with the `board` of its talent (273F160).
fn passive(
    prefab: &PassivePrefab,
    holder: Holder,
    board: &Blackboard,
    templates: &mut Templates,
    fail: &dyn Fn(Broken) -> LoadError,
) -> Result<Passive> {
    let key = &prefab.buff.key;
    let own;
    let board = if prefab.addressed {
        own = board.talent(key);
        &own
    } else {
        board
    };
    if board.get(REMAINING_TIME).is_some() {
        let field = format!("blackboard[{REMAINING_TIME}]");
        return Err(fail((field, "require no such entry")));
    }
    let limited = holder == Holder::Healed;
    let lifetime = limited.then(|| number(board, "duration", prefab.lifetime));
    let template = templates.get(&prefab.template)?;
    let effect = effect(&prefab.template, template, board).map_err(fail)?;
    if let Some(Effect::Counter(_)) = &effect {
        // The source of the new buff is that of this one (2749B78), which a run does not keep.
        if holder != Holder::Own {
            let rule = "require no CreateBuff on a buff for another unit";
            return Err(fail((format!("template {}", prefab.template), rule)));
        }
        templates.empty()?.map_err(fail)?;
    }
    let buff = Buff {
        key: key.clone(),
        lifetime: lifetime.transpose().map_err(fail)?,
        modifiers: modifiers(&prefab.buff.modifiers, board).map_err(fail)?,
        flags: Vec::new(),
    };
    if buff.is_over() {
        return Err(fail(("duration".into(), LIFETIME)));
    }
    Ok(Passive {
        buff,
        effect,
        grouped: prefab.grouped,
    })
}

/// A field below a node, the only JSON that a run executes in it, and the rule.
type Want = (&'static str, &'static str, &'static str);
macro_rules! wants {
    ($($field:literal: $json:literal),+ $(,)?) => {
        &[$(($field, $json, concat!("require ", $json))),+]
    };
}

/// What reads the nodes of an event.
type Read = fn(&Nodes<'_>, &Blackboard) -> std::result::Result<Effect, Broken>;
/// The classes of the nodes that a run executes together, by their event. A node that returns false
/// ends the list (3377290).
const LISTS: &[(&str, &[&str], Read)] = &[
    ("ON_TAKE_DAMAGE", &["Evade"], evade),
    ("ON_TAKE_DAMAGE", &["VertifyTarget", "CreateBuff"], counter),
    (
        "ON_CALCULATE_DAMAGE",
        &["IfTarget", "AtkScaleUp"],
        scale_on_flyer,
    ),
];

struct Nodes<'a> {
    path: String,
    list: &'a [Value],
}

impl Nodes<'_> {
    fn field(&self, node: usize, field: &str) -> String {
        format!("{}[{node}].{field}", self.path)
    }

    fn get(&self, node: usize, field: &str) -> &Value {
        let value = self.list[node].pointer(&format!("/{}", field.replace('.', "/")));
        value.unwrap_or(&Value::Null)
    }

    fn require(&self, node: usize, wants: &[Want]) -> std::result::Result<(), Broken> {
        let broken = |want: &&Want| {
            let json = self.get(node, want.0).to_string();
            json != want.1
        };
        let broken = wants.iter().find(broken);
        broken.map_or(Ok(()), |&(field, _, rule)| {
            Err((self.field(node, field), rule))
        })
    }

    fn number(&self, node: usize, field: &str) -> std::result::Result<f32, Broken> {
        let number = self.get(node, field).as_f64();
        let number = number.ok_or_else(|| (self.field(node, field), "require a number"))?;
        Ok(number as f32)
    }
}

/// The template `name` with its events and their path.
type Events<'a> = (&'a Value, &'a Map<String, Value>, String);
fn events<'a>(name: &str, template: Option<&'a Value>) -> std::result::Result<Events<'a>, Broken> {
    let path = format!("template {name}");
    let events = format!("{path}.eventToActions");
    let template = template.ok_or((path, "require a template of this name"))?;
    let list = template["eventToActions"].as_object();
    let list = list.ok_or_else(|| (events.clone(), "require an object"))?;
    Ok((template, list, events))
}

/// What the template `name` does to a buff with this `board`.
fn effect(
    name: &str,
    template: Option<&Value>,
    board: &Blackboard,
) -> std::result::Result<Option<Effect>, Broken> {
    let (template, list, events) = events(name, template)?;
    let mut effect = None;
    for (event, nodes) in list {
        let path = format!("{events}.{event}");
        if effect.is_some() {
            return Err((path, "require one event"));
        }
        let known = LISTS.iter().filter(|(on, ..)| on == event);
        let nodes = nodes.as_array().filter(|_| known.clone().next().is_some());
        let rule = "require only ON_TAKE_DAMAGE or ON_CALCULATE_DAMAGE";
        let list = nodes.ok_or((path.clone(), rule))?;
        let nodes = Nodes { path, list };
        let fits = |classes: &[&str]| {
            let same = |(node, class): (&Value, &&str)| {
                node["$type"] == format!("Torappu.Battle.Action.Nodes+{class}, Assembly-CSharp")
            };
            let pairs = list.iter().zip(classes);
            pairs.take_while(|&pair| same(pair)).count()
        };
        let whole = |&(_, classes, _): &&(_, &[&str], _)| {
            classes.len() == list.len() && fits(classes) == list.len()
        };
        let Some((.., read)) = known.clone().find(whole) else {
            let first = known.map(|(_, classes, _)| fits(classes)).max();
            let field = nodes.field(first.unwrap_or_default(), "$type");
            let rule = "require Evade, VertifyTarget and CreateBuff, or IfTarget and AtkScaleUp";
            return Err((field, rule));
        };
        effect = Some(read(&nodes, board)?);
    }
    if template["onEventPriority"] != "DEFAULT" {
        return Err((
            format!("template {name}.onEventPriority"),
            "require DEFAULT",
        ));
    }
    Ok(effect)
}

fn evade(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Effect, Broken> {
    nodes.require(0, wants! { "_applyWayFilter": "\"ALL\"" })?;
    let (physical, arts) = match nodes.get(0, "_damageMask").as_str() {
        Some("PHYSICAL") => (true, false),
        Some("MAGICAL") => (false, true),
        Some("PHYSICAL_AND_MAGICAL") => (true, true),
        _ => {
            let rule = "require PHYSICAL, MAGICAL or PHYSICAL_AND_MAGICAL";
            return Err((nodes.field(0, "_damageMask"), rule));
        }
    };
    Ok(Effect::Evade {
        physical,
        arts,
        probability: number(board, "prob", 0.)?,
    })
}

/// Not listed is what native reads only under a listed field: IfTarget 32E4734 and AtkScaleUp
/// 32285D8.
fn scale_on_flyer(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Effect, Broken> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_motionMask": "\"FLY_ONLY\"",
        "_checkTargetAlive": "false",
        "_checkApplyWay": "false",
        "_checkTargetUnitType": "false",
        "_checkTargetFree": "false",
        "_checkMotionTargetFree": "false",
    };
    nodes.require(0, wants)?;
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterProjectileKey": "\"\"",
        "_cancelIfAtkScaleZero": "false",
        "_overwriteAtkScale": "false",
        "_atkScaleKey": "\"atk_scale\"",
    };
    nodes.require(1, wants)?;
    let default = nodes.number(1, "_defaultValue")?;
    Ok(Effect::ScaleOnFlyer(number(board, "atk_scale", default)?))
}

/// Not listed is what only effects, sounds and the previews read, and what native reads only under a
/// listed field: VertifyTarget 32F6DDC, TargetOptions 2B25538 and CreateBuff 31B13F0. The triggers
/// of the buff run nothing, for its template is empty.
fn counter(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Effect, Broken> {
    let wants = wants! {
        "_source": "\"MODIFIER_TARGET\"",
        "_target": "\"MODIFIER_SOURCE\"",
        "_targetOptions.targetSide": "\"ENEMY\"",
        "_targetOptions.targetMotion": "\"ALL\"",
        "_targetOptions.targetCategory": "\"DEFAULT\"",
        "_targetOptions.enableAdvancedOptions": "true",
        "_targetOptions.ignoreTargetFree": "false",
        "_targetOptions.excludeSomeAbnormalFlags": "false",
        "_targetOptions.containSomeAbnormalFlags": "false",
        "_targetOptions.excludedBuffKeys": "null",
        "_targetOptions.purposeMask": "\"NONE\"",
        "_targetOptions.professionMask": "\"NONE\"",
        "_targetOptions.checkUnitType": "false",
    };
    nodes.require(0, wants)?;
    let wants = wants! {
        "_buffOwner": "\"MODIFIER_SOURCE\"",
        "_useSpecialBuffSource": "false",
        "_isDerivedBuff": "false",
        "_buff.attributes.abnormalFlags": "[]",
        "_buff.attributes.abnormalImmunes": "[]",
        "_buff.attributes.abnormalAntis": "null",
        "_buff.attributes.abnormalCombos": "[]",
        "_buff.attributes.abnormalComboImmunes": "[]",
        "_buff.attributes.attributeModifiers.0.attributeType": "\"ATK\"",
        "_buff.attributes.attributeModifiers.0.formulaItem": "\"FINAL_SCALER\"",
        "_buff.attributes.attributeModifiers.0.loadFromBlackboard": "true",
        "_buff.attributes.attributeModifiers.0.fetchBaseValueFromSourceEntity": "false",
        "_buff.attributes.attributeModifiers.1": "null",
        "_buff.loadFromDB": "false",
        "_buff.isDurableBuff": "false",
        "_buff.isDamageMissable": "false",
        "_buff.isSilenceable": "false",
        "_buff.isStunnable": "false",
        "_buff.isFreezable": "false",
        "_buff.isLevitatable": "false",
        "_buff.isGroundBoundable": "false",
        "_buff.statusResistable": "\"AUTOMATIC\"",
        "_buff.templateKey": "\"empty\"",
        "_buff.disableOverride": "false",
        "_buff.overrideKey": "null",
        "_buff.overrideType": "\"DEFAULT\"",
        "_buff.maxStackCnt": "1",
        "_buff.independentCharacterSource": "false",
        "_buff.overrideOnEventPriority": "false",
        "_buff.lifeTimeType": "\"LIMITED\"",
        "_buff.durationKey": "null",
        "_buff.remainingTimeKey": "null",
        "_buff.triggerLifeType": "\"INFINITY\"",
        "_buff.priority": "-1",
        "_buff.priorityBBKeys": "[]",
        "_buff.stripBlackboardParamsWithBuffKey": "false",
        "_buff.blackboard": "[]",
    };
    nodes.require(1, wants)?;
    let key = nodes.get(1, "_buff.buffKey").as_str().and_then(token);
    let key = key.ok_or_else(|| (nodes.field(1, "_buff.buffKey"), "require one word"))?;
    let value = "_buff.attributes.attributeModifiers.0.value";
    let buff = Buff {
        key: key.into(),
        lifetime: Some(number(
            board,
            "duration",
            nodes.number(1, "_buff.lifeTime")?,
        )?),
        modifiers: vec![Modifier {
            attribute: Attribute::Atk,
            operation: Operation::FinalScaler,
            value: number(board, "atk", nodes.number(1, value)?)?,
        }],
        flags: Vec::new(),
    };
    if buff.is_over() {
        return Err(("duration".into(), LIFETIME));
    }
    Ok(Effect::Counter(Arc::new(buff)))
}

/// The template of a buff that a counter, the end or a hit of a skill, or a common ability creates.
const EMPTY: &str = "empty";

/// The buff templates that the talents of a squad name, [`EMPTY`] and [`PUSH`]. The file has 31 MB, so
/// it is read once, for these alone, and not before a member can give a buff that names one.
pub(super) struct Templates {
    file: PathBuf,
    /// The table with the forces of a push.
    constants: PathBuf,
    names: BTreeSet<String>,
    read: Option<BTreeMap<String, Value>>,
}

impl Templates {
    pub fn new(data: &GameData, prefabs: &PrefabData, squad: &[Member]) -> Self {
        let talents = squad.iter().flat_map(|m| prefabs.talents(&m.character));
        let buffs = talents.flatten().flat_map(|talent| {
            let aura = talent.aura.iter().flatten();
            talent.passives.iter().chain(&talent.attached).chain(aura)
        });
        Self {
            file: data.root.join("battle/buff_template_data.json"),
            constants: data.root.join("excel/gamedata_const.json"),
            names: buffs
                .map(|buff| buff.template.clone())
                .chain([EMPTY.into(), PUSH.into()])
                .collect(),
            read: None,
        }
    }

    /// Whether [`EMPTY`] is there and does nothing (27B73B4 loads it, 273FAE4 its events).
    fn empty(&mut self) -> Result<std::result::Result<(), Broken>> {
        Ok(events(EMPTY, self.get(EMPTY)?).and_then(|(_, list, path)| {
            let acting = list.keys().next();
            acting.map_or(Ok(()), |event| {
                Err((format!("{path}.{event}"), "require no action"))
            })
        }))
    }

    /// Whether [`PUSH`] does what a run executes, with the forces that it takes (2735E20).
    fn push(&mut self) -> Result<std::result::Result<(), Broken>> {
        let table = read::json(&self.constants)?;
        let mut table = Field::root(&self.constants, &table).object()?;
        let forces = table.get("pushForces")?;
        let found = forces.items()?.map(|force| force.float());
        let same = found.collect::<Result<Vec<_>>>()? == PUSH_FORCES;
        forces.require(same, "require [0, 100, 200, 400, 450, 530, 580]")?;
        let zero = table.get("pushForceZeroIndex")?;
        zero.require(zero.int()? == PUSH_ZERO_INDEX, "require 3")?;
        Ok(events(PUSH, self.get(PUSH)?).and_then(|(_, list, path)| {
            let start = list.get("ON_BUFF_START").and_then(Value::as_array);
            let start = start.filter(|nodes| list.len() == 1 && nodes.len() == 1);
            let rule = "require only ON_BUFF_START with one node";
            let list = start.ok_or_else(|| (path.clone(), rule))?;
            let path = format!("{path}.ON_BUFF_START");
            let wants = wants! {
                "$type": "\"Torappu.Battle.Action.Nodes+Knockback, Assembly-CSharp\"",
                "_source": "\"SOURCE\"",
                "_target": "\"TARGET\"",
                "_useSourceDirection": "false",
            };
            Nodes { path, list }.require(0, wants)
        }))
    }

    fn get(&mut self, name: &str) -> Result<Option<&Value>> {
        let read = match self.read.take() {
            Some(read) => read,
            None => {
                let text = read::text(&self.file)?;
                let mut json = serde_json::Deserializer::from_str(&text);
                let read = Named(&self.names).deserialize(&mut json);
                let read = read.and_then(|read| json.end().map(|()| read));
                read.map_err(|source| LoadError::Syntax {
                    path: self.file.clone(),
                    source: Box::new(source),
                })?
            }
        };
        Ok(self.read.insert(read).get(name))
    }
}

/// Reads the entries of an object that have these names and skips the others.
struct Named<'a>(&'a BTreeSet<String>);

impl<'de> DeserializeSeed<'de> for Named<'_> {
    type Value = BTreeMap<String, Value>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        json: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        json.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Named<'_> {
    type Value = BTreeMap<String, Value>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of buff templates")
    }

    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<Self::Value, M::Error> {
        let mut found = BTreeMap::new();
        while let Some(name) = map.next_key::<String>()? {
            if self.0.contains(&name) {
                found.insert(name, map.next_value()?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(found)
    }
}
