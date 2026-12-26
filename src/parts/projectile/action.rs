//! ProjectileActionBehaviour (cs 795320): actions of the prefab for one event of the projectile.
use crate::engine::BattleController;
use crate::engine::action::ActionList;
use crate::engine::projectile::ProjectilePart;
use crate::entity::{Aim, PartRef, ProjectileEvent};

#[derive(Debug)]
pub(crate) struct Adds {
    pub event: ProjectileEvent,
    pub actions: ActionList,
    pub additive: bool,
    /// `_preprocessActionsForProjectile`.
    pub caches: bool,
    /// `_applyOnApplyAtkScaleToDamageNode`.
    pub again: bool,
}
impl Adds {
    /// _AssignActionsInternal 2EB3774.
    fn assign(&self, b: &mut BattleController, me: PartRef) {
        let id = me.projectile;
        b.register_actions(id, self.event, &self.actions, self.additive, self.caches);
    }
}
impl ProjectilePart for Adds {
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        self.assign(b, me);
    }
    fn register_extra(&self, b: &mut BattleController, me: PartRef) {
        if self.again {
            self.assign(b, me);
        }
    }
}
