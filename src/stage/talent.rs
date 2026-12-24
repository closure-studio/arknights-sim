use super::assembly::{Assembly, Parameters};
use super::blackboard::Blackboard;
use super::grant::{Grant, Holder};
use super::parameters::{PartPrefab, PartPrefabs};
use super::prefab::{Broken, ModulePart, PUSH, PassivePrefab, PrefabData};
use super::read::{self, Field, Result, unsupported};
use super::skill::{Hits, LIFETIME, REMAINING_TIME, modifiers, number};
use super::{GameData, LoadError, Member, SkillCast};
use crate::engine::{Attribute, Buff, Fp, Modifier, Operation, PUSH_FORCES, PUSH_ZERO_INDEX};
use crate::entity::{Effect, Endure, HitBuff, Reach};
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

/// What an operator puts on those that its aura reaches.
pub(crate) struct Aura {
    pub among: Among,
    pub buffs: Vec<Passive>,
}

/// Whom an aura reaches.
pub(crate) enum Among {
    /// AuraAbility: every other operator in this range.
    Others(Reach),
    /// GlobalAuraAbility: every operator with one of these group tags, its own one too.
    Tagged(Vec<String>),
}

/// What one active talent does in a battle, besides what it attaches to the heals.
pub(crate) struct ActiveTalent {
    /// The mode of its operator that it lasts with; `None` lasts as long as the deployment.
    pub mode: Option<usize>,
    /// What it puts on its own operator.
    pub passives: Vec<Passive>,
    pub aura: Option<Aura>,
}

impl ActiveTalent {
    /// Its aura, if it is a global one, with the tags.
    pub fn global_aura(&self) -> Option<(&Aura, &[String])> {
        let aura = self.aura.as_ref()?;
        match &aura.among {
            Among::Tagged(tags) => Some((aura, tags)),
            Among::Others(_) => None,
        }
    }
}

/// What the talents of one member do in a battle. Loading builds it and nothing changes it.
#[derive(Default)]
pub(super) struct Talents {
    /// Character._GetDefaultModeIndex 2B6C990: that of the last unlocked talent that names one.
    pub default_mode: usize,
    /// In the order of the talents, which is that of Character.OnInit 2B6926C.
    pub active: Vec<ActiveTalent>,
    /// What its common abilities (Unit.InitCommonAbilities 2BCADEC, 94-p56c battle 4, seq
    /// 2528633-53) and then its trait (Unit.OnBorn, 94-p56c #1531574-78) put on it at each deployment.
    pub passives: Vec<Passive>,
    /// What each of its heals puts on the target, in the order in which the talents attach it.
    pub attached: Vec<HitBuff>,
    /// Every buff of these and of the skill.
    pub grants: Vec<Grant>,
}

impl Talents {
    /// The active talents of `unit`, which is `m`. Its skill gives the buff `after` its effect and those
    /// of its `hits`, and its module has `parts` with a prefab. An error names the first thing in them
    /// that a run does not execute.
    pub fn read(
        prefabs: &PrefabData,
        m: &Member,
        (unit, (after, hits), parts): (&Assembly<'_>, &(Option<Buff>, Hits), &PartPrefabs),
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
            let buffs = first.into_iter().chain(after);
            let grants = buffs.map(|buff| Grant::skill(buff, source.clone()));
            talents.grants.extend(grants);
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            for (hit, key, independent) in hits {
                let mut grant = match hit {
                    HitBuff::Push(_) => {
                        templates.push()?.map_err(fail)?;
                        Grant::push(key, source.clone())
                    }
                    HitBuff::Lasting { buff, .. } => {
                        templates.empty()?.map_err(fail)?;
                        Grant::new(buff, true, Holder::Enemies, source.clone())
                    }
                };
                grant.independent = *independent;
                talents.grants.push(grant);
            }
            if matches!(&skill.cast, SkillCast::Buff(cast) if cast.mode.is_some()) {
                templates.switch_mode()?.map_err(fail)?;
            }
            if after.is_some() {
                templates.empty()?.map_err(fail)?;
            }
        }
        let commons = prefabs.commons(&m.character);
        if !commons.is_empty() {
            let source = format!("{}._commonAbilities", m.character);
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            templates.empty()?.map_err(fail)?;
            let board = (&Blackboard::default(), &*source);
            let grants = &mut talents.grants;
            talents.passives = passives(commons, Holder::Own, board, templates, grants, &fail)?;
        }
        let known = prefabs.graph(&m.character)?.talents.iter();
        let own = prefabs
            .talents(&m.character)
            .iter()
            .map(|prefab| prefab.as_ref());
        let added = prefabs.module_talent(parts.talent.as_ref())?;
        let added = added.map(|(definition, prefab)| (definition, Ok(prefab)));
        for (definition, prefab) in added.into_iter().chain(known.zip(own)) {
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
                (Ok(prefab), Some(_))
                    if prefab.aura.as_ref().is_none_or(|aura| aura.tags.is_some()) =>
                {
                    return Err(fail(("rangeId".into(), "require none")));
                }
                (Ok(prefab), _) => prefab,
                (Err(broken), _) => return Err(fail(broken.clone())),
            };
            let mut board = Blackboard::default();
            for entry in &talent.received {
                board.put(entry.key.clone(), entry.value.clone());
            }
            let source = candidate.board.source.to_string();
            let mut read = |prefabs: &[PassivePrefab], holder| {
                let grants = &mut talents.grants;
                passives(prefabs, holder, (&board, &source), templates, grants, &fail)
            };
            let attached = read(&prefab.attached, Holder::Healed)?.into_iter();
            let hit = |Passive { buff, effect, .. }| HitBuff::Lasting {
                buff,
                effect,
                attached: true,
            };
            talents.attached.extend(attached.map(hit));
            let passives = read(&prefab.passives, Holder::Own)?;
            let aura = prefab.aura.as_ref().map(|aura| {
                let missing = || fail(("rangeId".into(), "require a range key"));
                let (among, holder) = match &aura.tags {
                    Some(tags) => (Among::Tagged(tags.clone()), Holder::Tagged),
                    None => (
                        Among::Others(reach(range.ok_or_else(missing)?)?),
                        Holder::Others,
                    ),
                };
                Ok(Aura {
                    among,
                    buffs: read(&aura.buffs, holder)?,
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
        let buffs = trait_buffs(prefabs, m, parts.trait_ability.as_ref())?;
        if !buffs.is_empty() {
            let missing = || m.reject(file, "trait", "require the data of the trait");
            let candidate = parameters.trait_candidate.as_ref().ok_or_else(missing)?;
            let source = candidate.board.source.to_string();
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            let range = candidate.range_id.as_deref();
            // With a key it is a talent, and the ability gets no data (2B6D620-58).
            for (field, value) in [
                ("prefabKey", candidate.prefab_key.as_deref()),
                ("rangeId", range),
            ] {
                if value.is_some_and(|value| !value.is_empty()) {
                    return Err(fail((
                        field.into(),
                        "require none for a trait with an ability",
                    )));
                }
            }
            let board = (&candidate.board.blackboard, &*source);
            let grants = &mut talents.grants;
            let read = passives(buffs, Holder::Own, board, templates, grants, &fail);
            talents.passives.extend(read?);
        }
        Ok(talents)
    }
}

/// The buffs of the ability that is the trait of `m`: that of its module, else its own.
fn trait_buffs<'a>(
    prefabs: &'a PrefabData,
    m: &Member,
    part: Option<&PartPrefab>,
) -> Result<&'a [PassivePrefab]> {
    let Some(part) = part else {
        return Ok(prefabs.trait_buffs(&m.character));
    };
    match prefabs.module_part(part)? {
        ModulePart::Trait(buffs) => Ok(buffs),
        ModulePart::Talent(..) => Err(unsupported(&part.file, &part.path, "require a trait")),
    }
}

/// The entry that has the lifetime of a buff of a talent.
const DURATION: &str = "duration";

/// The buffs of `prefabs` for `holder` with the board of its `source`. Whatever they can give goes to
/// `grants`.
fn passives(
    prefabs: &[PassivePrefab],
    holder: Holder,
    (board, source): (&Blackboard, &str),
    templates: &mut Templates,
    grants: &mut Vec<Grant>,
    fail: &dyn Fn(Broken) -> LoadError,
) -> Result<Vec<Passive>> {
    let read = |p: &PassivePrefab| {
        let own;
        let board = if p.addressed {
            let mut addressed = board.talent(&p.buff.key);
            // Only the lifetime falls back to the whole board (273FC58-273FE7C).
            if let (None, Some(value)) = (addressed.get(DURATION), board.get(DURATION)) {
                addressed.put(DURATION.into(), value.clone());
            }
            own = addressed;
            &own
        } else {
            board
        };
        let passive = passive(p, holder, board, templates, fail)?;
        let grant = |buff, grouped, holder| Grant::new(buff, grouped, holder, source.to_owned());
        let mut given = grant(&passive.buff, passive.grouped, holder);
        given.independent = p.buff.independent;
        if !p.priority.is_empty() {
            let mut sum = Fp::from(0);
            for key in &p.priority {
                let value = number(board, key, 0.).map_err(fail)?;
                sum = sum + value.max(-value);
            }
            given = given.ranked(sum);
        }
        grants.push(given);
        match &passive.effect {
            Some(Effect::Counter(buff)) => grants.push(grant(buff, true, Holder::Enemies)),
            Some(Effect::Endure(next)) => grants.push(grant(&next.buff, false, holder)),
            _ => {}
        }
        Ok(passive)
    };
    prefabs.iter().map(read).collect()
}

/// The buff of `prefab` for `holder` with its `board` (273F160).
fn passive(
    prefab: &PassivePrefab,
    holder: Holder,
    board: &Blackboard,
    templates: &mut Templates,
    fail: &dyn Fn(Broken) -> LoadError,
) -> Result<Passive> {
    let key = &prefab.buff.key;
    if board.get(REMAINING_TIME).is_some() {
        let field = format!("blackboard[{REMAINING_TIME}]");
        return Err(fail((field, "require no such entry")));
    }
    let limited = holder == Holder::Healed;
    // Without it a heal gives that of its own board (268CBD8-FC, 273F790-7BC), and a skill has one.
    if limited && board.get(DURATION).is_none() {
        let field = format!("blackboard[{DURATION}]");
        return Err(fail((field, "require the lifetime of a buff on a heal")));
    }
    let lifetime = limited.then(|| number(board, DURATION, 0.));
    let template = templates.get(&prefab.template)?.cloned();
    let mut effect = effect(&prefab.template, template.as_ref(), board).map_err(fail)?;
    // The source of a new buff is that of this one (2749B78), which a run does not keep.
    if matches!(&effect, Some(Effect::Counter(_) | Effect::Endure(_))) && holder != Holder::Own {
        let rule = "require no CreateBuff on a buff for another unit";
        return Err(fail((format!("template {}", prefab.template), rule)));
    }
    match &mut effect {
        Some(Effect::Counter(_)) => templates.empty()?.map_err(fail)?,
        Some(Effect::Endure(next)) => {
            let key = template.as_ref().and_then(|t| t.pointer(RISING));
            let key = key.and_then(Value::as_str).unwrap_or_default();
            next.heal = heal_at_start(key, templates.get(key)?, board).map_err(fail)?;
        }
        _ => {}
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
    (
        "ON_CALCULATE_DAMAGE",
        &["CheckBlocked", "AtkScaleUp"],
        scale_on_blocked,
    ),
    ("ON_OUTPUT_DAMAGE", &["DamageScale"], damage_scale),
    ("ON_TARGET_KILLED", &["ModifyCost"], cost_on_kill),
];
/// The two events of a buff that takes a lethal change of the HP, before and after it.
const ATTEMPT: &str = "ON_BEFORE_TRY_SET_HP_ZERO";
const AFTERWARDS: &str = "ON_POST_TRY_SET_HP_ZERO";
/// The template of the buff that comes then.
const RISING: &str = "/eventToActions/ON_POST_TRY_SET_HP_ZERO/1/_buff/templateKey";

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
    let endures = list.contains_key(ATTEMPT);
    if endures {
        effect = Some(endure(list, &events, board)?);
    }
    for (event, nodes) in list.iter().filter(|_| !endures) {
        let path = format!("{events}.{event}");
        if effect.is_some() {
            return Err((path, "require one event"));
        }
        let known = LISTS.iter().filter(|(on, ..)| on == event);
        let nodes = nodes.as_array().filter(|_| known.clone().next().is_some());
        let rule = "require only ON_TAKE_DAMAGE, ON_CALCULATE_DAMAGE, ON_OUTPUT_DAMAGE, \
                    ON_TARGET_KILLED or ON_BEFORE_TRY_SET_HP_ZERO";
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
            let rule = "require Evade, VertifyTarget and CreateBuff, IfTarget or CheckBlocked and \
                        AtkScaleUp, DamageScale, or ModifyCost";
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

/// Not listed is what native reads only under a listed field: IfTarget 32E4734.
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
    Ok(Effect::ScaleOnFlyer(atk_scale(nodes, board)?))
}

/// CheckBlocked 32EFBF8: by whomever.
fn scale_on_blocked(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Effect, Broken> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_checkBlockedBySource": "false",
        "_checkBlockedCount": "false",
    };
    nodes.require(0, wants)?;
    Ok(Effect::ScaleOnBlocked(atk_scale(nodes, board)?))
}

/// AtkScaleUp 32285D8 as the second node, without what it reads only under a listed field.
fn atk_scale(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Fp, Broken> {
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterProjectileKey": "\"\"",
        "_cancelIfAtkScaleZero": "false",
        "_overwriteAtkScale": "false",
        "_atkScaleKey": "\"atk_scale\"",
    };
    nodes.require(1, wants)?;
    let default = nodes.number(1, "_defaultValue")?;
    number(board, "atk_scale", default)
}

/// DamageScale 322C0B4, without what it reads only under a listed field. A smaller scale could leave a
/// change that native takes for none, after the events that come before one.
fn damage_scale(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Effect, Broken> {
    let wants = wants! {
        "_filterDamageType": "true",
        "_damageMask": "\"ANY_ATTACK_EXCEPT_ELEMENT\"",
        "_filterApplyWay": "false",
        "_filterModifierKey": "false",
        "_isOneMinus": "false",
        "_isStackable": "false",
        "_cachedDeltaValueToBBKey": "\"\"",
        "_customKey": "\"\"",
    };
    nodes.require(0, wants)?;
    let scale = number(board, "damage_scale", 1.)?;
    if scale < Fp::from(1) {
        return Err(("blackboard[damage_scale]".into(), "require at least 1"));
    }
    Ok(Effect::DamageScale(scale))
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

/// ModifyCost 31D48D8. The fields not listed only decide whether the number shows. It reads the entry
/// as an int (4352884).
fn cost_on_kill(nodes: &Nodes<'_>, board: &Blackboard) -> std::result::Result<Effect, Broken> {
    nodes.require(0, wants! { "_sourceType": "\"BUFF_OWNER\"" })?;
    let key = nodes.get(0, "_blackboardKey").as_str().unwrap_or_default();
    let cost = number(board, key, 0.)?;
    if cost != Fp::from(cost.as_int()) {
        return Err((format!("blackboard[{key}]"), "require an integer"));
    }
    Ok(Effect::CostOnKill(cost.as_int()))
}

/// The nodes of `event`, which must be of these classes.
fn exactly<'a>(
    list: &'a Map<String, Value>,
    events: &str,
    event: &str,
    classes: &[&str],
    rule: &'static str,
) -> std::result::Result<Nodes<'a>, Broken> {
    let path = format!("{events}.{event}");
    let nodes = list.get(event).and_then(Value::as_array);
    let nodes = nodes.ok_or_else(|| (path.clone(), rule))?;
    let nodes = Nodes { path, list: nodes };
    let class = |class: &&str| format!("Torappu.Battle.Action.Nodes+{class}, Assembly-CSharp");
    let mut index = 0..classes.len().max(nodes.list.len());
    let same = |&i: &usize| {
        let class = classes.get(i).map(class);
        class.is_some_and(|class| nodes.list.get(i).is_some_and(|node| node["$type"] == class))
    };
    match index.find(|i| !same(i)) {
        Some(i) => Err((nodes.field(i, "$type"), rule)),
        None => Ok(nodes),
    }
}

/// Its owner outlives what would set its HP to zero, once: ConsumeTrySetHpZeroModifier 3279838
/// cancels the attempt, and after the write of 1 HP IsConsumerOfTrySetHpZeroModifier 32796BC lets the
/// buff create the next one and end. Not listed is what the counter leaves out too, and the keys and
/// counts by which the next buff would stack: it is in no group (274D788), and the one that creates it
/// is gone then. The caller reads the heal.
fn endure(
    list: &Map<String, Value>,
    events: &str,
    board: &Blackboard,
) -> std::result::Result<Effect, Broken> {
    let rule = "require only ON_BEFORE_TRY_SET_HP_ZERO and ON_POST_TRY_SET_HP_ZERO";
    if let Some(other) = list
        .keys()
        .find(|key| ![ATTEMPT, AFTERWARDS].contains(&key.as_str()))
    {
        return Err((format!("{events}.{other}"), rule));
    }
    let classes = &["ConsumeTrySetHpZeroModifier"];
    let nodes = exactly(list, events, ATTEMPT, classes, "require only this node")?;
    let wants = wants! {
        "_blockThisHpSet": "false",
        "_dontConsumeWhenUndeadable": "true",
    };
    nodes.require(0, wants)?;
    let classes = &[
        "IsConsumerOfTrySetHpZeroModifier",
        "CreateBuff",
        "FinishBuff",
    ];
    let rule = "require IsConsumerOfTrySetHpZeroModifier, CreateBuff and FinishBuff";
    let nodes = exactly(list, events, AFTERWARDS, classes, rule)?;
    let wants = wants! {
        "_decCntIfStack": "false",
        "_updateOverrideMap": "true",
    };
    nodes.require(2, wants)?;
    let wants = wants! {
        "_buffOwner": "\"BUFF_OWNER\"",
        "_useSpecialBuffSource": "false",
        "_isDerivedBuff": "false",
        "_buff.attributes.abnormalFlags": "[]",
        "_buff.attributes.abnormalImmunes": "[]",
        "_buff.attributes.abnormalAntis": "[]",
        "_buff.attributes.abnormalCombos": "[]",
        "_buff.attributes.abnormalComboImmunes": "[]",
        "_buff.attributes.attributeModifiers.0.attributeType": "\"MAX_HP\"",
        "_buff.attributes.attributeModifiers.0.formulaItem": "\"FINAL_SCALER\"",
        "_buff.attributes.attributeModifiers.0.loadFromBlackboard": "true",
        "_buff.attributes.attributeModifiers.0.fetchBaseValueFromSourceEntity": "false",
        "_buff.attributes.attributeModifiers.1.attributeType": "\"ATTACK_SPEED\"",
        "_buff.attributes.attributeModifiers.1.formulaItem": "\"ADDITION\"",
        "_buff.attributes.attributeModifiers.1.loadFromBlackboard": "true",
        "_buff.attributes.attributeModifiers.1.fetchBaseValueFromSourceEntity": "false",
        "_buff.attributes.attributeModifiers.2": "null",
        "_buff.loadFromDB": "false",
        "_buff.isDurableBuff": "false",
        "_buff.isDamageMissable": "false",
        "_buff.isSilenceable": "false",
        "_buff.isStunnable": "false",
        "_buff.isFreezable": "false",
        "_buff.isLevitatable": "false",
        "_buff.isGroundBoundable": "false",
        "_buff.disableOverride": "true",
        "_buff.independentCharacterSource": "false",
        "_buff.overrideOnEventPriority": "false",
        "_buff.lifeTimeType": "\"INFINITY\"",
        "_buff.durationKey": "null",
        "_buff.remainingTimeKey": "null",
        "_buff.triggerInterval": "-1.0",
        "_buff.stripBlackboardParamsWithBuffKey": "false",
        "_buff.blackboard": "[]",
    };
    nodes.require(1, wants)?;
    let key = nodes.get(1, "_buff.buffKey").as_str().and_then(token);
    let key = key.ok_or_else(|| (nodes.field(1, "_buff.buffKey"), "require one word"))?;
    let modifier = |index, key, attribute, operation| {
        let value = format!("_buff.attributes.attributeModifiers.{index}.value");
        Ok(Modifier {
            attribute,
            operation,
            value: number(board, key, nodes.number(1, &value)?)?,
        })
    };
    Ok(Effect::Endure(Endure {
        heal: Fp::from(0),
        buff: Arc::new(Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![
                modifier(0, "max_hp", Attribute::MaxHp, Operation::FinalScaler)?,
                modifier(
                    1,
                    "attack_speed",
                    Attribute::AttackSpeed,
                    Operation::Addition,
                )?,
            ],
            flags: Vec::new(),
        }),
    }))
}

/// HealViaMaxHpRatio 3260210 as all that the template `name` does, at the start of its buff: the share
/// of the maximum that it heals.
fn heal_at_start(
    name: &str,
    template: Option<&Value>,
    board: &Blackboard,
) -> std::result::Result<Fp, Broken> {
    let (_, list, events) = events(name, template)?;
    let rule = "require only ON_BUFF_START with HealViaMaxHpRatio";
    let start = "ON_BUFF_START";
    if let Some(other) = list.keys().find(|key| *key != start) {
        return Err((format!("{events}.{other}"), rule));
    }
    let nodes = exactly(list, &events, start, &["HealViaMaxHpRatio"], rule)?;
    let wants = wants! {
        "_healTarget": "\"BUFF_OWNER\"",
        "_getMaxHpFromTarget": "false",
        "_ignoreHealFree": "false",
        "_skipModifierEvent": "true",
    };
    nodes.require(0, wants)?;
    let share = number(board, "hp_ratio", 0.)?;
    if share < Fp::from(0) {
        let rule = "require a nonnegative number";
        return Err(("blackboard[hp_ratio]".into(), rule));
    }
    Ok(share)
}

/// The template of a buff that a counter, the end or a hit of a skill, or a common ability creates.
const EMPTY: &str = "empty";
/// That of a buff that a skill puts on its operator and that holds a mode.
const SWITCH_MODE: &str = "switch_mode";

/// The buff templates that the talents, traits and module parts of a squad name, [`EMPTY`],
/// [`SWITCH_MODE`] and [`PUSH`]. The file has 31 MB, so it is read for these alone, and not before a
/// member can give a buff that names one. Another name, which only a template can give, reads it once more.
pub(super) struct Templates {
    file: PathBuf,
    /// The table with the forces of a push.
    constants: PathBuf,
    names: BTreeSet<String>,
    read: Option<BTreeMap<String, Value>>,
}

impl Templates {
    pub fn new(data: &GameData, prefabs: &PrefabData, squad: &[Member]) -> Self {
        let names = squad.iter().flat_map(|m| prefabs.templates(&m.character));
        Self {
            file: data.root.join("battle/buff_template_data.json"),
            constants: data.root.join("excel/gamedata_const.json"),
            names: names
                .chain([EMPTY, SWITCH_MODE, PUSH])
                .map(Into::into)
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

    /// Whether [`SWITCH_MODE`] switches to the mode of the board at the start and back at the finish
    /// (31D7184), without a restart of the state machine.
    fn switch_mode(&mut self) -> Result<std::result::Result<(), Broken>> {
        let template = self.get(SWITCH_MODE)?;
        Ok(events(SWITCH_MODE, template).and_then(|(_, list, events)| {
            let (start, finish) = ("ON_BUFF_START", "ON_BUFF_FINISH");
            let rule = "require only ON_BUFF_START and ON_BUFF_FINISH with one SwitchMode each";
            let foreign = |event: &&String| ![start, finish].contains(&event.as_str());
            if let Some(other) = list.keys().find(foreign) {
                return Err((format!("{events}.{other}"), rule));
            }
            let node = |event| exactly(list, &events, event, &["SwitchMode"], rule);
            let wants = wants! {
                "_targetType": "\"TARGET\"",
                "_restartFSM": "false",
                "_restoreDefault": "false",
                "_loadModeFromBlackboard": "true",
            };
            node(start)?.require(0, wants)?;
            let wants = wants! {
                "_targetType": "\"TARGET\"",
                "_restartFSM": "false",
                "_restoreDefault": "true",
            };
            node(finish)?.require(0, wants)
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
        let known = !self.names.insert(name.into());
        let read = match self.read.take().filter(|_| known) {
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
