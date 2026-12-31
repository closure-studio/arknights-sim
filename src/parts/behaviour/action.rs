//! What runs at one event of the ability: actions on its owner, or projectiles to its targets.
use crate::engine::ability::BehaviourClass;
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{BattleController, ObjectPtr};
use crate::entity::{
    AbilityEvent, AbilityRef, Aim, FinishReason, MountKind, PartState, ProjectileData,
};
use crate::parts::ability::action::run_on_owner;
use std::sync::Arc;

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

/// CastFinishReasonActionBehaviour
#[derive(Debug)]
pub(crate) struct FinishActions {
    pub reason: FinishReason,
    pub matching: bool,
    pub actions: ActionList,
}
impl BehaviourClass for FinishActions {
    /// 31400D4: unlike ActionToOwner it leaves the target of the context alone.
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, _: usize, why: FinishReason) {
        if (why == self.reason) != self.matching {
            return;
        }
        let owner = b.ability(a).owner;
        b.within(
            |top| {
                top.source = Some(owner);
                top.ability = Some(a.clone());
            },
            |b| b.run_ability_actions(a, &self.actions),
        );
    }
}

/// SimpleProjectileEmitter
#[derive(Debug)]
pub(crate) struct Emitter {
    pub shot: Arc<ProjectileData>,
    pub mount: MountKind,
    pub event: AbilityEvent,
    /// `_includeDeadTargets`
    pub dead: bool,
    pub managed: bool,
    pub only_input: bool,
}
impl BehaviourClass for Emitter {
    /// 3152898
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if event != self.event {
            return;
        }
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return;
        };
        for target in b.ability(a).cast.targets.clone() {
            let input = b.ability(a).cast.input;
            let there = target.lock(b);
            if !there.is_some_and(|id| self.dead || b.alive(id))
                || self.only_input && input != Some(target)
            {
                continue;
            }
            // The unit itself, not one of its mount points.
            let shot = b.launch(Launch {
                data: &self.shot,
                from: Origin::Ability(a.clone()),
                start: b.aim_at(owner, self.mount),
                target: Aim::Unit(target),
            });
            if let Some(shot) = shot.filter(|_| self.managed && b.is_character(owner)) {
                let shot = ObjectPtr::new(b, shot);
                b.managed_shots(owner).push(shot);
            }
        }
    }
}
