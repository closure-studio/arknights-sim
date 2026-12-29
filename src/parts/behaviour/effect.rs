//! What stands beside an ability only to show effects.
use crate::engine::BattleController;
use crate::engine::ability::BehaviourClass;
use crate::entity::AbilityRef;

#[derive(Debug)]
pub(crate) struct Shown {
    /// From how many groups of hit effects it draws one for each target.
    pub random: i32,
}
impl BehaviourClass for Shown {
    /// 312BCA4: DefaultGameMode.CheckRenderInvisible 2D92BC8 shows every target, so nothing saves the draw.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        _: &AbilityRef,
        _: usize,
        _: Option<crate::engine::InstanceId>,
    ) {
        if self.random > 0 {
            b.random_imp().range_int(0, self.random);
        }
    }
}
