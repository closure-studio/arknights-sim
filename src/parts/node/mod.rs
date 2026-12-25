//! The nodes that a buff template lists for its events. Each reader makes one node of the raw fields and
//! of the board of the buff, and says where a run can execute it.

pub(super) mod buff;
pub(super) mod flow;
pub(super) mod modifier;
pub(super) mod unit;

pub(crate) use buff::RETAINED;
pub(crate) use flow::{OTHERWISE, THEN};
pub(crate) use unit::MODE;

use super::buff::number;
use super::registry::{NODES, find};
use crate::engine::{Blackboard, Fp, PUSH_FORCES, PUSH_ZERO_INDEX};
use crate::entity::{AbilityId, BuffEvent, Lists, Node};
use crate::read::Rule::{Buffs, Data, Nodes};
use crate::read::{Field, Log, Object, Result, Unused, every};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What reads a node of one class. It has read every field of the node, or named it as unused, before
/// it returns: whoever calls it then reports the fields that are left.
pub(super) type NodeReader = fn(&mut Object<'_>, &mut Site<'_, '_>) -> Result<Node>;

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

/// How a unit gets a buff. With the event it says which nodes the template of the buff can have.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comes {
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

/// Who gets a buff by a template, which every failure in it names.
#[derive(Clone, Copy)]
pub(crate) struct User<'a> {
    pub log: &'a Log,
    pub file: &'a Path,
    pub path: &'a str,
}

/// The buff whose nodes are being read, and what they can refer to.
pub(super) struct Site<'a, 't> {
    event: BuffEvent,
    comes: Comes,
    board: &'a Blackboard,
    user: User<'a>,
    /// Its template, behind those that create it.
    names: &'a [&'a str],
    t: &'a mut Templates<'t>,
}

impl Site<'_, '_> {
    /// Whether the buff is on the operator that is being read, whose abilities and place its nodes mean.
    /// One of an aura is on another operator, a push on an enemy (322EDAC).
    fn own(&self) -> bool {
        !matches!(self.comes, Comes::Foreign | Comes::Push)
    }

    /// Whether it starts or ends.
    fn edge(&self) -> bool {
        matches!(self.event, BuffEvent::Start | BuffEvent::Finish)
    }

    /// Whether an ability gives it and it starts.
    fn given(&self) -> bool {
        (self.event, self.comes) == (BuffEvent::Start, Comes::Given)
    }

    /// Whether an ability or a node gives it and it starts.
    fn brought(&self) -> bool {
        self.event == BuffEvent::Start && matches!(self.comes, Comes::Created | Comes::Given)
    }

    /// This entry of the board, which `node` reads.
    fn entry(&self, node: &Object<'_>, key: &str, absent: f32) -> Result<Fp> {
        node.judge(|f| number(f, self.board, key, absent))
    }
}

/// Refuses `node` where a run does not execute one of its class.
fn admit(node: &Object<'_>, admitted: bool, rule: &'static str) {
    if !admitted {
        node.reject("$type", Nodes(rule));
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

/// Reads the fields of an object that a run executes with one value only.
fn require(object: &mut Object<'_>, wants: &[Want]) {
    for &(name, json, rule) in wants {
        if let Ok(field) = object.get(name) {
            let value = field.value.to_string();
            field.check(value == json, Nodes(rule));
        }
    }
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
    pub ability: AbilityId,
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
}

impl<'a> Templates<'a> {
    pub fn new(raw: &'a BTreeMap<String, Value>, ranges: &'a Value, data_root: &Path) -> Self {
        Self {
            raw,
            ranges,
            constants: data_root.join("excel/gamedata_const.json"),
            own: Own {
                abilities: Ok(Vec::new()),
                enters_state: false,
            },
            modes: Vec::new(),
        }
    }

    fn has(&self, name: &str) -> bool {
        self.raw.contains_key(name)
    }

    /// What the last of the templates `names` does for a buff that `comes` so with this `board`: the
    /// nodes of its events, which their moments bring and not the order of their keys. Those before it
    /// in `names` create it.
    pub fn read(
        &mut self,
        names: &[&str],
        comes: Comes,
        board: &Blackboard,
        user: User<'_>,
    ) -> Result<Lists> {
        let User { log, file, path } = user;
        let path = format!("{path} template {}", names.join(" creates "));
        let Some(value) = self.raw.get(names[names.len() - 1]) else {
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
            let mut known = EVENTS.iter().filter(|(_, event)| comes.hears(*event));
            let known = known.find(|(known, _)| *known == name);
            let &(_, event) = known.ok_or_else(|| nodes.unwired(name))?;
            let mut site = Site {
                event,
                comes,
                board,
                user,
                names,
                t: self,
            };
            Ok((event, list(nodes, &mut site)?))
        }));
        Ok(Arc::new(lists?.into_iter().collect()))
    }

    /// Whether the forces of a push are those that it takes (2735E20).
    fn check_forces(&self, log: &Log) -> Result<()> {
        let table = log.json(&self.constants)?;
        let mut table = Field::root(log, &self.constants, &table).object()?;
        let (forces, zero) = (table.get("pushForces")?, table.get("pushForceZeroIndex")?);
        let found = every(forces.items()?.map(|force| force.float()))?;
        let rule = Nodes("require [0, 100, 200, 400, 450, 530, 580]");
        forces.check(found == PUSH_FORCES, rule);
        zero.check(zero.int()? == PUSH_ZERO_INDEX, Nodes("require 3"));
        Ok(())
    }
}

fn list(nodes: Field<'_>, site: &mut Site<'_, '_>) -> Result<Vec<Node>> {
    nodes.require(nodes.value.is_array(), Nodes("require a list of nodes"))?;
    every(nodes.indexed()?.map(|field| node(field, site)))
}

/// The node of a class that the table of [`NODES`] has.
fn node(field: Field<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let mut node = field.object()?;
    let class = node.get("$type")?;
    let name = class.string()?;
    let short = name.strip_prefix("Torappu.Battle.Action.Nodes+");
    let short = short.and_then(|name| name.strip_suffix(", Assembly-CSharp"));
    let short = short.unwrap_or(name);
    let read = find(NODES, short).ok_or_else(|| class.unregistered(short))?;
    let read = read(&mut node, site);
    node.close();
    read
}
