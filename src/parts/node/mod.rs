//! The nodes that a buff template lists for its events. Each reader makes one node of the raw fields and
//! of the board of the buff, and says where a run can execute it.

pub(super) mod a1;
pub(super) mod a2;
pub(super) mod a3;
pub(super) mod a5;
pub(super) mod ability_board;
pub(super) mod angel2;
pub(super) mod aoe_from_projectile;
pub(super) mod aphris;
pub(super) mod b1;
pub(super) mod b2;
pub(super) mod b3;
pub(super) mod b5;
pub(super) mod buff;
pub(super) mod calculation;
pub(super) mod card;
pub(super) mod card_buff;
pub(super) mod change;
pub(super) mod character_info;
pub(super) mod check_in_projectile_range;
pub(super) mod clemnt;
pub(super) mod condition;
pub(super) mod damage;
pub(super) mod deck;
pub(super) mod dream;
pub(super) mod durcar;
pub(super) mod effect;
pub(super) mod element;
pub(super) mod enemy;
pub(super) mod enemy_facing;
pub(super) mod envs;
#[cfg(test)]
pub(in crate::parts) mod event_tests;
pub(super) mod filter_tile_blackboard;
pub(super) mod finish;
#[cfg(test)]
mod fire_tests;
pub(crate) mod flow;
pub(super) mod give;
pub(super) mod grants;
pub(super) mod highest_blackboard_value;
pub(crate) mod hit;
pub(super) mod impact;
pub(super) mod kalts2;
pub(super) mod lease;
pub(crate) mod level;
pub(super) mod live;
pub(super) mod log;
pub(super) mod marbles;
pub(super) mod mcgraf;
pub(super) mod modifier;
pub(super) mod palsy;
pub(super) mod player;
pub(super) mod projectile;
pub(super) mod query;
pub(super) mod r3_w3;
pub(super) mod rebuild;
pub(super) mod reset_born_state;
pub(super) mod respawn;
pub(super) mod ristar;
pub(super) mod schedule;
pub(super) mod signals;
pub(super) mod skill;
pub(super) mod spatial;
pub(super) mod stands;
pub(super) mod steal;
pub(super) mod summon;
pub(super) mod svash2;
pub(super) mod thorn2;
pub(super) mod tile_lookup;
pub(super) mod tile_range;
pub(super) mod trace;
pub(super) mod unit;
pub(super) mod values;
#[cfg(test)]
mod w1_tests;
#[cfg(test)]
mod w2_r2;
#[cfg(test)]
mod w2_tests;
#[cfg(test)]
mod w3_tests;
pub(super) mod whitw2;

use super::registry::find;
use crate::engine::action::{ActionList, ActionNode, BoardRef};
use crate::engine::buff_event::Aims;
use crate::engine::context::ActionTargetType;
use crate::engine::{BattleController, Blackboard, BuffEvent, Forces};
use crate::entity::{BuffData, BuffTemplate, Element, ElementBreak, FLAGS, Flag, ProjectileData};
use crate::parts::buff::{BuffTable, EVENT_PRIORITY};
use crate::read::Rule::{self, Data};
use crate::read::{Faults, Field, Fields, Log, Object, Result, Topic, Unused, every};
use crate::stage::prefab::{Launcher, PrefabData};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What reads a node of one class. It has read every field of the node, or named it as unused, before
/// it returns: whoever calls it then reports the fields that are left.
pub(crate) type NodeReader = fn(&mut Object<'_>, &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>>;

/// Who gets a buff by a template, which every failure in it names.
#[derive(Clone, Copy)]
pub(crate) struct User<'a> {
    pub log: &'a Log,
    pub file: &'a Path,
    pub path: &'a str,
}

/// The buff whose template is read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Subject {
    /// Whether it is on the operator that is being read, whose abilities and place its nodes mean. One
    /// of an aura is on another operator, that of a hit on an enemy (322EDAC).
    pub own: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Preprocess {
    None,
    Shared,
    Carrier,
    Projectile,
    /// The own list of a projectile that does not preprocess it (322387C).
    Own,
    /// The SPELL_ON list of an ability that aims (3015A8C): it runs once for each target of the spell.
    Aimed,
}

impl Preprocess {
    /// A shared ProjectileActionBehaviour list is bound by Adds before registration.
    pub(crate) fn shared(enabled: bool) -> Self {
        if enabled { Self::Projectile } else { Self::Own }
    }
    /// Whether the launch supplies the direct nodes of the list with its attack.
    pub(crate) fn binds(self) -> bool {
        !matches!(self, Self::None | Self::Own)
    }
}

/// Where the nodes that are being read are, and what they can refer to.
pub(crate) struct Site<'a, 't> {
    event: BuffEvent,
    to: Subject,
    board: &'a Blackboard,
    user: User<'a>,
    /// Its template, behind those that create it, each with its buff.
    names: &'a [(&'a str, Subject)],
    /// RegisterActions 29E65BC and PreprocessActionsForProjectile 268BC30 visit only direct entries.
    preprocess: Preprocess,
    /// A target supplied by ForEachTargetInRange or the spell; its nested hits have no launch preprocessing.
    pub(super) per_target: bool,
    t: &'a mut Templates<'t>,
}

impl<'t> Site<'_, 't> {
    fn nested(&mut self, preprocess: bool) -> Site<'_, 't> {
        Site {
            preprocess: match self.preprocess {
                _ if preprocess => Preprocess::Shared,
                Preprocess::Own => Preprocess::Own,
                _ => Preprocess::None,
            },
            t: &mut *self.t,
            ..*self
        }
    }
    /// Whether `who` names the unit that is being read. The target of a component's own list is whomever its
    /// ability reaches (315CBF0).
    fn owns(&self, who: ActionTargetType) -> bool {
        let aimed = !self.names.is_empty() && self.event.row().aims == Aims::Owner;
        self.to.own
            && (who == ActionTargetType::BuffOwner || who == ActionTargetType::Target && aimed)
    }
}

/// A field, the only JSON that a run executes in it, and the rule.
type Want = (&'static str, &'static str, &'static str);
macro_rules! wants {
    ($($field:literal: $json:literal),+ $(,)?) => {
        &[$(($field, $json, concat!("require ", $json))),+]
    };
}
use wants;

/// Reads the fields of an object that a run executes with one value only, for want of what is in `topic`.
fn require(object: &mut Object<'_>, topic: Topic, wants: &[Want]) {
    for &(name, json, rule) in wants {
        if let Ok(field) = object.get(name) {
            let value = field.value.to_string();
            field.check(value == json, topic(rule));
        }
    }
}

const TARGETS: [(&str, ActionTargetType); 12] = [
    ("TARGET", ActionTargetType::Target),
    ("SOURCE", ActionTargetType::Source),
    ("BUFF_SOURCE", ActionTargetType::BuffSource),
    ("BUFF_OWNER", ActionTargetType::BuffOwner),
    ("MODIFIER_TARGET", ActionTargetType::ModifierTarget),
    ("MODIFIER_SOURCE", ActionTargetType::ModifierSource),
    ("MAIN_TARGET", ActionTargetType::MainTarget),
    ("MAINBUFF_SOURCE", ActionTargetType::MainBuffSource),
    ("PROJECTILE_SOURCE", ActionTargetType::ProjectileSource),
    (
        "PROJECTILE_TRACETARGET",
        ActionTargetType::ProjectileTraceTarget,
    ),
    ("ABILITY_OWNER", ActionTargetType::AbilityOwner),
    (
        "MODIFIER_ORIGINAL_SOURCE",
        ActionTargetType::ModifierOriginalSource,
    ),
];

/// Whom the field `name` means.
pub(super) fn target(node: &mut Object<'_>, name: &str) -> Result<ActionTargetType> {
    one_of(node, name, &TARGETS, Data("require an ActionTargetType"))
}

/// What `known` has for the member of an enum that the field `name` is, or the `rule` that it breaks.
fn one_of<T: Copy>(
    node: &mut Object<'_>,
    name: &str,
    known: &[(&str, T)],
    rule: Rule,
) -> Result<T> {
    let field = node.get(name)?;
    find(known, field.string()?).ok_or_else(|| field.reject(rule))
}

/// The `_abnormalFlag` of a node.
fn flag(node: &mut Object<'_>) -> Result<Flag> {
    let names = FLAGS.each_ref().map(|row| (row.name, row.flag));
    one_of(node, "_abnormalFlag", &names, Data("require a flag"))
}

/// The key of an entry, or none for an empty one.
fn optional_key(node: &mut Object<'_>, name: &str) -> Result<Option<String>> {
    let key = node.get(name)?.nullable_string()?;
    Ok(key.filter(|key| !key.is_empty()).map(str::to_owned))
}

/// These entries are sampled by the executing node, after any earlier writes.
const MODE: &str = "mode";
const ABILITY: &str = "ability_name";
const ELEMENT: &str = "element_type";

/// The entry of a board that has the key of the buffs that a node means.
const BUFF_KEY: &str = "buff_key";

/// The key of the buffs that a node means, which can be empty.
#[derive(Debug)]
struct BuffKey {
    own: Option<String>,
    /// Whether that of the board comes first.
    from_board: bool,
}

impl BuffKey {
    fn read(node: &mut Object<'_>, own: &str, from_board: &str) -> Result<Self> {
        let (own, from_board) = (optional_key(node, own), node.bool(from_board));
        Ok(Self {
            own: own?,
            from_board: from_board?,
        })
    }
    /// Blackboard.GetStringOrDefault 435292C.
    fn get(&self, battle: &BattleController, board: Option<&BoardRef>) -> Option<String> {
        let written = || battle.board(board).text(BUFF_KEY).map(str::to_owned);
        let written = self.from_board.then(written).flatten();
        written.or_else(|| self.own.clone())
    }
}

/// Projectile delays share randomTrivial with effects, including those read before the launcher.
#[derive(Clone, Default)]
pub(crate) struct DelayChecks {
    pub delayed: bool,
    pub unverified: Vec<(PathBuf, String)>,
}

impl DelayChecks {
    pub fn merge(&mut self, other: Self) {
        self.delayed |= other.delayed;
        self.unverified.extend(other.unverified);
    }
}

/// Makes nodes of the raw buff templates.
pub(crate) struct Templates<'a> {
    pub delays: DelayChecks,
    /// What reads each class of a node.
    nodes: &'a [(&'static str, NodeReader)],
    /// By name: every one that the squad needs.
    raw: &'a BTreeMap<String, Value>,
    /// The entries that a request can ask for.
    pub buffs: &'a BuffTable,
    /// What the break of each element brings.
    rows: &'a BTreeMap<Element, ElementBreak>,
    /// The table with the forces of a push.
    constants: PathBuf,
    prefabs: &'a PrefabData,
    /// The projectiles that are being read, each of which launches the next one.
    launching: Vec<(String, bool)>,
    /// Proof for the current squad member only, never for a grant to another unit.
    pub no_effect_pairs: bool,
    /// By key: every projectile that a node can launch.
    pub environments: std::collections::BTreeSet<String>,
    pub shots: BTreeMap<String, Arc<ProjectileData>>,
    /// Literal switch destinations only. A mutable board is read by the node at execution.
    pub modes: Vec<(String, usize)>,
    /// Per-unit requests, including those from its skills, talents and nested grants.
    pub animation: Option<crate::stage::prefab::AnimationPlan>,
    /// Requests for the token of the squad member that was read last, which is read next.
    pub token_changes: Vec<crate::entity::AnimationChange>,
    /// Whether the buff that is being read goes to the tokens of the member.
    on_token: bool,
    /// Character being assigned, including its dynamic abilities; not inherited by nested loads.
    pub instance_owner: Option<crate::stage::Member>,
    /// Non-card instances referenced by the abilities that were actually read.
    pub instances: Vec<(crate::stage::Member, PathBuf)>,
    /// By name: every one that was read. The fields alone decide its nodes, so whoever uses one shares
    /// them.
    pub read: BTreeMap<String, BuffTemplate>,
    /// BuffDB entries indexed by key at run time, for element breaks and board-selected grants.
    pub breaks: BTreeMap<String, Arc<BuffData>>,
}

impl<'a> Templates<'a> {
    pub fn new(
        nodes: &'a [(&'static str, NodeReader)],
        raw: &'a BTreeMap<String, Value>,
        (buffs, rows): (&'a BuffTable, &'a BTreeMap<Element, ElementBreak>),
        (data_root, prefabs): (&Path, &'a PrefabData),
    ) -> Self {
        Self {
            delays: DelayChecks::default(),
            nodes,
            raw,
            buffs,
            rows,
            constants: data_root.join("excel/gamedata_const.json"),
            prefabs,
            launching: Vec::new(),
            no_effect_pairs: false,
            environments: Default::default(),
            shots: BTreeMap::new(),
            modes: Vec::new(),
            animation: None,
            token_changes: Vec::new(),
            on_token: false,
            instance_owner: None,
            instances: Vec::new(),
            read: BTreeMap::new(),
            breaks: BTreeMap::new(),
        }
    }

    pub(crate) fn skipped_effect(&mut self, user: User<'_>, field: &str, key: &str) {
        let index = self.prefabs.unit_effects();
        if !key.is_empty() && !index.is_some_and(|i| i.visual_on_any_unit(key)) {
            self.delays
                .unverified
                .push((user.file.into(), format!("{}.{field} {key}", user.path)));
        }
    }

    pub(crate) fn buff_template<'b>(
        &mut self,
        data: &'b BuffData,
        user: User<'_>,
    ) -> Option<&'b str> {
        let name = data.template.as_deref()?;
        if let Some(key) = &data.override_effect {
            if !self
                .prefabs
                .unit_effects()
                .is_some_and(|index| index.knows(key))
            {
                self.skipped_effect(user, &format!("{}.overrideEffectKey", data.key), key);
            }
        } else if let Some(key) = self.raw.get(name).and_then(|v| v["effectKey"].as_str()) {
            self.skipped_effect(user, &format!("{name}.effectKey"), key);
        }
        Some(name)
    }

    pub(crate) fn ability_actions(
        &mut self,
        field: Field<'_>,
        board: &Blackboard,
        user: User<'_>,
    ) -> Result<ActionList> {
        self.component_actions(field, board, user, Preprocess::None)
    }

    pub(crate) fn component_actions(
        &mut self,
        field: Field<'_>,
        board: &Blackboard,
        user: User<'_>,
        preprocess: Preprocess,
    ) -> Result<ActionList> {
        let mut site = Site {
            event: BuffEvent::AbilitySpellOn,
            preprocess,
            per_target: preprocess == Preprocess::Aimed,
            to: Subject { own: true },
            board,
            user,
            names: &[],
            t: self,
        };
        // JsonSerializerInternalReader 93038FC/9303A98: references are local to one SerializedState.
        if field.value.as_array().is_some_and(|items| {
            items
                .iter()
                .any(|v| v.get("$id").is_some() || v.get("$ref").is_some())
        }) {
            let mut ids = BTreeMap::new();
            let mut actions = ActionList::default();
            for item in field.indexed()? {
                let mut object = item.object()?;
                if let Some(reference) = object.optional("$ref") {
                    // 9303BA8, 92EEE34: a reference stands alone and returns the very same node.
                    let target = ids
                        .get(reference.string()?)
                        .ok_or_else(|| reference.reject(Data("require a preceding action id")))?;
                    object.close();
                    actions = actions.joined(target);
                } else {
                    let id = object.optional("$id");
                    let action = ActionList::new(vec![read_node(object, &mut site)?]);
                    if let Some(id) = id {
                        let key = id.string()?;
                        id.require(
                            !key.is_empty() && ids.insert(key, action.clone()).is_none(),
                            Data("require a unique nonempty action id"),
                        )?;
                    }
                    actions = actions.joined(&action);
                }
            }
            return Ok(actions);
        }
        list(field, &mut site)
    }

    /// Reads the projectile `key` for a node with this `board`. One that launches itself is known by then.
    pub(crate) fn projectile(
        &mut self,
        key: &str,
        board: &Blackboard,
        user: User<'_>,
    ) -> Result<()> {
        self.read_shot(key, board, user, false)
    }

    fn read_shot(
        &mut self,
        key: &str,
        board: &Blackboard,
        user: User<'_>,
        owned: bool,
    ) -> Result<()> {
        if self.launching.iter().any(|(own, _)| own == key) {
            return Ok(());
        }
        self.launching
            .push((key.into(), owned && self.no_effect_pairs));
        let prefabs = self.prefabs;
        let read = Faults::read(|f| {
            let templates = Some(&mut *self);
            prefabs.projectile(
                f,
                key,
                Launcher {
                    board,
                    user,
                    templates,
                    within: None,
                },
            )
        });
        self.launching.pop();
        let read = read.map_err(|broken| user.log.broken(user.file, user.path, &broken))?;
        self.shots.insert(key.into(), read);
        Ok(())
    }

    // 327F30C/31C17D4 borrow the selector. TriggerAbility (33027EC) can instead cast by name.
    pub(crate) fn selector_only(&self, name: &str) -> bool {
        fn check(v: &Value, name: &str, found: &mut bool) -> bool {
            match v {
                Value::Object(o) => {
                    let borrow = matches!(
                        o.get("$type").and_then(Value::as_str).map(node_name),
                        Some("EmitProjectileUseAbilitySelector" | "CreateBuffUseAbilitySelector")
                    );
                    o.iter().all(|(k, value)| {
                        if borrow && k == "_abilityName" && value == name {
                            *found = true;
                            true
                        } else {
                            check(value, name, found)
                        }
                    })
                }
                Value::Array(items) => items.iter().all(|v| check(v, name, found)),
                _ => v != name,
            }
        }
        let mut found = false;
        self.raw.values().all(|v| check(v, name, &mut found)) && found
    }

    /// Whether a node that can cast an ability (TriggerAbility 33027EC and its kind) names this one.
    pub(crate) fn casts(&self, name: &str) -> bool {
        fn check(v: &Value, name: &str) -> bool {
            match v {
                Value::Object(o) => {
                    let class = o.get("$type").and_then(Value::as_str).map(node_name);
                    let caster = class.is_some_and(|c| c.contains("Trigger") || c.contains("Cast"));
                    o.values().any(|v| (caster && v == name) || check(v, name))
                }
                Value::Array(items) => items.iter().any(|v| check(v, name)),
                _ => false,
            }
        }
        self.raw.values().any(|v| check(v, name))
    }

    fn has(&self, name: &str) -> bool {
        self.raw.contains_key(name)
    }

    /// Reads the last of the templates `names` for its buff with this `board`: the nodes of its events,
    /// which their moments bring and not the order of their keys. Those before it in `names` create it.
    /// Each of its users can refuse it for a reason of its own.
    pub fn read(
        &mut self,
        names: &[(&str, Subject)],
        board: &Blackboard,
        user: User<'_>,
    ) -> Result<()> {
        let User { log, file, path } = user;
        let known: Vec<_> = names.iter().map(|&(name, _)| name).collect();
        let path = format!("{path} template {}", known.join(" creates "));
        let (name, to) = names[names.len() - 1];
        let Some(value) = self.raw.get(name) else {
            return Err(log.refuse(file, path, Data("require a template of this name")));
        };
        let mut template = Field {
            log,
            file,
            path,
            value,
        }
        .object()?;
        template.ignore(Unused::Battle, &["effectKey"]);
        // It is the name by which the table has it.
        template.ignore(Unused::Native, &["templateKey"]);
        let priority = template.number("onEventPriority", EVENT_PRIORITY);
        let events = template.get("eventToActions");
        template.close();
        let lists = every(events?.members()?.map(|(name, nodes)| {
            let rule = Data("require an event of a buff");
            let row = BuffEvent::named(name).ok_or_else(|| nodes.reject(rule))?;
            let event = row.event;
            let wired = row
                .missing
                .map_or(Ok(()), |owner| Err(nodes.unwired(name, owner)));
            let mut site = Site {
                event,
                to,
                board,
                user,
                names,
                preprocess: Preprocess::None,
                per_target: false,
                t: self,
            };
            let list = list(nodes, &mut site);
            wired.and(list).map(|list| (event, list))
        }));
        let read = BuffTemplate {
            lists: Arc::new(lists?.into_iter().collect()),
            priority: priority?,
        };
        self.read.entry(name.to_owned()).or_insert(read);
        Ok(())
    }

    pub(crate) fn pending(&self) -> Self {
        Self {
            delays: DelayChecks::default(),
            constants: self.constants.clone(),
            launching: self.launching.clone(),
            environments: Default::default(),
            shots: BTreeMap::new(),
            modes: Vec::new(),
            animation: None,
            token_changes: Vec::new(),
            on_token: false,
            instance_owner: None,
            instances: Vec::new(),
            read: BTreeMap::new(),
            breaks: self.breaks.clone(),
            ..*self
        }
    }

    /// Reads the buffs that the break of `element` brings, with their nodes, for a node of this `user` that hurts
    /// it. Without a row it breaks nothing (27C795C).
    pub(crate) fn read_break(&mut self, element: Element, user: User<'_>) -> Result<()> {
        let Some(row) = self.rows.get(&element) else {
            return Ok(());
        };
        if row.buffs.iter().all(|key| self.breaks.contains_key(key)) {
            return Ok(());
        }
        // A rejected mode may share this loader with a later one. Keep recursive references local
        // until both boards and all their derived templates have passed validation.
        let mut pending = self.pending();
        let to = Subject { own: false };
        let boards = [row.ally, row.other].map(ElementBreak::board);
        Log::load(|log| {
            let user = User { log, ..user };
            every(row.buffs.iter().map(|key| {
                if pending.breaks.contains_key(key) {
                    return Ok(());
                }
                let data = pending
                    .buffs
                    .entry(user, key, &Blackboard::default(), |_, _| ())?;
                pending.breaks.insert(key.clone(), Arc::clone(&data));
                let name = pending
                    .buff_template(&data, user)
                    .expect("one that is read has it");
                every(
                    boards
                        .iter()
                        .map(|given| pending.read(&[(name, to)], &data.join(given), user)),
                )?;
                Ok(())
            }))
        })
        .map_err(|e| user.log.report_all(e.failures().iter().cloned()))?;
        self.merge(pending);
        Ok(())
    }

    pub(crate) fn merge(&mut self, pending: Templates<'_>) {
        self.delays.merge(pending.delays);
        self.breaks.extend(pending.breaks);
        self.instances.extend(pending.instances);
        for (key, template) in pending.read {
            self.read.entry(key).or_insert(template);
        }
        self.shots.extend(pending.shots);
        self.modes.extend(pending.modes);
        self.token_changes.extend(pending.token_changes);
        self.environments.extend(pending.environments);
    }

    /// The forces of `kind` and the member with the index of the level 0 (2735E20, 2736124).
    pub(crate) fn forces(&self, log: &Log, kind: &str, zero: &str) -> Result<Forces> {
        forces(log, &self.constants, kind, zero)
    }
}

pub(crate) fn forces(log: &Log, constants: &Path, kind: &str, zero: &str) -> Result<Forces> {
    let table = log.json(constants)?;
    let mut table = Field::root(log, constants, &table).object()?;
    let (forces, zero) = (table.get(kind)?, table.get(zero)?);
    let levels: Vec<f32> = every(forces.items()?.map(|force| force.float()))?;
    forces.check(!levels.is_empty(), Data("require a force"));
    Ok(Forces {
        levels,
        zero: zero.int()?,
    })
}

/// None is the same as an empty one (33772D4).
pub(crate) fn list(nodes: Field<'_>, site: &mut Site<'_, '_>) -> Result<ActionList> {
    let mut found = Vec::new();
    if !nodes.value.is_null() {
        found = every(nodes.indexed()?.map(|field| node(field, site)))?;
    }
    Ok(ActionList::new(found))
}

pub(crate) fn node_name(name: &str) -> &str {
    let short = name
        .strip_prefix("Torappu.Battle.Action.Nodes+")
        .unwrap_or(name);
    short.strip_suffix(", Assembly-CSharp").unwrap_or(short)
}

/// The node of a class that the table of the classes has.
fn node(field: Field<'_>, site: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    // 3377498 checks for null before dispatching get_allowedSource.
    field.require(
        !field.value.is_null(),
        Data("null action has no allowed source"),
    )?;
    read_node(field.object()?, site)
}

fn read_node(mut node: Object<'_>, site: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    let class = node.get("$type")?;
    let short = node_name(class.string()?);
    let read = find(site.t.nodes, short).ok_or_else(|| class.unregistered(short))?;
    buff::check_key_write(&node, short)?;
    let read = read(&mut node, site)?;
    // A property without a setter: the class decides it, whatever the file says.
    if let Some(own) = node.optional("allowedSource") {
        own.require(
            own.string()? == "ALL" && read.allowed_source() == crate::engine::action::ALL,
            Data("require the allowed source of the class"),
        )?;
    }
    node.close();
    Ok(read)
}
