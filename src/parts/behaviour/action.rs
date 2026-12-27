//! ActionToOwner runs its actions at one event of the ability.
use crate::engine::BattleController;
use crate::engine::ability::BehaviourClass;
use crate::engine::action::ActionList;
use crate::entity::{AbilityEvent, AbilityRef, PartState};
use crate::parts::ability::action::run_on_owner;

#[derive(Debug)]
pub(crate) struct ActionToOwner {
    pub event: AbilityEvent,
    pub actions: ActionList,
    pub once: bool,
}
/// Whether they have run in this cast.
#[derive(Clone, Default)]
struct Ran(bool);
impl BehaviourClass for ActionToOwner {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Ran::default())
    }
    /// 3110154.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Ran>(a, i).0 = false;
    }
    /// 31101BC, 3110260: without an owner nothing runs, but it still counts.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event != self.event || self.once && b.behaviour::<Ran>(a, i).0 {
            return;
        }
        if b.ability(a).owner.lock(b).is_some() {
            run_on_owner(b, a, &self.actions);
        }
        b.behaviour_mut::<Ran>(a, i).0 = true;
    }
}
