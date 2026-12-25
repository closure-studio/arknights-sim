use crate::engine::BuffEvent;
use crate::engine::action::ActionList;
use std::collections::BTreeMap;
use std::sync::Arc;

/// `eventToActions` of a template: the nodes of each event in their order. All buffs of the template
/// share them.
pub(crate) type Lists = Arc<BTreeMap<BuffEvent, ActionList>>;

/// BuffTemplate (cs 290111), which every buff that names it shares.
#[derive(Clone, Debug, Default)]
pub(crate) struct BuffTemplate {
    /// `onEventPriority`.
    pub priority: i32,
    pub lists: Lists,
}
