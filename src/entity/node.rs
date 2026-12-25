use super::buff::{Buff, Group};
use crate::engine::action::ActionList;
use crate::engine::{Blackboard, BuffEvent};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A buff as whoever gives it has it.
#[derive(Clone, Debug)]
pub(crate) struct Passive {
    pub buff: Buff,
    /// What the board of each buff that it makes begins with.
    pub board: Arc<Blackboard>,
    /// `templateKey`, by which the run has its nodes. A buff of `add_buff` has none.
    pub template: Option<String>,
    /// `None` acts beside any other.
    pub group: Option<Group>,
}

/// `eventToActions` of a template: the nodes of each event in their order. All buffs of the template
/// share them.
pub(crate) type Lists = Arc<BTreeMap<BuffEvent, ActionList>>;
