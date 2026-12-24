use super::assembly::{Assembly, Parameters};
use super::blackboard::{Blackboard, BlackboardValue};
use super::grant::{Grant, Holder};
use super::parameters::{CandidateParameters, PartPrefab, PartPrefabs};
use super::prefab::{
    ATTRIBUTES, ActiveCast, ActivePrefab, Broken, Change, Lifetime, ModulePart, PUSH,
    PassivePrefab, PrefabData, SkillPrefab, Start, TalentPrefab, TraitPrefab,
};
use super::read::{self, Field, Result, unsupported};
use super::skill::{Beside, LIFETIME, REMAINING_TIME, force, modifiers, number};
use super::squad::tiles;
use super::{GameData, LoadError, Member, SkillCast, SkillConfig, no_attack};
use crate::engine::{Attribute, Buff, Flag, Fp, Operation, PUSH_FORCES, PUSH_ZERO_INDEX};
use crate::entity::{
    AbilityData, AbilityGroup, AbilityId, Attack, Base, BuffEvent, Content, DamageType, Group,
    Grouping, HitBuff, Limit, Lists, Node, Order, Reach, Receiver, Rules, Selector, TargetSide,
};
use crate::trace::token;
use serde_core::Deserializer;
use serde_core::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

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
    /// What its trait puts on it while it blocks anyone.
    pub blocking: Vec<Passive>,
    /// What each of its heals puts on the target, in the order in which the talents attach it.
    pub attached: Vec<HitBuff>,
    /// The nodes of the buff that a cast of its skill puts on it.
    pub cast: Lists,
    /// Those that a node casts: the common ones, then those of the talents.
    pub abilities: Vec<AbilityData>,
    /// Every buff of these and of the skill.
    pub grants: Vec<Grant>,
}

/// What gives a member buffs: a row of a table, or abilities of its prefab.
struct Origin<'a> {
    m: &'a Member,
    file: &'a Path,
    name: String,
    board: &'a Blackboard,
}

impl<'a> Origin<'a> {
    fn new(m: &'a Member, file: &'a Path, name: String, board: &'a Blackboard) -> Self {
        Self {
            m,
            file,
            name,
            board,
        }
    }

    fn reject(&self, field: &str, rule: &'static str) -> LoadError {
        let field = format!("{} {field}", self.name);
        self.m.reject(self.file, &field, rule)
    }
}

impl Talents {
    /// The active talents of `unit`, which is `m`. The hits `beside` its skill get the nodes of their
    /// templates here, and its module has `parts` with a prefab. Its abilities are to follow the
    /// `attacks` that it has already. An error names the first thing in them that a run does not execute.
    pub fn read(
        prefabs: &PrefabData,
        m: &Member,
        (unit, beside, parts): (&Assembly<'_>, &mut Beside, &PartPrefabs),
        attacks: usize,
        reach: impl Fn(&str) -> Result<Reach>,
        templates: &mut Templates<'_>,
        file: &Path,
    ) -> Result<Self> {
        let Parameters::Member(parameters) = &unit.parameters else {
            unreachable!("only a member has a squad entry")
        };
        let mut talents = Self::default();
        let known = prefabs.graph(&m.character)?.talents.iter();
        let own = prefabs
            .talents(&m.character)
            .iter()
            .map(|prefab| prefab.as_ref());
        let added = prefabs.module_talent(parts.talent.as_ref())?;
        let added = added.map(|(definition, prefab)| (definition, Ok(prefab)));
        let known: Vec<_> = added.into_iter().chain(known.zip(own)).collect();
        for (definition, _) in &known {
            if parameters.keyed(&definition.key).next().is_some() {
                talents.default_mode = definition.default_mode.unwrap_or(talents.default_mode);
            }
        }
        let known = known.into_iter().filter_map(|(definition, prefab)| {
            let candidate = parameters.keyed(&definition.key).next()?;
            let mut active = unit.talents.iter();
            let talent = active.find(|t| t.definition.path_id == definition.path_id)?;
            Some((talent, prefab, candidate))
        });
        let known: Vec<_> = known.collect();
        let actives = prefabs.actives(&m.character);
        let cast = known.iter().flat_map(|(_, prefab, _)| *prefab);
        let cast = actives.iter().chain(cast.flat_map(|prefab| &prefab.active));
        templates.own = Own::new(prefabs, unit.skill.as_ref(), cast, attacks);
        if let (Some(row), Some(skill)) = (&parameters.skill, &unit.skill) {
            let name = format!("{}.{}", m.character, row.board.source);
            let origin = Origin::new(m, file, name, &row.board.blackboard);
            talents.skill(&origin, &skill.cast, beside, templates)?;
        }
        let empty = Blackboard::default();
        let name = format!("{}._commonAbilities", m.character);
        let origin = Origin::new(m, file, name, &empty);
        talents.commons(&origin, prefabs, attacks, templates)?;
        for (talent, prefab, candidate) in known {
            let mut board = Blackboard::default();
            for entry in &talent.received {
                board.put(entry.key.clone(), entry.value.clone());
            }
            let origin = Origin::new(m, file, candidate.board.source.to_string(), &board);
            let prefab = prefab.map_err(|(field, rule)| origin.reject(field, rule))?;
            let talent = (talent.definition.mode, prefab, candidate);
            talents.talent(&origin, talent, prefabs, attacks, &reach, templates)?;
        }
        let own_trait = own_trait(prefabs, m, parts.trait_ability.as_ref())?;
        if let Some(own_trait) = own_trait.filter(|own| own.buffs().next().is_some()) {
            // Without data the board is empty (2B6D664-A4).
            let candidate = parameters.trait_candidate.as_ref();
            let own = candidate.map(|c| (c.board.source.to_string(), &c.board.blackboard));
            let (name, board) = own.unwrap_or((format!("{}.trait", m.character), &empty));
            let origin = Origin::new(m, file, name, board);
            talents.trait_ability(&origin, own_trait, candidate, templates)?;
        }
        Ok(talents)
    }

    /// What the `cast` of its skill gives, with what is `beside` it.
    fn skill(
        &mut self,
        origin: &Origin<'_>,
        cast: &SkillCast,
        Beside { after, hits, .. }: &mut Beside,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let fail = |(field, rule): Broken| origin.reject(&field, rule);
        let first = match cast {
            SkillCast::Buff(cast) => Some(&cast.buff),
            SkillCast::Attack { .. } => None,
        };
        let buffs = first.into_iter().chain(&*after);
        let grants = buffs.map(|buff| Grant::skill(buff, origin.name.clone()));
        self.grants.extend(grants);
        for (hit, template, independent) in hits {
            let Passive { buff, lists, group } = &mut hit.passive;
            let name = origin.name.clone();
            let (comes, mut grant) = if buff.is_over() {
                (Comes::Push, Grant::push(&buff.key, name))
            } else {
                let grant = Grant::new(buff, group.as_ref(), Holder::Enemies, name);
                (Comes::Inert, grant)
            };
            *lists = templates.read(&[template], comes, origin.board, &fail)?;
            grant.independent = *independent;
            self.grants.push(grant);
        }
        if let SkillCast::Buff(cast) = cast {
            let mut board = origin.board.clone();
            let (template, comes) = match cast.mode {
                Some(mode) => {
                    board.put(MODE.into(), BlackboardValue::Number(mode as f32));
                    (SWITCH_MODE, Comes::Cast)
                }
                None => (EMPTY, Comes::Inert),
            };
            self.cast = templates.read(&[template], comes, &board, &fail)?;
        }
        if after.is_some() {
            templates.read(&[EMPTY], Comes::Inert, origin.board, &fail)?;
        }
        Ok(())
    }

    /// Its common abilities: those that give it buffs, then those that a node casts.
    fn commons(
        &mut self,
        origin: &Origin<'_>,
        prefabs: &PrefabData,
        attacks: usize,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let commons = prefabs.commons(&origin.m.character);
        if !commons.is_empty() {
            let fail = |(field, rule): Broken| origin.reject(&field, rule);
            templates.read(&[EMPTY], Comes::Inert, origin.board, &fail)?;
            let to = (Holder::Own, Comes::Own);
            self.passives = passives(commons, to, origin, templates, &mut self.grants)?;
        }
        for active in prefabs.actives(&origin.m.character) {
            self.castable(origin, prefabs, active, attacks, templates)?;
        }
        Ok(())
    }

    /// A talent of this `mode`, which `candidate` configures.
    fn talent(
        &mut self,
        origin: &Origin<'_>,
        (mode, prefab, candidate): (Option<usize>, &TalentPrefab, &CandidateParameters),
        prefabs: &PrefabData,
        attacks: usize,
        reach: &impl Fn(&str) -> Result<Reach>,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let range = candidate.range_id.as_deref().filter(|id| !id.is_empty());
        let aura = prefab.aura.as_ref();
        if range.is_some()
            && candidate.attack_range().is_none()
            && aura.is_none_or(|aura| aura.tags.is_some())
        {
            let rule = "require none, or talent_override_rangeid_flag for its mode";
            return Err(origin.reject("rangeId", rule));
        }
        if let Some(active) = &prefab.active {
            return self.castable(origin, prefabs, active, attacks, templates);
        }
        // Those of another mode than the first come while it is on the field.
        let own = match mode {
            Some(mode) if mode != self.default_mode => Comes::Given,
            _ => Comes::Own,
        };
        let mut read = |prefabs: &[PassivePrefab], holder, comes| {
            let to = (holder, comes);
            passives(prefabs, to, origin, templates, &mut self.grants)
        };
        let attached = read(&prefab.attached, Holder::Healed, Comes::Foreign)?;
        self.attached
            .extend(attached.into_iter().map(|passive| HitBuff {
                passive,
                attached: true,
            }));
        let passives = read(&prefab.passives, Holder::Own, own)?;
        let aura = aura.map(|aura| {
            let missing = || origin.reject("rangeId", "require a range key");
            let (among, holder) = match &aura.tags {
                Some(tags) => (Among::Tagged(tags.clone()), Holder::Tagged),
                None => {
                    let reach = reach(range.ok_or_else(missing)?)?;
                    (Among::Others(reach), Holder::Others)
                }
            };
            let buffs = read(&aura.buffs, holder, Comes::Foreign)?;
            Ok(Aura { among, buffs })
        });
        let aura = aura.transpose()?;
        let mut auras = self.active.iter().filter(|other| other.aura.is_some());
        if aura.is_some() && auras.any(|other| other.mode == mode) {
            return Err(origin.reject("AuraAbility", "require one aura per mode"));
        }
        self.active.push(ActiveTalent {
            mode,
            passives,
            aura,
        });
        Ok(())
    }

    /// The ability that is its trait, with the data of `candidate`.
    fn trait_ability(
        &mut self,
        origin: &Origin<'_>,
        own: &TraitPrefab,
        candidate: Option<&CandidateParameters>,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        // With a key it is a talent, and the ability gets no data (2B6D620-58).
        for (field, value) in [
            ("prefabKey", candidate.and_then(|c| c.prefab_key.as_deref())),
            ("rangeId", candidate.and_then(|c| c.range_id.as_deref())),
        ] {
            if value.is_some_and(|value| !value.is_empty()) {
                return Err(origin.reject(field, "require none for a trait with an ability"));
            }
        }
        // The BlockedToggleChecker takes it for one of its bounds (309C5C4).
        if !own.blocking.is_empty() && origin.board.get("cnt").is_some() {
            return Err(origin.reject("blackboard[cnt]", "require no such entry"));
        }
        let mut read = |prefabs: &[PassivePrefab], comes| {
            let to = (Holder::Own, comes);
            passives(prefabs, to, origin, templates, &mut self.grants)
        };
        self.passives.extend(read(&own.passives, Comes::Own)?);
        self.blocking = read(&own.blocking, Comes::Given)?;
        Ok(())
    }

    /// Adds the ability of `active`. The [`ActivePrefab`] of the operator follow its `attacks`.
    fn castable(
        &mut self,
        origin: &Origin<'_>,
        prefabs: &PrefabData,
        active: &ActivePrefab,
        attacks: usize,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let mut read = |buffs: &[PassivePrefab]| -> Result<Arc<[Passive]>> {
            let to = (Holder::Own, Comes::Given);
            Ok(passives(buffs, to, origin, templates, &mut self.grants)?.into())
        };
        let character = &origin.m.character;
        let attack = match &active.cast {
            ActiveCast::Buffs(buffs) => Attack::Buffs {
                buffs: read(buffs)?,
                lasts: false,
            },
            ActiveCast::Action {
                animation,
                cap,
                instant,
                buffs,
            } => prefabs.action(character, (animation, *cap, *instant), read(buffs)?)?,
            // Its children come after it.
            &ActiveCast::Sequence {
                ref children,
                always_next,
            } => Attack::Group(AbilityGroup {
                children: children.iter().map(|i| AbilityId(attacks + i)).collect(),
                kind: Grouping::Sequence { always_next },
            }),
        };
        let after = read(&active.after)?;
        self.abilities.push(no_attack(attack, after));
        Ok(())
    }
}

/// The ability that is the trait of `m`: that of its module, else its own.
fn own_trait<'a>(
    prefabs: &'a PrefabData,
    m: &Member,
    part: Option<&PartPrefab>,
) -> Result<Option<&'a TraitPrefab>> {
    let Some(part) = part else {
        return Ok(prefabs.own_trait(&m.character));
    };
    match prefabs.module_part(part)? {
        ModulePart::Trait(own) => Ok(Some(own)),
        ModulePart::Talent(..) => Err(unsupported(&part.file, &part.path, "require a trait")),
    }
}

/// The entry that has the lifetime of a buff of a talent.
const DURATION: &str = "duration";

/// The buffs of `prefabs` for `holder` from this `origin`. Whatever they can give goes to `grants`.
fn passives(
    prefabs: &[PassivePrefab],
    (holder, comes): (Holder, Comes),
    origin: &Origin<'_>,
    templates: &mut Templates<'_>,
    grants: &mut Vec<Grant>,
) -> Result<Vec<Passive>> {
    let board = origin.board;
    let fail = |(field, rule): Broken| origin.reject(&field, rule);
    let read = |p: &PassivePrefab| {
        let board = if p.addressed {
            let mut addressed = board.talent(&p.buff.key);
            // Only the lifetime falls back to the whole board (273FC58-273FE7C).
            if let (None, Some(value)) = (addressed.get(DURATION), board.get(DURATION)) {
                addressed.put(DURATION.into(), value.clone());
            }
            addressed
        } else {
            let mut joined = board.clone();
            joined.assign(&p.board);
            joined
        };
        let passive = passive(p, comes, &board, templates, &fail)?;
        let group = passive.group.as_ref();
        let mut given = Grant::new(&passive.buff, group, holder, origin.name.clone());
        given.independent = p.buff.independent;
        given.named = p.named.is_some();
        grants.push(given);
        created(&passive.lists, holder, &origin.name, grants);
        Ok(passive)
    };
    prefabs.iter().map(read).collect()
}

/// Adds to `grants` what the nodes of a buff for `holder` create, and the nodes of those buffs.
fn created(lists: &Lists, holder: Holder, source: &str, grants: &mut Vec<Grant>) {
    for (receiver, next) in lists.values().flat_map(|nodes| creates(nodes)) {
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

/// The buffs that these nodes create, and for whom.
fn creates(nodes: &[Node]) -> Vec<(Receiver, &Passive)> {
    let mut found = Vec::new();
    for node in flat(nodes) {
        match node {
            Node::CreateBuff(receiver, next) => found.push((*receiver, next)),
            Node::CreateDerivedBuff(next) => found.push((Receiver::BuffOwner, next)),
            _ => {}
        }
    }
    found
}

/// These nodes and those of their branches.
fn flat(nodes: &[Node]) -> Vec<&Node> {
    let mut found = Vec::new();
    for node in nodes {
        found.push(node);
        if let Node::IfMode {
            then, otherwise, ..
        } = node
        {
            found.extend(flat(then).into_iter().chain(flat(otherwise)));
        }
    }
    found
}

/// The place below `path` of the first of these nodes, or of those of their branches, for which `field`
/// names one of its fields.
fn place(
    nodes: &[Node],
    path: &str,
    field: &dyn Fn(&Node) -> Option<&'static str>,
) -> Option<String> {
    nodes.iter().enumerate().find_map(|(index, node)| {
        let path = format!("{path}[{index}]");
        if let Some(field) = field(node) {
            return Some(format!("{path}.{field}"));
        }
        let Node::IfMode {
            then, otherwise, ..
        } = node
        else {
            return None;
        };
        let branch = |nodes, name| place(nodes, &format!("{path}.{name}"), field);
        branch(then, THEN).or_else(|| branch(otherwise, OTHERWISE))
    })
}

/// The buff of `prefab` that `comes` so with its `board` (273F160).
fn passive(
    prefab: &PassivePrefab,
    comes: Comes,
    board: &Blackboard,
    templates: &mut Templates<'_>,
    fail: &dyn Fn(Broken) -> LoadError,
) -> Result<Passive> {
    let key = &prefab.buff.key;
    if board.get(REMAINING_TIME).is_some() {
        let field = format!("blackboard[{REMAINING_TIME}]");
        return Err(fail((field, "require no such entry")));
    }
    let lifetime = match prefab.lifetime {
        Lifetime::Instant => Some(Fp::from(0)),
        // A heal would give that of its own board (268CBD8-FC, 273F790-7BC), and a skill has one.
        Lifetime::Limited if board.get(DURATION).is_none() => {
            let field = format!("blackboard[{DURATION}]");
            return Err(fail((field, "require the lifetime of the buff")));
        }
        Lifetime::Limited => Some(number(board, DURATION, 0.).map_err(fail)?),
        Lifetime::Endless => None,
    };
    let lists = templates.read(&[&prefab.template], comes, board, fail)?;
    if let Some(start) = lists.get(&BuffEvent::Start) {
        let path = format!("template {}.eventToActions.ON_BUFF_START", prefab.template);
        let clears = |node: &Node| match node {
            Node::ClearAllBuffs(kept) if !kept.contains(key) => Some(RETAINED),
            _ => None,
        };
        if let Some(field) = place(start, &path, &clears) {
            let rule = "require ClearAllBuffs to retain the buff that runs it";
            return Err(fail((field, rule)));
        }
        // It would join a group behind the buffs that its start brings (274D708, 274D7A4).
        let creates = |node: &Node| match node {
            Node::CreateBuff(..) | Node::CreateDerivedBuff(_) if prefab.grouped => Some("$type"),
            _ => None,
        };
        if let Some(field) = place(start, &path, &creates) {
            let rule = "require no CreateBuff in the start of a buff that shares its key";
            return Err(fail((field, rule)));
        }
    }
    let buff = Buff {
        key: key.clone(),
        lifetime,
        modifiers: modifiers(&prefab.buff.modifiers, board).map_err(fail)?,
        flags: prefab.buff.flags.clone(),
    };
    if buff.is_over() && prefab.lifetime != Lifetime::Instant {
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

/// The events whose nodes a run executes.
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
const CREATE_BUFF: &str = "CreateBuff";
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
    /// From a common ability of its operator that is cast, or with the talent of another mode than its
    /// first: while the operator is on the field, so that its start runs.
    Given,
    /// From a hit whose buff ends with its start.
    Push,
    /// From a hit, a counter, a common ability or the end of a cast.
    Inert,
}

impl Comes {
    /// Whether a run brings it `event`. A finish also comes as the unit leaves.
    fn hears(self, event: BuffEvent) -> bool {
        let (start, finish) = (event == BuffEvent::Start, event == BuffEvent::Finish);
        match self {
            Self::Own => !start,
            Self::Foreign => !start && !finish,
            Self::Created => !finish,
            Self::Given => true,
            Self::Cast => start || finish,
            Self::Push => start,
            Self::Inert => false,
        }
    }
}

/// The branches of IfElse.
const THEN: &str = "_succeedNodes";
const OTHERWISE: &str = "_failNodes";
/// The keys that ClearAllBuffs keeps.
const RETAINED: &str = "_retainedBuffsWhenClear";

/// A list of nodes in a template, or one of them, with the buff that has it. What reads a node names a
/// field, or an entry of the board, below it.
struct Site<'a> {
    /// The template, behind those that create it.
    names: &'a [&'a str],
    event: BuffEvent,
    comes: Comes,
    board: &'a Blackboard,
    fail: &'a dyn Fn(Broken) -> LoadError,
    path: String,
    value: &'a Value,
}

impl<'a> Site<'a> {
    fn reject(&self, field: &str, rule: &'static str) -> LoadError {
        (self.fail)((format!("{}.{field}", self.path), rule))
    }

    fn get(&self, field: &str) -> &'a Value {
        let value = self.value.pointer(&format!("/{}", field.replace('.', "/")));
        value.unwrap_or(&Value::Null)
    }

    fn require(&self, wants: &[Want]) -> Result<()> {
        let mut wants = wants.iter();
        let broken = wants.find(|want| {
            let json = self.get(want.0).to_string();
            json != want.1
        });
        broken.map_or(Ok(()), |&(field, _, rule)| Err(self.reject(field, rule)))
    }

    /// The `value` at this `place` below it, for the same buff.
    fn at(&self, place: &str, value: &'a Value) -> Self {
        Self {
            path: format!("{}{place}", self.path),
            value,
            ..*self
        }
    }

    fn number(&self, field: &str) -> Result<f32> {
        let number = self.get(field).as_f64();
        let number = number.ok_or_else(|| self.reject(field, "require a number"))?;
        Ok(number as f32)
    }

    /// This entry of the board.
    fn entry(&self, key: &str, absent: f32) -> Result<Fp> {
        let entry = number(self.board, key, absent);
        entry.map_err(|(field, rule)| self.reject(&field, rule))
    }

    fn flag(&self, field: &str) -> Result<bool> {
        let flag = self.get(field).as_bool();
        flag.ok_or_else(|| self.reject(field, "require true or false"))
    }

    /// How many a list has, which can be null.
    fn elements(&self, field: &str) -> Result<usize> {
        match self.get(field) {
            Value::Null => Ok(0),
            Value::Array(list) => Ok(list.len()),
            _ => Err(self.reject(field, "require a list or null")),
        }
    }

    fn key(&self, field: &str) -> Result<&'a str> {
        let key = self.get(field).as_str().filter(|key| !key.is_empty());
        key.ok_or_else(|| self.reject(field, "require a key"))
    }
}

/// What reads a node of one class.
type Reader = fn(&mut Templates<'_>, &Site<'_>) -> Result<Node>;

/// Every class of node that a run executes, whether `event` admits it in a buff that `comes` so and
/// [`Comes::hears`] the event, and what reads it. An event admits a class whose operand it has, and
/// each class here lets a buff run it.
fn classes(event: BuffEvent, comes: Comes) -> [(&'static str, bool, Reader); 25] {
    use BuffEvent::{
        BeforeTrySetHpZero, CalculateDamage, Finish, OutputDamage, PostTrySetHpZero, Start,
        TakeDamage, TargetKilled,
    };
    // Whether the buff is on the operator that is being read, whose abilities and place its nodes mean.
    // One of an aura is on another operator, a push on an enemy (322EDAC).
    let own = !matches!(comes, Comes::Foreign | Comes::Push);
    let edge = matches!(event, Start | Finish);
    let (tries, tried) = (event == BeforeTrySetHpZero, event == PostTrySetHpZero);
    let casts = own && (edge || tries);
    let given = event == Start && comes == Comes::Given;
    let brought = event == Start && matches!(comes, Comes::Created | Comes::Given);
    let struck = (event == TakeDamage || tries || tried) && comes != Comes::Foreign;
    let switches = edge && matches!(comes, Comes::Cast | Comes::Given);
    [
        ("Knockback", comes == Comes::Push, knockback),
        ("Evade", event == TakeDamage, evade),
        ("VertifyTarget", event == TakeDamage, verify_target),
        ("IfTarget", event == CalculateDamage, if_target),
        ("CheckBlocked", event == CalculateDamage, check_blocked),
        ("AtkScaleUp", event == CalculateDamage, atk_scale_up),
        ("DamageScale", event == OutputDamage, damage_scale),
        ("ModifyCost", event == TargetKilled, modify_cost),
        ("ConsumeTrySetHpZeroModifier", tries, |_, node| {
            let wants = wants! {
                "_blockThisHpSet": "false",
                "_dontConsumeWhenUndeadable": "true",
            };
            node.require(wants)?;
            Ok(Node::ConsumeTrySetHpZeroModifier)
        }),
        ("IsConsumerOfTrySetHpZeroModifier", tried, |_, _| {
            Ok(Node::IsConsumerOfTrySetHpZeroModifier)
        }),
        ("FinishBuff", tried, |_, node| {
            let wants = wants! {
                "_decCntIfStack": "false",
                "_updateOverrideMap": "true",
            };
            node.require(wants)?;
            Ok(Node::FinishBuff)
        }),
        ("ClearAllBuffs", given, clear_all_buffs),
        ("InterruptCharacterSkill", given, interrupt_skill),
        ("OnRallyPointLikeReborn", given, |_, node| {
            node.require(wants! { "_targetType": "\"TARGET\"" })?;
            Ok(Node::OnRallyPointLikeReborn)
        }),
        ("ClearCharacterSp", given, |_, node| {
            let wants = wants! {
                "_forceFlag": "false",
                "_charFrom": "\"BUFF_OWNER\"",
            };
            node.require(wants)?;
            Ok(Node::ClearCharacterSp)
        }),
        ("SwitchMode", switches, switch_mode),
        ("TriggerAbility", casts, trigger_ability),
        ("HealViaMaxHpRatio", brought, heal),
        (CREATE_BUFF, brought || struck, create_buff),
        ("FinishDerivedBuff", casts, |_, node| {
            node.require(wants! { "_updateOverrideMap": "true" })?;
            Ok(Node::FinishDerivedBuff)
        }),
        ("SpShowBuff", own && edge, |_, node| {
            node.require(wants! { "_targetType": "\"BUFF_OWNER\"" })?;
            Ok(Node::SpShowBuff)
        }),
        ("AOEDamage", own && edge, aoe_damage),
        ("IfElse", comes != Comes::Push, if_else),
        ("AlwaysNext", true, |_, _| Ok(Node::AlwaysNext)),
        ("IfNot", true, |_, _| Ok(Node::IfNot)),
    ]
}

/// The rule that names the [`classes`] of a place, made once.
fn admitted(event: BuffEvent, comes: Comes) -> &'static str {
    static RULES: [[OnceLock<String>; EVENTS.len()]; Comes::Inert as usize + 1] =
        [const { [const { OnceLock::new() }; EVENTS.len()] }; Comes::Inert as usize + 1];
    RULES[comes as usize][event as usize].get_or_init(|| {
        let admitted = classes(event, comes).into_iter().filter(|class| class.1);
        let names: Vec<_> = admitted.map(|class| class.0).collect();
        let last = names.len() - 1;
        format!("require {} or {}", names[..last].join(", "), names[last])
    })
}

fn evade(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    node.require(wants! { "_applyWayFilter": "\"ALL\"" })?;
    let (physical, arts) = match node.get("_damageMask").as_str() {
        Some("PHYSICAL") => (true, false),
        Some("MAGICAL") => (false, true),
        Some("PHYSICAL_AND_MAGICAL") => (true, true),
        _ => {
            let rule = "require PHYSICAL, MAGICAL or PHYSICAL_AND_MAGICAL";
            return Err(node.reject("_damageMask", rule));
        }
    };
    Ok(Node::Evade {
        physical,
        arts,
        probability: node.entry("prob", 0.)?,
    })
}

/// Not listed is what native reads only under a listed field: 32F6DDC, TargetOptions 2B25538.
fn verify_target(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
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
    node.require(wants)?;
    Ok(Node::VerifyTarget)
}

/// The buff of a CreateBuff 31B13F0 for this `receiver`, and its group. Not listed is what
/// only effects, sounds and the previews read, and what native reads only under a listed field.
/// The triggers of the buff run nothing, for no node can have their event.
fn new_buff(node: &Site<'_>, receiver: Receiver) -> Result<(Buff, Option<Group>)> {
    let wants = wants! {
        "_useSpecialBuffSource": "false",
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
    node.require(wants)?;
    // Native reads through it (274DCD8-DC), unlike each of its lists.
    if !node.get("_buff.attributes").is_object() {
        return Err(node.reject("_buff.attributes", "require an object"));
    }
    let flags = "_buff.attributes.abnormalFlags";
    let undeadable = node.get(flags) == &serde_json::json!(["UNDEADABLE"]);
    if node.elements(flags)? != 0 && !(undeadable && receiver == Receiver::BuffOwner) {
        let rule = "require none, or UNDEADABLE on the owner of the buff";
        return Err(node.reject(flags, rule));
    }
    for flags in [
        "_buff.attributes.abnormalImmunes",
        "_buff.attributes.abnormalAntis",
        "_buff.attributes.abnormalCombos",
        "_buff.attributes.abnormalComboImmunes",
    ] {
        if node.elements(flags)? != 0 {
            return Err(node.reject(flags, "require none"));
        }
    }
    // Its triggers never run out.
    if node.get("_buff.triggerLifeType") != "INFINITY" {
        let wants = wants! {
            "_buff.triggerLifeType": "\"IMMEDIATELY\"",
            "_buff.triggerInterval": "-1.0",
        };
        node.require(wants)?;
    }
    let alone = node.flag("_buff.disableOverride")?;
    let unique = !alone && node.get("_buff.overrideType") == "UNIQUE";
    if !alone {
        let wants = wants! {
            "_buff.overrideKey": "null",
            "_buff.maxStackCnt": "1",
            "_buff.priority": "-1",
            "_buff.priorityBBKeys": "[]",
        };
        node.require(wants)?;
        if !unique {
            node.require(wants! { "_buff.overrideType": "\"DEFAULT\"" })?;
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
    node.require(wants)?;
    let key = node.get("_buff.buffKey").as_str().and_then(token);
    let key = key.ok_or_else(|| node.reject("_buff.buffKey", "require one word"))?;
    let list = "_buff.attributes.attributeModifiers";
    let changes = (0..node.elements(list)?).map(|i| change(node, &format!("{list}.{i}")));
    let changes = changes.collect::<Result<Vec<_>>>()?;
    let kind = "_buff.lifeTimeType";
    let lifetime = match node.get(kind).as_str() {
        Some("INFINITY") => None,
        Some("LIMITED") => {
            let own = node.number("_buff.lifeTime")?;
            Some(node.entry(DURATION, own)?)
        }
        _ => return Err(node.reject(kind, "require LIMITED or INFINITY")),
    };
    let modifiers = modifiers(&changes, node.board);
    let buff = Buff {
        key: key.into(),
        lifetime,
        modifiers: modifiers.map_err(|(field, rule)| node.reject(&field, rule))?,
        flags: undeadable.then_some(Flag::Undeadable).into_iter().collect(),
    };
    if buff.is_over() {
        return Err(match node.board.get(DURATION) {
            Some(_) => node.reject(&format!("blackboard[{DURATION}]"), LIFETIME),
            None => node.reject(kind, "require INFINITY, or a lifetime"),
        });
    }
    let group = Group {
        unique,
        ..buff.group()
    };
    Ok((buff, (!alone).then_some(group)))
}

/// The AttributeModifier `at` this place of a node.
fn change(node: &Site<'_>, at: &str) -> Result<Change> {
    let field = |name: &str| format!("{at}.{name}");
    let text = |name: &str| node.get(&field(name)).as_str().unwrap_or_default();
    let broken = |name: &str, rule| node.reject(&field(name), rule);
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
    if node.flag(&field(fetches))? {
        return Err(broken(fetches, "require false"));
    }
    let from_board = node.flag(&field("loadFromBlackboard"))?;
    Ok(Change {
        attribute,
        operation,
        key: from_board.then_some(key),
        value: node.number(&field("value"))?,
    })
}

/// Not listed is what native reads only under a listed field: 32E4734.
fn if_target(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_motionMask": "\"FLY_ONLY\"",
        "_checkTargetAlive": "false",
        "_checkApplyWay": "false",
        "_checkTargetUnitType": "false",
        "_checkTargetFree": "false",
        "_checkMotionTargetFree": "false",
    };
    node.require(wants)?;
    Ok(Node::IfFlies)
}

/// 32EFBF8. It asks for the token whatever it asks of the source (32F00F0).
fn check_blocked(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_checkBlockedBySource": "false",
        "_checkBlockedBySourceToken": "false",
        "_checkBlockedCount": "false",
    };
    node.require(wants)?;
    Ok(Node::IfBlocked)
}

/// 32285D8, without what it reads only under a listed field.
fn atk_scale_up(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterProjectileKey": "\"\"",
        "_cancelIfAtkScaleZero": "false",
        "_overwriteAtkScale": "false",
    };
    node.require(wants)?;
    let key = node.key("_atkScaleKey")?;
    let scale = node.entry(key, node.number("_defaultValue")?)?;
    Ok(Node::AtkScaleUp(scale))
}

/// 322C0B4, without what it reads only under a listed field. A smaller scale could leave a change that
/// native takes for none, after the events that come before one.
fn damage_scale(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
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
    node.require(wants)?;
    let scale = node.entry("damage_scale", 1.)?;
    if scale < Fp::from(1) {
        return Err(node.reject("blackboard[damage_scale]", "require at least 1"));
    }
    Ok(Node::DamageScale(scale))
}

/// 31D48D8. The fields not listed only decide whether the number shows. It reads the entry as an int
/// (4352884).
fn modify_cost(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    node.require(wants! { "_sourceType": "\"BUFF_OWNER\"" })?;
    let key = node.key("_blackboardKey")?;
    let cost = node.entry(key, 0.)?;
    if cost != Fp::from(cost.as_int()) {
        return Err(node.reject(&format!("blackboard[{key}]"), "require an integer"));
    }
    Ok(Node::ModifyCost(cost.as_int()))
}

/// 31D7184. The start switches to the mode of the board, and the finish back to the default one. Only
/// that of a buff which an ability gives restarts the state; the finish of one can come as its unit
/// leaves, which has none any more (2BCEEB4).
fn switch_mode(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    node.require(wants! { "_targetType": "\"TARGET\"" })?;
    let restart = node.flag("_restartFSM")?;
    if restart && (node.event, node.comes) != (BuffEvent::Start, Comes::Given) {
        return Err(node.reject("_restartFSM", "require false"));
    }
    if node.event == BuffEvent::Finish {
        node.require(wants! { "_restoreDefault": "true" })?;
        return Ok(Node::SwitchMode {
            mode: None,
            restart: false,
        });
    }
    let wants = wants! {
        "_restoreDefault": "false",
        "_loadModeFromBlackboard": "true",
    };
    node.require(wants)?;
    let index = "_modeIndex";
    let mode = usize::try_from(node.entry(MODE, node.number(index)?)?.as_int());
    let mode = mode.map_err(|_| node.reject(index, "require the index of a mode"))?;
    if restart {
        t.own.stays(node, "_restartFSM")?;
    }
    if node.comes == Comes::Given {
        t.modes.push((format!("{}.{index}", node.path), mode));
    }
    Ok(Node::SwitchMode {
        mode: Some(mode),
        restart,
    })
}

/// 31BFEF8.
fn clear_all_buffs(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_alsoRemoveDurableBuff": "false",
    };
    node.require(wants)?;
    let kept = node.get(RETAINED).as_array().into_iter().flatten();
    let kept: Option<Vec<_>> = kept.map(|key| Some(key.as_str()?.to_owned())).collect();
    let kept = kept.filter(|kept| !kept.is_empty());
    let kept = kept.ok_or_else(|| node.reject(RETAINED, "require a list of keys"))?;
    Ok(Node::ClearAllBuffs(kept.into()))
}

/// 322E594: a hit of the operator on every enemy on the ground in the box around itself (322EE34). Not
/// listed is what only effects read, and what native reads only under a listed field.
fn aoe_damage(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_useAbilitySourceSide": "true",
        "_sourceType": "\"BUFF_SOURCE\"",
        "_targetType": "\"BUFF_OWNER\"",
        "_damageType": "\"MAGICAL\"",
        "_sourceApplyWay": "\"MELEE\"",
        "_targetOptions.targetSide": "\"ENEMY\"",
        "_targetOptions.targetMotion": "\"WALK_ONLY\"",
        "_targetOptions.targetCategory": "\"DEFAULT\"",
        "_targetOptions.enableAdvancedOptions": "true",
        "_targetOptions.ignoreTargetFree": "false",
        "_targetOptions.ignoreTargetSide": "false",
        "_targetOptions.excludeSomeAbnormalFlags": "false",
        "_targetOptions.containSomeAbnormalFlags": "false",
        "_targetOptions.excludedBuffKeys": "null",
        "_targetOptions.purposeMask": "\"NONE\"",
        "_targetOptions.professionMask": "\"NONE\"",
        "_targetOptions.checkUnitType": "false",
        "_excludeTarget": "false",
        "_useRadius": "false",
        "_useAbilitySelector": "false",
        "_buffs": "[]",
        "_attackType": "\"NORMAL\"",
        "_useDamageFromBB": "false",
        "_isNoSourceDamage": "false",
        "_checkTargetAlive": "false",
        "_modifierKey": "\"\"",
        "_maxTargetCountKey": "\"\"",
        "_filterType": "\"ALL\"",
    };
    node.require(wants)?;
    let range = node.key("_rangeId")?;
    let reach = tiles(t.ranges, range);
    let reach = reach.ok_or_else(|| node.reject("_rangeId", "require a range with grids"))?;
    let key = node.key("_damageScale")?;
    if node.board.get(key).is_none() {
        return Err(node.reject(&format!("blackboard[{key}]"), "require the scale"));
    }
    // One of its keys replaces the range (322ED98), whose name is not known.
    let mut entries = node.board.entries().iter();
    let text = entries.find(|(_, value)| matches!(value, BlackboardValue::String(_)));
    if let Some((key, _)) = text {
        return Err(node.reject(&format!("blackboard[{key}]"), "require only numbers"));
    }
    let selector = Selector {
        rules: Rules {
            blocked_first: false,
            side: TargetSide::Opposite,
            ground_only: true,
            first: None,
            order: Order::Oldest,
            limit: Limit::Most(128),
        },
        reach,
    };
    let content = Content {
        damage: DamageType::Arts,
        base: Base::Current,
        scale: node.entry(key, 0.)?,
        buffs: Arc::new([]),
    };
    Ok(Node::AoeDamage(Box::new((selector, content))))
}

/// 327A3D8, without what it reads only under a listed field.
fn knockback(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    t.forces()?;
    let wants = wants! {
        "_source": "\"SOURCE\"",
        "_target": "\"TARGET\"",
        "_useSourceDirection": "false",
    };
    node.require(wants)?;
    let force = force(node.board).map_err(|(field, rule)| node.reject(&field, rule))?;
    Ok(Node::Knockback(force))
}

/// 3260210. Without `_skipModifierEvent` the heal would have the events of any other.
fn heal(_: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_healTarget": "\"BUFF_OWNER\"",
        "_getMaxHpFromTarget": "false",
        "_ignoreHealFree": "false",
        "_skipModifierEvent": "true",
    };
    node.require(wants)?;
    let share = node.entry("hp_ratio", 0.)?;
    if share < Fp::from(0) {
        let rule = "require a nonnegative number";
        return Err(node.reject("blackboard[hp_ratio]", rule));
    }
    Ok(Node::HealViaMaxHpRatio(share))
}

/// TriggerAbility 3302554. A cast on a target (`_castDirectly` false) needs one that an ability may
/// refuse, but for an ActiveBuffAbility.
fn trigger_ability(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_ownerType": "\"BUFF_OWNER\"",
        "_targetType": "\"BUFF_OWNER\"",
        "_checkCanUseAblityFlag": "false",
        "_useFirstActiveAbility": "false",
        "_useCastResult": "false",
        "_triggerHostAbility": "false",
        "_notInterruptAbilityIfCasting": "false",
    };
    node.require(wants)?;
    let name = match node.board.get("ability_name") {
        Some(BlackboardValue::String(name)) => Some(&**name),
        _ => node.get("_abilityName").as_str(),
    };
    let mut abilities = t.own.abilities.iter();
    let named = abilities.find(|own| own.name.is_some() && own.name.as_deref() == name);
    let rule = "require the search name of one ability, which a node can cast";
    let named = named.ok_or_else(|| node.reject("_abilityName", rule))?;
    if !named.buffs {
        node.require(wants! { "_castDirectly": "true" })?;
    }
    Ok(Node::TriggerAbility {
        ability: named.ability,
        directly: node.flag("_castDirectly")?,
    })
}

/// 31D7F24.
fn interrupt_skill(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_switchOutFromSkillState": "false",
        "_interruptSkillSelf": "false",
        "_charFrom": "\"BUFF_OWNER\"",
        "_resetAbilityCooldown": "false",
        "_resetAbilityCooldownIgnoreAffecting": "false",
    };
    node.require(wants)?;
    t.own.stays(node, "$type")?;
    Ok(Node::InterruptCharacterSkill)
}

/// 32E3520 with CheckUnitCurrentMode 32F3D04.
fn if_else(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let wants = wants! {
        "_conditionNode.$type": "\"Torappu.Battle.Action.Nodes+CheckUnitCurrentMode, Assembly-CSharp\"",
        "_conditionNode._targetType": "\"BUFF_OWNER\"",
        "_conditionNode._loadCurModeBbKey": "\"\"",
    };
    node.require(wants)?;
    let index = "_conditionNode._checkCurModeIndex";
    let mode = node.get(index).as_u64();
    let mode = mode.ok_or_else(|| node.reject(index, "require the index of a mode"))?;
    let mut branch = |field| t.list(&node.at(&format!(".{field}"), node.get(field)));
    Ok(Node::IfMode {
        mode: mode as usize,
        then: branch(THEN)?,
        otherwise: branch(OTHERWISE)?,
    })
}

fn create_buff(t: &mut Templates<'_>, node: &Site<'_>) -> Result<Node> {
    let (receiver, comes) = match node.event {
        BuffEvent::TakeDamage => (Receiver::HitSource, Comes::Inert),
        _ => (Receiver::BuffOwner, Comes::Created),
    };
    let derived = node.flag("_isDerivedBuff")?;
    if derived {
        node.require(match receiver {
            Receiver::BuffOwner => wants! { "_finishDerivedBuffIfParentFinish": "true" },
            Receiver::HitSource => wants! { "_isDerivedBuff": "false" },
        })?;
    }
    let (buff, group) = new_buff(node, receiver)?;
    let field = "_buff.templateKey";
    let next = node.key(field)?;
    if node.names.contains(&next) {
        return Err(node.reject(field, "require a template that does not create itself"));
    }
    if t.get(next)?.is_none() {
        let field = format!("{field} {next}");
        return Err(node.reject(&field, "require a template of this name"));
    }
    let names = [node.names, &[next]].concat();
    let lists = t.read(&names, comes, node.board, node.fail)?;
    // It would join a group behind the buffs that its start brings (274D708, 274D7A4).
    if group.is_some() && lists.contains_key(&BuffEvent::Start) {
        let rule = "require true for a buff with a start";
        return Err(node.reject("_buff.disableOverride", rule));
    }
    // With a modifier it can bring others in its finish, before it leaves the group.
    if group.as_ref().is_some_and(|group| group.unique) && !buff.modifiers.is_empty() {
        let rule = "require DEFAULT for a buff with modifiers";
        return Err(node.reject("_buff.overrideType", rule));
    }
    let passive = Passive { buff, lists, group };
    Ok(if derived {
        Node::CreateDerivedBuff(passive)
    } else {
        Node::CreateBuff(receiver, passive)
    })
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
pub(super) struct Templates<'a> {
    file: PathBuf,
    /// The table with the forces of a push.
    constants: PathBuf,
    names: BTreeSet<String>,
    read: Option<BTreeMap<String, Value>>,
    /// The table of the ranges.
    ranges: &'a Value,
    /// Of the member that is being read.
    own: Own,
    /// The modes that the nodes of its [`Comes::Given`] switch to, each with its place.
    pub modes: Vec<(String, usize)>,
}

/// What the nodes of a buff on an operator can refer to.
#[derive(Default)]
struct Own {
    abilities: Vec<Castable>,
    /// Whether its skill enters SKILL, which only the end of its cast leaves in a run.
    enters_state: bool,
}

/// An ability that a node can cast.
struct Castable {
    /// Its search name, if it is the only one that has it.
    name: Option<String>,
    ability: AbilityId,
    /// Whether it is an ActiveBuffAbility, which asks for no target.
    buffs: bool,
}

impl Own {
    /// With this `skill`, and the abilities `cast` behind its `attacks`.
    fn new<'a>(
        prefabs: &PrefabData,
        skill: Option<&SkillConfig>,
        cast: impl Iterator<Item = &'a ActivePrefab>,
        attacks: usize,
    ) -> Self {
        let named = |(i, active): (usize, &ActivePrefab)| Castable {
            name: active.name.clone(),
            ability: AbilityId(attacks + i),
            buffs: matches!(active.cast, ActiveCast::Buffs(_)),
        };
        Self {
            abilities: cast.enumerate().map(named).collect(),
            enters_state: skill.is_some_and(|skill| match &skill.cast {
                SkillCast::Buff(cast) => cast.enters_state,
                SkillCast::Attack { prefab, .. } => {
                    let attack = prefabs.skill(prefab).and_then(SkillPrefab::attack);
                    attack.is_some_and(|attack| {
                        matches!(attack.start, Start::Cast { rules: Some(_), .. })
                    })
                }
            }),
        }
    }

    fn stays(&self, node: &Site<'_>, field: &str) -> Result<()> {
        let rule = "require a skill that does not enter SKILL";
        let stays = (!self.enters_state).then_some(());
        stays.ok_or_else(|| node.reject(field, rule))
    }
}

impl<'a> Templates<'a> {
    pub fn new(data: &GameData, prefabs: &PrefabData, squad: &[Member], ranges: &'a Value) -> Self {
        let names = squad.iter().flat_map(|m| prefabs.templates(&m.character));
        Self {
            file: data.root.join("battle/buff_template_data.json"),
            constants: data.root.join("excel/gamedata_const.json"),
            names: names
                .chain([EMPTY, SWITCH_MODE, PUSH])
                .map(Into::into)
                .collect(),
            read: None,
            ranges,
            own: Own::default(),
            modes: Vec::new(),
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
            let list = Site {
                names,
                event,
                comes,
                board,
                fail,
                path,
                value: nodes,
            };
            lists.insert(event, self.list(&list)?);
        }
        if template["onEventPriority"] != "DEFAULT" {
            let field = format!("{path}.onEventPriority");
            return Err(fail((field, "require DEFAULT")));
        }
        Ok(Arc::new(lists))
    }

    fn list(&mut self, list: &Site<'_>) -> Result<Vec<Node>> {
        let rule = "require a list of nodes";
        let nodes = list.value.as_array();
        let nodes = nodes.ok_or_else(|| (list.fail)((list.path.clone(), rule)))?;
        let node = |(i, value)| self.node(&list.at(&format!("[{i}]"), value));
        nodes.iter().enumerate().map(node).collect()
    }

    /// The node of a class that [`classes`] admits.
    fn node(&mut self, node: &Site<'_>) -> Result<Node> {
        let (event, comes) = (node.event, node.comes);
        let class = node.get("$type").as_str().and_then(|class| {
            let class = class.strip_prefix("Torappu.Battle.Action.Nodes+")?;
            class.strip_suffix(", Assembly-CSharp")
        });
        let reader = |comes| {
            let mut classes = classes(event, comes).into_iter();
            classes.find(|&(name, admitted, _)| admitted && Some(name) == class)
        };
        if let Some((.., read)) = reader(comes) {
            return read(self, node);
        }
        if comes == Comes::Foreign && class == Some(CREATE_BUFF) && reader(Comes::Own).is_some() {
            return Err(node.reject("$type", FOREIGN));
        }
        Err(node.reject("$type", admitted(event, comes)))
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
