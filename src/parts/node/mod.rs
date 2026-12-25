//! The nodes that a buff template lists for its events. Each reader makes one node of the raw fields and
//! of the board of the buff, and says where a run can execute it.

pub(super) mod buff;
pub(super) mod flow;
pub(super) mod modifier;
pub(super) mod unit;

use super::registry::find;
use crate::engine::action::{ActionList, ActionNode};
use crate::engine::buff_event::Aims;
use crate::engine::context::ActionTargetType;
use crate::engine::{Blackboard, BuffEvent, PUSH_FORCES, PUSH_ZERO_INDEX};
use crate::entity::{AbilityBuff, Lists};
use crate::read::Rule::{self, Buffs, Data, Enemies, Targets};
use crate::read::{Field, Log, Object, Result, Topic, Unused, every};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What reads a node of one class. It has read every field of the node, or named it as unused, before
/// it returns: whoever calls it then reports the fields that are left.
pub(crate) type NodeReader = fn(&mut Object<'_>, &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>>;

/// How a unit gets a buff.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comes {
    /// With a talent or the trait of its operator. Native starts that of a talent only in its first
    /// update, as the unit is not initialized before (274D6F8, 27446E0; `gyuki_t_1` at #1531685 of
    /// 94-p56c battle 3), and that of a trait at once (`gyuki_e_muso` at #1531575). A run does neither.
    Own,
    /// From a talent of another operator.
    Foreign,
    /// From anything else that its operator does.
    Given,
}

/// Who gets a buff by a template, which every failure in it names.
#[derive(Clone, Copy)]
pub(crate) struct User<'a> {
    pub log: &'a Log,
    pub file: &'a Path,
    pub path: &'a str,
}

/// Who can hold a buff, seen from whoever gets the one that brings it about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whose {
    Same,
    Enemies,
    Anyone,
}

impl Whose {
    /// Of a buff for `owner` that a list for `event` of this one creates.
    fn of(self, owner: ActionTargetType, event: BuffEvent) -> Self {
        match owner {
            ActionTargetType::BuffOwner => self,
            ActionTargetType::Target if event.row().aims == Aims::Owner => self,
            // Only an enemy hits an operator.
            ActionTargetType::ModifierSource
                if self == Self::Same && event == BuffEvent::TakeDamage =>
            {
                Self::Enemies
            }
            _ => Self::Anyone,
        }
    }
}

/// The buff whose template is read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Subject {
    pub comes: Comes,
    pub whose: Whose,
    /// Whether it shares its key with others.
    pub grouped: bool,
}

/// A buff that a node can create, with the board that loading knows.
pub(crate) struct Created {
    pub whose: Whose,
    pub given: AbilityBuff,
}

/// Where the nodes that are being read are, and what they can refer to.
pub(crate) struct Site<'a, 't> {
    event: BuffEvent,
    to: Subject,
    board: &'a Blackboard,
    user: User<'a>,
    /// Its template, behind those that create it, each with its buff.
    names: &'a [(&'a str, Subject)],
    t: &'a mut Templates<'t>,
}

impl Site<'_, '_> {
    /// Whether the buff is on the operator that is being read, whose abilities and place its nodes mean.
    /// One of an aura is on another operator, that of a hit on an enemy (322EDAC).
    fn own(&self) -> bool {
        self.to.whose == Whose::Same && self.to.comes != Comes::Foreign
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

const TARGETS: [(&str, ActionTargetType); 11] = [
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
];

/// Whom the field `name` means.
fn target(node: &mut Object<'_>, name: &str) -> Result<ActionTargetType> {
    // A modifier knows only the source that it has now.
    let rule = Targets("require another than MODIFIER_ORIGINAL_SOURCE");
    one_of(node, name, &TARGETS, rule)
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

/// The key of an entry, or none for an empty one.
fn optional_key(node: &mut Object<'_>, name: &str) -> Result<Option<String>> {
    let key = node.get(name)?.nullable_string()?;
    Ok(key.filter(|key| !key.is_empty()).map(str::to_owned))
}

/// A string that is not empty.
fn key<'a>(object: &mut Object<'a>, name: &str) -> Result<&'a str> {
    let field = object.get(name)?;
    let key = field.string()?;
    field.require(!key.is_empty(), Data("require a key"))?;
    Ok(key)
}

/// An ability that a node can cast.
pub(crate) struct Castable {
    /// Its search name, if it is the only one that has it.
    pub name: Option<String>,
    /// Whether it is an ActiveBuffAbility, which asks for no target.
    pub buffs: bool,
}

/// What the nodes of a buff on an operator can refer to.
pub(crate) struct Own {
    pub abilities: Result<Vec<Castable>>,
    /// Whether its skill enters SKILL, which only the end of its cast leaves in a run.
    pub enters_state: bool,
}

/// Makes nodes of the raw buff templates.
pub(crate) struct Templates<'a> {
    /// What reads each class of a node.
    nodes: &'a [(&'static str, NodeReader)],
    /// By name: every one that the squad needs.
    raw: &'a BTreeMap<String, Value>,
    /// The table of the ranges.
    ranges: &'a Value,
    /// The table with the forces of a push.
    constants: PathBuf,
    /// Of the member that is being read.
    pub own: Own,
    /// The modes that the nodes of its [`Comes::Given`] switch to, each with its place.
    pub modes: Vec<(String, usize)>,
    /// What the nodes that were read can create.
    pub created: Vec<Created>,
    /// By name: the nodes of every template that was read. The fields alone decide them, so whoever uses
    /// one shares them.
    pub lists: BTreeMap<String, Lists>,
}

impl<'a> Templates<'a> {
    pub fn new(
        nodes: &'a [(&'static str, NodeReader)],
        raw: &'a BTreeMap<String, Value>,
        ranges: &'a Value,
        data_root: &Path,
    ) -> Self {
        Self {
            nodes,
            raw,
            ranges,
            constants: data_root.join("excel/gamedata_const.json"),
            own: Own {
                abilities: Ok(Vec::new()),
                enters_state: false,
            },
            modes: Vec::new(),
            created: Vec::new(),
            lists: BTreeMap::new(),
        }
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
        if let Ok(priority) = template.get("onEventPriority") {
            let default = priority.value == "DEFAULT";
            priority.check(default, Buffs("require DEFAULT"));
        }
        let events = template.get("eventToActions");
        template.close();
        let lists = every(events?.members()?.map(|(name, nodes)| {
            let rule = Data("require an event of a buff");
            let row = BuffEvent::named(name).ok_or_else(|| nodes.reject(rule))?;
            // The start of a buff that comes before its unit is born waits for the first update.
            let waits = to.comes == Comes::Own && row.event == BuffEvent::BuffStart;
            let missing = row.missing.or(waits.then_some("T4"));
            let wired = missing.map_or(Ok(()), |owner| Err(nodes.unwired(name, owner)));
            let event = row.event;
            let mut site = Site {
                event,
                to,
                board,
                user,
                names,
                t: self,
            };
            let list = list(nodes, &mut site);
            wired.and(list).map(|list| (event, list))
        }));
        let lists = lists?.into_iter().collect();
        self.lists
            .entry(name.to_owned())
            .or_insert_with(|| Arc::new(lists));
        Ok(())
    }

    /// Whether the forces of a push are those that it takes (2735E20).
    fn check_forces(&self, log: &Log) -> Result<()> {
        let table = log.json(&self.constants)?;
        let mut table = Field::root(log, &self.constants, &table).object()?;
        let (forces, zero) = (table.get("pushForces")?, table.get("pushForceZeroIndex")?);
        let found = every(forces.items()?.map(|force| force.float()))?;
        let rule = Enemies("require [0, 100, 200, 400, 450, 530, 580]");
        forces.check(found == PUSH_FORCES, rule);
        zero.check(zero.int()? == PUSH_ZERO_INDEX, Enemies("require 3"));
        Ok(())
    }
}

/// None is the same as an empty one (33772D4).
fn list(nodes: Field<'_>, site: &mut Site<'_, '_>) -> Result<ActionList> {
    let mut found = Vec::new();
    if !nodes.value.is_null() {
        found = every(nodes.indexed()?.map(|field| node(field, site)))?;
    }
    Ok(ActionList::new(found))
}

/// The node of a class that the table of the classes has.
fn node(field: Field<'_>, site: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    let mut node = field.object()?;
    let class = node.get("$type")?;
    let name = class.string()?;
    let short = name.strip_prefix("Torappu.Battle.Action.Nodes+");
    let short = short.and_then(|name| name.strip_suffix(", Assembly-CSharp"));
    let short = short.unwrap_or(name);
    let read = find(site.t.nodes, short).ok_or_else(|| class.unregistered(short))?;
    let read = read(&mut node, site);
    node.close();
    read
}
