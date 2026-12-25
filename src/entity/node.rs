use super::buff::{Buff, Group};
use crate::engine::action::ActionList;
use crate::engine::{Blackboard, BuffEvent};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A buff with what its template does.
#[derive(Clone, Debug)]
pub(crate) struct Passive {
    pub buff: Buff,
    /// What the board of each buff that it makes begins with.
    pub board: Arc<Blackboard>,
    pub lists: Lists,
    /// `None` acts beside any other.
    pub group: Option<Group>,
}

/// `eventToActions` of a template: the nodes of each event in their order.
pub(crate) type Lists = Arc<BTreeMap<BuffEvent, ActionList>>;
