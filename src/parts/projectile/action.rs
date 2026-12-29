//! ProjectileActionBehaviour (cs 795320): actions of the prefab for one event of the projectile.
use crate::engine::BattleController;
use crate::engine::action::ActionList;
use crate::engine::projectile::ProjectilePart;
use crate::entity::{Aim, PartRef, ProjectileEvent, States};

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
        let list = if self.caches {
            // 29E65BC: the behaviour keeps its nodes through re-registration and pool reuse.
            if b.shot_part::<Option<ActionList>>(me).is_none() {
                let mut bound = self.actions.clone();
                for (i, node) in self.actions.nodes().enumerate() {
                    if let Some(hit) = node.bind_hit(b, &mut None) {
                        bound = bound.with(&self.actions.shared(i), hit);
                    }
                }
                *b.shot_part_mut(me) = Some(bound);
            }
            b.shot_part::<Option<ActionList>>(me).clone().unwrap()
        } else {
            self.actions.clone()
        };
        b.register_actions(me.projectile, self.event, &list, self.additive, self.caches);
    }
}
impl ProjectilePart for Adds {
    fn init_state(&self, own: &mut States) {
        if self.caches {
            own.add(None::<ActionList>);
        }
    }
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        self.assign(b, me);
    }
    fn register_extra(&self, b: &mut BattleController, me: PartRef) {
        if self.again {
            self.assign(b, me);
        }
    }
}
