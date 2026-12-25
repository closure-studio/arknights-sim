use crate::engine::BuffEvent;
use crate::engine::action::ActionList;
use std::collections::BTreeMap;
use std::sync::Arc;

/// `eventToActions` of a template: the nodes of each event in their order. All buffs of the template
/// share them.
pub(crate) type Lists = Arc<BTreeMap<BuffEvent, ActionList>>;
