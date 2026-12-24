use super::assembly::{Assembly, Parameters};
use super::blackboard::{Blackboard, BlackboardValue};
use super::grant::{Grant, Holder};
use super::parameters::{PartPrefab, PartPrefabs};
use super::prefab::{ATTRIBUTES, Broken, Change, ModulePart, PUSH, PassivePrefab, PrefabData};
use super::read::{self, Field, Result, unsupported};
use super::skill::{Beside, LIFETIME, REMAINING_TIME, force, modifiers, number};
use super::{GameData, LoadError, Member, SkillCast};
use crate::engine::{Attribute, Buff, Fp, Operation, PUSH_FORCES, PUSH_ZERO_INDEX};
use crate::entity::{BuffEvent, Group, HitBuff, Lists, Node, Reach, Receiver};
use crate::trace::token;
use serde_core::Deserializer;
use serde_core::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A buff with what its template does.
#[derive(Clone, Debug)]
pub(crate) struct Passive {
    pub buff: Buff,
    pub lists: Lists,
    /// `None` acts beside any other.
    pub group: Option<Group>,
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
    /// The nodes of the buff that a cast of its skill puts on it.
    pub cast: Lists,
    /// Every buff of these and of the skill.
    pub grants: Vec<Grant>,
}

impl Talents {
    /// The active talents of `unit`, which is `m`. Its skill gives the buff `after` its effect and those
    /// of its `hits`, which get the nodes of their templates here, and its module has `parts` with a
    /// prefab. An error names the first thing in them that a run does not execute.
    pub fn read(
        prefabs: &PrefabData,
        m: &Member,
        (unit, Beside { after, hits, .. }, parts): (&Assembly<'_>, &mut Beside, &PartPrefabs),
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
            let buffs = first.into_iter().chain(&*after);
            let grants = buffs.map(|buff| Grant::skill(buff, source.clone()));
            talents.grants.extend(grants);
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            let board = &row.board.blackboard;
            for (hit, template, independent) in hits {
                let Passive { buff, lists, group } = &mut hit.passive;
                let (comes, mut grant) = if buff.is_over() {
                    (Comes::Push, Grant::push(&buff.key, source.clone()))
                } else {
                    let grant = Grant::new(buff, group.as_ref(), Holder::Enemies, source.clone());
                    (Comes::Inert, grant)
                };
                *lists = templates.read(&[template], comes, board, &fail)?;
                grant.independent = *independent;
                talents.grants.push(grant);
            }
            if let SkillCast::Buff(cast) = &skill.cast {
                let mut board = board.clone();
                let (template, comes) = match cast.mode {
                    Some(mode) => {
                        board.put(MODE.into(), BlackboardValue::Number(mode as f32));
                        (SWITCH_MODE, Comes::Cast)
                    }
                    None => (EMPTY, Comes::Inert),
                };
                talents.cast = templates.read(&[template], comes, &board, &fail)?;
            }
            if after.is_some() {
                templates.read(&[EMPTY], Comes::Inert, board, &fail)?;
            }
        }
        let commons = prefabs.commons(&m.character);
        if !commons.is_empty() {
            let source = format!("{}._commonAbilities", m.character);
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            let board = (&Blackboard::default(), &*source);
            templates.read(&[EMPTY], Comes::Inert, board.0, &fail)?;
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
                    if candidate.attack_range().is_none()
                        && prefab.aura.as_ref().is_none_or(|aura| aura.tags.is_some()) =>
                {
                    let rule = "require none, or talent_override_rangeid_flag for its mode";
                    return Err(fail(("rangeId".into(), rule)));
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
            let hit = |passive| HitBuff {
                passive,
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
            // Without data the board is empty (2B6D664-A4).
            let empty = Blackboard::default();
            let candidate = parameters.trait_candidate.as_ref();
            let own = candidate.map(|c| (&c.board.blackboard, c.board.source.to_string()));
            let (board, source) = own.unwrap_or((&empty, format!("{}.trait", m.character)));
            let fail = |(field, rule): Broken| m.reject(file, &format!("{source} {field}"), rule);
            // With a key it is a talent, and the ability gets no data (2B6D620-58).
            for (field, value) in [
                ("prefabKey", candidate.and_then(|c| c.prefab_key.as_deref())),
                ("rangeId", candidate.and_then(|c| c.range_id.as_deref())),
            ] {
                if value.is_some_and(|value| !value.is_empty()) {
                    return Err(fail((
                        field.into(),
                        "require none for a trait with an ability",
                    )));
                }
            }
            let board = (board, &*source);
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
            let mut joined = board.clone();
            joined.assign(&p.board);
            own = joined;
            &own
        };
        let passive = passive(p, holder, board, templates, fail)?;
        let group = passive.group.as_ref();
        let mut given = Grant::new(&passive.buff, group, holder, source.to_owned());
        given.independent = p.buff.independent;
        given.named = p.named.is_some();
        grants.push(given);
        created(&passive.lists, holder, source, grants);
        Ok(passive)
    };
    prefabs.iter().map(read).collect()
}

/// Adds to `grants` what the nodes of a buff for `holder` create, and the nodes of those buffs.
fn created(lists: &Lists, holder: Holder, source: &str, grants: &mut Vec<Grant>) {
    for node in lists.values().flatten() {
        if let Node::CreateBuff(receiver, next) = node {
            let holder = match receiver {
                Receiver::BuffOwner => holder,
                Receiver::HitSource => Holder::Enemies,
            };
            let group = next.group.as_ref();
            let grant = Grant::new(&next.buff, group, holder, source.to_owned());
            grants.push(grant);
            created(&next.lists, holder, source, grants);
        }
    }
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
    // Without it a heal gives that of its own board (268CBD8-FC, 273F790-7BC), and a skill has one.
    if prefab.limited && board.get(DURATION).is_none() {
        let field = format!("blackboard[{DURATION}]");
        return Err(fail((field, "require the lifetime of the buff")));
    }
    let lifetime = prefab.limited.then(|| number(board, DURATION, 0.));
    let comes = match holder {
        Holder::Own => Comes::Own,
        _ => Comes::Foreign,
    };
    let lists = templates.read(&[&prefab.template], comes, board, fail)?;
    let buff = Buff {
        key: key.clone(),
        lifetime: lifetime.transpose().map_err(fail)?,
        modifiers: modifiers(&prefab.buff.modifiers, board).map_err(fail)?,
        flags: prefab.buff.flags.clone(),
    };
    if buff.is_over() {
        return Err(fail(("duration".into(), LIFETIME)));
    }
    let mut group = buff.group();
    if let Some(named) = &prefab.named {
        group.key.clone_from(named);
    }
    if let Some(priority) = prefab.fixed {
        group.priority = priority;
    } else if !prefab.priority.is_empty() {
        // 2742DEC.
        let mut sum = Fp::from(0);
        for key in &prefab.priority {
            let value = number(board, key, 0.).map_err(fail)?;
            sum = sum + value.max(-value);
        }
        group.priority = Group::priority(sum);
    }
    Ok(Passive {
        buff,
        lists,
        group: prefab.grouped.then_some(group),
    })
}

/// A field below a node, the only JSON that a run executes in it, and the rule.
type Want = (&'static str, &'static str, &'static str);
macro_rules! wants {
    ($($field:literal: $json:literal),+ $(,)?) => {
        &[$(($field, $json, concat!("require ", $json))),+]
    };
}

/// The events whose nodes [`Templates::node`] reads.
const EVENTS: [(&str, BuffEvent); 8] = [
    ("ON_BUFF_START", BuffEvent::Start),
    ("ON_BUFF_FINISH", BuffEvent::Finish),
    ("ON_TAKE_DAMAGE", BuffEvent::TakeDamage),
    ("ON_CALCULATE_DAMAGE", BuffEvent::CalculateDamage),
    ("ON_OUTPUT_DAMAGE", BuffEvent::OutputDamage),
    ("ON_TARGET_KILLED", BuffEvent::TargetKilled),
    ("ON_BEFORE_TRY_SET_HP_ZERO", BuffEvent::BeforeTrySetHpZero),
    ("ON_POST_TRY_SET_HP_ZERO", BuffEvent::PostTrySetHpZero),
];
/// The source of a new buff is that of the one that creates it (2749B78), which a run does not keep.
const FOREIGN: &str = "require no CreateBuff on a buff for another unit";

/// How a unit gets a buff. With the event it says which nodes the template of the buff can have.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Comes {
    /// With a talent or the trait of its operator. Native starts that of a talent only in its first
    /// update, as the unit is not initialized before (274D6F8, 27446E0; `gyuki_t_1` at #1531685 of
    /// 94-p56c battle 3), and that of a trait at once (`gyuki_e_muso` at #1531575).
    Own,
    /// From a talent of another operator.
    Foreign,
    /// From a node of another buff of the operator.
    Created,
    /// From a cast of its operator, with a mode that the operator has.
    Cast,
    /// From a hit whose buff ends with its start.
    Push,
    /// From a hit, a counter, a common ability or the end of a cast.
    Inert,
}

impl Comes {
    /// Whether a run brings it `event`. A finish also comes as the unit leaves, where only a mode is
    /// known to do nothing else.
    fn hears(self, event: BuffEvent) -> bool {
        let (start, finish) = (event == BuffEvent::Start, event == BuffEvent::Finish);
        match self {
            Self::Own | Self::Foreign => !start && !finish,
            Self::Created => !finish,
            Self::Cast => start || finish,
            Self::Push => start,
            Self::Inert => false,
        }
    }
}

/// The nodes of one event. What reads one names a field, or an entry of the board, below that node, and
/// [`Templates::node`] adds its place.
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
        broken.map_or(Ok(()), |&(field, _, rule)| Err((field.into(), rule)))
    }

    fn number(&self, node: usize, field: &str) -> std::result::Result<f32, Broken> {
        let number = self.get(node, field).as_f64();
        let number = number.ok_or_else(|| (field.into(), "require a number"))?;
        Ok(number as f32)
    }

    fn flag(&self, node: usize, field: &str) -> std::result::Result<bool, Broken> {
        let flag = self.get(node, field).as_bool();
        flag.ok_or_else(|| (field.into(), "require true or false"))
    }

    /// How many a list has, which can be null.
    fn elements(&self, node: usize, field: &str) -> std::result::Result<usize, Broken> {
        match self.get(node, field) {
            Value::Null => Ok(0),
            Value::Array(list) => Ok(list.len()),
            _ => Err((field.into(), "require a list or null")),
        }
    }

    fn key(&self, node: usize, field: &str) -> std::result::Result<&str, Broken> {
        let key = self.get(node, field).as_str().filter(|key| !key.is_empty());
        key.ok_or_else(|| (field.into(), "require a key"))
    }
}

fn evade(nodes: &Nodes<'_>, node: usize, board: &Blackboard) -> std::result::Result<Node, Broken> {
    nodes.require(node, wants! { "_applyWayFilter": "\"ALL\"" })?;
    let (physical, arts) = match nodes.get(node, "_damageMask").as_str() {
        Some("PHYSICAL") => (true, false),
        Some("MAGICAL") => (false, true),
        Some("PHYSICAL_AND_MAGICAL") => (true, true),
        _ => {
            let rule = "require PHYSICAL, MAGICAL or PHYSICAL_AND_MAGICAL";
            return Err(("_damageMask".into(), rule));
        }
    };
    Ok(Node::Evade {
        physical,
        arts,
        probability: number(board, "prob", 0.)?,
    })
}

/// Not listed is what native reads only under a listed field: 32F6DDC, TargetOptions 2B25538.
fn verify_target(nodes: &Nodes<'_>, node: usize) -> std::result::Result<Node, Broken> {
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
    nodes.require(node, wants)?;
    Ok(Node::VerifyTarget)
}

/// The buff of a CreateBuff 31B13F0 for this `receiver`, and its group. Not listed is what
/// only effects, sounds and the previews read, and what native reads only under a listed field.
/// The triggers of the buff run nothing, for no node can have their event.
fn new_buff(
    nodes: &Nodes<'_>,
    node: usize,
    receiver: Receiver,
    board: &Blackboard,
) -> std::result::Result<(Buff, Option<Group>), Broken> {
    let wants = wants! {
        "_useSpecialBuffSource": "false",
        "_isDerivedBuff": "false",
        "_buff.loadFromDB": "false",
        "_buff.isDurableBuff": "false",
        "_buff.isDamageMissable": "false",
        "_buff.isSilenceable": "false",
        "_buff.isStunnable": "false",
        "_buff.isFreezable": "false",
        "_buff.isLevitatable": "false",
        "_buff.isGroundBoundable": "false",
        "_buff.statusResistable": "\"AUTOMATIC\"",
        "_buff.independentCharacterSource": "false",
        "_buff.overrideOnEventPriority": "false",
        "_buff.durationKey": "null",
        "_buff.remainingTimeKey": "null",
        "_buff.stripBlackboardParamsWithBuffKey": "false",
        "_buff.blackboard": "[]",
    };
    nodes.require(node, wants)?;
    // Native reads through it (274DCD8-DC), unlike each of its lists.
    if !nodes.get(node, "_buff.attributes").is_object() {
        return Err(("_buff.attributes".into(), "require an object"));
    }
    for flags in [
        "_buff.attributes.abnormalFlags",
        "_buff.attributes.abnormalImmunes",
        "_buff.attributes.abnormalAntis",
        "_buff.attributes.abnormalCombos",
        "_buff.attributes.abnormalComboImmunes",
    ] {
        if nodes.elements(node, flags)? != 0 {
            return Err((flags.into(), "require none"));
        }
    }
    // Its triggers never run out.
    if nodes.get(node, "_buff.triggerLifeType") != "INFINITY" {
        let wants = wants! {
            "_buff.triggerLifeType": "\"IMMEDIATELY\"",
            "_buff.triggerInterval": "-1.0",
        };
        nodes.require(node, wants)?;
    }
    let alone = nodes.flag(node, "_buff.disableOverride")?;
    let unique = !alone && nodes.get(node, "_buff.overrideType") == "UNIQUE";
    if !alone {
        let wants = wants! {
            "_buff.overrideKey": "null",
            "_buff.maxStackCnt": "1",
            "_buff.priority": "-1",
            "_buff.priorityBBKeys": "[]",
        };
        nodes.require(node, wants)?;
        if !unique {
            nodes.require(node, wants! { "_buff.overrideType": "\"DEFAULT\"" })?;
        }
    }
    let wants: &[Want] = match receiver {
        Receiver::BuffOwner => wants! { "_buffOwner": "\"BUFF_OWNER\"" },
        // It changes only the attack of an enemy, which its hit has read already.
        Receiver::HitSource => wants! {
            "_buffOwner": "\"MODIFIER_SOURCE\"",
            "_buff.lifeTimeType": "\"LIMITED\"",
            "_buff.attributes.attributeModifiers.0.attributeType": "\"ATK\"",
            "_buff.attributes.attributeModifiers.0.formulaItem": "\"FINAL_SCALER\"",
            "_buff.attributes.attributeModifiers.0.loadFromBlackboard": "true",
            "_buff.attributes.attributeModifiers.1": "null",
        },
    };
    nodes.require(node, wants)?;
    let key = nodes.get(node, "_buff.buffKey").as_str().and_then(token);
    let key = key.ok_or_else(|| ("_buff.buffKey".into(), "require one word"))?;
    let list = "_buff.attributes.attributeModifiers";
    let changes =
        (0..nodes.elements(node, list)?).map(|i| change(nodes, node, &format!("{list}.{i}")));
    let changes = changes.collect::<std::result::Result<Vec<_>, _>>()?;
    let kind = "_buff.lifeTimeType";
    let lifetime = match nodes.get(node, kind).as_str() {
        Some("INFINITY") => None,
        Some("LIMITED") => {
            let own = nodes.number(node, "_buff.lifeTime")?;
            Some(number(board, DURATION, own)?)
        }
        _ => return Err((kind.into(), "require LIMITED or INFINITY")),
    };
    let buff = Buff {
        key: key.into(),
        lifetime,
        modifiers: modifiers(&changes, board)?,
        flags: Vec::new(),
    };
    if buff.is_over() {
        return Err(match board.get(DURATION) {
            Some(_) => (format!("blackboard[{DURATION}]"), LIFETIME),
            None => (kind.into(), "require INFINITY, or a lifetime"),
        });
    }
    let group = Group {
        unique,
        ..buff.group()
    };
    Ok((buff, (!alone).then_some(group)))
}

/// The AttributeModifier `at` this place of a node.
fn change(nodes: &Nodes<'_>, node: usize, at: &str) -> std::result::Result<Change, Broken> {
    let field = |name: &str| format!("{at}.{name}");
    let text = |name: &str| nodes.get(node, &field(name)).as_str().unwrap_or_default();
    let broken = |name: &str, rule| (field(name), rule);
    let named = |(_, key): &(Attribute, &str)| key.eq_ignore_ascii_case(text("attributeType"));
    let rule = "require an attribute that a modifier can change";
    let known = ATTRIBUTES.into_iter().find(named);
    let (attribute, key) = known.ok_or_else(|| broken("attributeType", rule))?;
    let operation = match text("formulaItem") {
        "ADDITION" => Operation::Addition,
        "MULTIPLIER" => Operation::Multiplier,
        "FINAL_ADDITION" => Operation::FinalAddition,
        "FINAL_SCALER" => Operation::FinalScaler,
        _ => return Err(broken("formulaItem", "require one of the four")),
    };
    let fetches = "fetchBaseValueFromSourceEntity";
    if nodes.flag(node, &field(fetches))? {
        return Err(broken(fetches, "require false"));
    }
    let from_board = nodes.flag(node, &field("loadFromBlackboard"))?;
    Ok(Change {
        attribute,
        operation,
        key: from_board.then_some(key),
        value: nodes.number(node, &field("value"))?,
    })
}

/// Not listed is what native reads only under a listed field: 32E4734.
fn if_target(nodes: &Nodes<'_>, node: usize) -> std::result::Result<Node, Broken> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_motionMask": "\"FLY_ONLY\"",
        "_checkTargetAlive": "false",
        "_checkApplyWay": "false",
        "_checkTargetUnitType": "false",
        "_checkTargetFree": "false",
        "_checkMotionTargetFree": "false",
    };
    nodes.require(node, wants)?;
    Ok(Node::IfFlies)
}

/// 32EFBF8. It asks for the token whatever it asks of the source (32F00F0).
fn check_blocked(nodes: &Nodes<'_>, node: usize) -> std::result::Result<Node, Broken> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_checkBlockedBySource": "false",
        "_checkBlockedBySourceToken": "false",
        "_checkBlockedCount": "false",
    };
    nodes.require(node, wants)?;
    Ok(Node::IfBlocked)
}

/// 32285D8, without what it reads only under a listed field.
fn atk_scale_up(
    nodes: &Nodes<'_>,
    node: usize,
    board: &Blackboard,
) -> std::result::Result<Node, Broken> {
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterProjectileKey": "\"\"",
        "_cancelIfAtkScaleZero": "false",
        "_overwriteAtkScale": "false",
    };
    nodes.require(node, wants)?;
    let key = nodes.key(node, "_atkScaleKey")?;
    let scale = number(board, key, nodes.number(node, "_defaultValue")?)?;
    Ok(Node::AtkScaleUp(scale))
}

/// 322C0B4, without what it reads only under a listed field. A smaller scale could leave a change that
/// native takes for none, after the events that come before one.
fn damage_scale(
    nodes: &Nodes<'_>,
    node: usize,
    board: &Blackboard,
) -> std::result::Result<Node, Broken> {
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
    nodes.require(node, wants)?;
    let scale = number(board, "damage_scale", 1.)?;
    if scale < Fp::from(1) {
        return Err(("blackboard[damage_scale]".into(), "require at least 1"));
    }
    Ok(Node::DamageScale(scale))
}

/// 31D48D8. The fields not listed only decide whether the number shows. It reads the entry as an int
/// (4352884).
fn modify_cost(
    nodes: &Nodes<'_>,
    node: usize,
    board: &Blackboard,
) -> std::result::Result<Node, Broken> {
    nodes.require(node, wants! { "_sourceType": "\"BUFF_OWNER\"" })?;
    let key = nodes.key(node, "_blackboardKey")?;
    let cost = number(board, key, 0.)?;
    if cost != Fp::from(cost.as_int()) {
        return Err((format!("blackboard[{key}]"), "require an integer"));
    }
    Ok(Node::ModifyCost(cost.as_int()))
}

/// 31D7184. The start switches to the mode of the board, and the finish back to the default one.
fn switch_mode(
    nodes: &Nodes<'_>,
    node: usize,
    event: BuffEvent,
    board: &Blackboard,
) -> std::result::Result<Node, Broken> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_restartFSM": "false",
    };
    nodes.require(node, wants)?;
    if event == BuffEvent::Finish {
        nodes.require(node, wants! { "_restoreDefault": "true" })?;
        return Ok(Node::SwitchMode(None));
    }
    let wants = wants! {
        "_restoreDefault": "false",
        "_loadModeFromBlackboard": "true",
    };
    nodes.require(node, wants)?;
    let mode = number(board, MODE, nodes.number(node, "_modeIndex")?)?;
    Ok(Node::SwitchMode(Some(mode.as_int() as usize)))
}

/// 327A3D8, without what it reads only under a listed field.
fn knockback(
    nodes: &Nodes<'_>,
    node: usize,
    board: &Blackboard,
) -> std::result::Result<Node, Broken> {
    let wants = wants! {
        "_source": "\"SOURCE\"",
        "_target": "\"TARGET\"",
        "_useSourceDirection": "false",
    };
    nodes.require(node, wants)?;
    Ok(Node::Knockback(force(board)?))
}

/// 3260210. Without `_skipModifierEvent` the heal would have the events of any other.
fn heal(nodes: &Nodes<'_>, node: usize, board: &Blackboard) -> std::result::Result<Node, Broken> {
    let wants = wants! {
        "_healTarget": "\"BUFF_OWNER\"",
        "_getMaxHpFromTarget": "false",
        "_ignoreHealFree": "false",
        "_skipModifierEvent": "true",
    };
    nodes.require(node, wants)?;
    let share = number(board, "hp_ratio", 0.)?;
    if share < Fp::from(0) {
        let rule = "require a nonnegative number";
        return Err(("blackboard[hp_ratio]".into(), rule));
    }
    Ok(Node::HealViaMaxHpRatio(share))
}

/// The template of a buff that a counter, the end or a hit of a skill, or a common ability creates.
pub(super) const EMPTY: &str = "empty";
/// That of a buff that a skill puts on its operator and that holds a mode.
const SWITCH_MODE: &str = "switch_mode";
/// The entry of its board that names the mode.
const MODE: &str = "mode";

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

    /// What the last of the templates `names` does for a buff that `comes` so with this `board`: the
    /// nodes of its events, which their moments bring and not the order of their keys. Those before it
    /// in `names` create it. An error names the first place in it that a run does not execute.
    fn read(
        &mut self,
        names: &[&str],
        comes: Comes,
        board: &Blackboard,
        fail: &dyn Fn(Broken) -> LoadError,
    ) -> Result<Lists> {
        let name = names[names.len() - 1];
        let path = format!("template {name}");
        let missing = || fail((path.clone(), "require a template of this name"));
        let template = self.get(name)?.cloned().ok_or_else(missing)?;
        let events = format!("{path}.eventToActions");
        let Some(listed) = template["eventToActions"].as_object() else {
            return Err(fail((events, "require an object")));
        };
        let mut lists = BTreeMap::new();
        for (key, nodes) in listed {
            let path = format!("{events}.{key}");
            let mut known = EVENTS.iter().filter(|(_, event)| comes.hears(*event));
            let Some(&(_, event)) = known.find(|(name, _)| name == key) else {
                let rule = match comes {
                    Comes::Inert => "require no action",
                    _ => "require only events that a run brings to a buff that comes so",
                };
                return Err(fail((path, rule)));
            };
            let Some(list) = nodes.as_array() else {
                return Err(fail((path, "require a list of nodes")));
            };
            let nodes = Nodes { path, list };
            let read = |node| self.node((names, event), &nodes, node, comes, board, fail);
            let read = (0..list.len()).map(read).collect::<Result<_>>()?;
            lists.insert(event, read);
        }
        if template["onEventPriority"] != "DEFAULT" {
            let field = format!("{path}.onEventPriority");
            return Err(fail((field, "require DEFAULT")));
        }
        Ok(Arc::new(lists))
    }

    /// The node at a place in the list of `event` of the last of the templates `names`. This and
    /// [`Comes::hears`] say alone which class an event admits: one whose operand the class works on,
    /// with the fields that a run executes. Each class here lets a buff run it.
    fn node(
        &mut self,
        (names, event): (&[&str], BuffEvent),
        nodes: &Nodes<'_>,
        node: usize,
        comes: Comes,
        board: &Blackboard,
        fail: &dyn Fn(Broken) -> LoadError,
    ) -> Result<Node> {
        use BuffEvent::{
            BeforeTrySetHpZero, CalculateDamage, Finish, OutputDamage, PostTrySetHpZero, Start,
            TakeDamage, TargetKilled,
        };
        let class = nodes.get(node, "$type").as_str().and_then(|class| {
            let class = class.strip_prefix("Torappu.Battle.Action.Nodes+")?;
            class.strip_suffix(", Assembly-CSharp")
        });
        let at = |(field, rule): Broken| fail((nodes.field(node, &field), rule));
        let read = match (event, comes, class.unwrap_or_default()) {
            (_, _, "AlwaysNext") => Ok(Node::AlwaysNext),
            (_, _, "IfNot") => Ok(Node::IfNot),
            (Start | Finish, Comes::Cast, "SwitchMode") => switch_mode(nodes, node, event, board),
            (Start, Comes::Push, "Knockback") => {
                self.forces()?;
                knockback(nodes, node, board)
            }
            (Start, Comes::Created, "HealViaMaxHpRatio") => heal(nodes, node, board),
            (Start, Comes::Created, "CreateBuff")
            | (TakeDamage | PostTrySetHpZero, _, "CreateBuff") => {
                if comes == Comes::Foreign {
                    return Err(at(("$type".into(), FOREIGN)));
                }
                let (receiver, comes) = match event {
                    TakeDamage => (Receiver::HitSource, Comes::Inert),
                    _ => (Receiver::BuffOwner, Comes::Created),
                };
                let (buff, group) = new_buff(nodes, node, receiver, board).map_err(at)?;
                let field = "_buff.templateKey";
                let next = nodes.key(node, field).map_err(at)?;
                if names.contains(&next) {
                    let rule = "require a template that does not create itself";
                    return Err(at((field.into(), rule)));
                }
                if self.get(next)?.is_none() {
                    let field = format!("{field} {next}");
                    return Err(at((field, "require a template of this name")));
                }
                let lists = self.read(&[names, &[next]].concat(), comes, board, fail)?;
                // It would join a group behind the buffs that its start brings (274D708, 274D7A4).
                if group.is_some() && lists.contains_key(&Start) {
                    let rule = "require true for a buff with a start";
                    return Err(at(("_buff.disableOverride".into(), rule)));
                }
                // One that its group does not take still has its finish (274D7B4), and one with a
                // modifier can bring others in its finish, before it leaves the group.
                let plain = lists.is_empty() && buff.modifiers.is_empty();
                if group.as_ref().is_some_and(|group| group.unique) && !plain {
                    let rule = "require DEFAULT for a buff with nodes or modifiers";
                    return Err(at(("_buff.overrideType".into(), rule)));
                }
                let passive = Passive { buff, lists, group };
                Ok(Node::CreateBuff(receiver, passive))
            }
            (TakeDamage, _, "Evade") => evade(nodes, node, board),
            (TakeDamage, _, "VertifyTarget") => verify_target(nodes, node),
            (CalculateDamage, _, "IfTarget") => if_target(nodes, node),
            (CalculateDamage, _, "CheckBlocked") => check_blocked(nodes, node),
            (CalculateDamage, _, "AtkScaleUp") => atk_scale_up(nodes, node, board),
            (OutputDamage, _, "DamageScale") => damage_scale(nodes, node, board),
            (TargetKilled, _, "ModifyCost") => modify_cost(nodes, node, board),
            (BeforeTrySetHpZero, _, "ConsumeTrySetHpZeroModifier") => {
                let wants = wants! {
                    "_blockThisHpSet": "false",
                    "_dontConsumeWhenUndeadable": "true",
                };
                let checked = nodes.require(node, wants);
                checked.map(|()| Node::ConsumeTrySetHpZeroModifier)
            }
            (PostTrySetHpZero, _, "IsConsumerOfTrySetHpZeroModifier") => {
                Ok(Node::IsConsumerOfTrySetHpZeroModifier)
            }
            (PostTrySetHpZero, _, "FinishBuff") => {
                let wants = wants! {
                    "_decCntIfStack": "false",
                    "_updateOverrideMap": "true",
                };
                nodes.require(node, wants).map(|()| Node::FinishBuff)
            }
            (event, comes, _) => {
                let rule = match (event, comes) {
                    (Start, Comes::Push) => "require Knockback, AlwaysNext or IfNot",
                    (Start, Comes::Created) => {
                        "require HealViaMaxHpRatio, CreateBuff, AlwaysNext or IfNot"
                    }
                    (Start | Finish, _) => "require SwitchMode, AlwaysNext or IfNot",
                    (TakeDamage, _) => {
                        "require Evade, VertifyTarget, CreateBuff, AlwaysNext or IfNot"
                    }
                    (CalculateDamage, _) => {
                        "require IfTarget, CheckBlocked, AtkScaleUp, AlwaysNext or IfNot"
                    }
                    (OutputDamage, _) => "require DamageScale, AlwaysNext or IfNot",
                    (TargetKilled, _) => "require ModifyCost, AlwaysNext or IfNot",
                    (BeforeTrySetHpZero, _) => {
                        "require ConsumeTrySetHpZeroModifier, AlwaysNext or IfNot"
                    }
                    (PostTrySetHpZero, _) => {
                        "require IsConsumerOfTrySetHpZeroModifier, CreateBuff, FinishBuff, \
                         AlwaysNext or IfNot"
                    }
                };
                Err(("$type".into(), rule))
            }
        };
        read.map_err(at)
    }

    /// Whether the forces of a push are those that it takes (2735E20).
    fn forces(&self) -> Result<()> {
        let table = read::json(&self.constants)?;
        let mut table = Field::root(&self.constants, &table).object()?;
        let forces = table.get("pushForces")?;
        let found = forces.items()?.map(|force| force.float());
        let same = found.collect::<Result<Vec<_>>>()? == PUSH_FORCES;
        forces.require(same, "require [0, 100, 200, 400, 450, 530, 580]")?;
        let zero = table.get("pushForceZeroIndex")?;
        zero.require(zero.int()? == PUSH_ZERO_INDEX, "require 3")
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
