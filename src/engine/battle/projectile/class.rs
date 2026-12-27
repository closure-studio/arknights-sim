//! The two interfaces of a projectile (chapter 27 of P5_BATTLE_FRAMEWORK.md). Only what a shipped class replaces is a
//! step. A base call starts one layer lower.
use crate::engine::{BattleController, Fp, InstanceId, Shape};
use crate::entity::{Aim, PartRef, States};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};

macro_rules! layered {
    ($(#[$doc:meta])* $name:ident ($own:ty) {
        $($(#[$step_doc:meta])* fn $step:ident($($arg:ident: $ty:ty),*) $(-> $out:ty)? = |$b:ident, $me:ident| $common:expr;)+
        extra { $($extra:tt)* }
    }) => {
        $(#[$doc])*
        pub(crate) trait $name: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
            fn base(&self) -> Option<&dyn $name> { None }
            fn init_state(&self, own: &mut States) {
                if let Some(base) = self.base() { base.init_state(own); }
            }
            $($(#[$step_doc])* fn $step(&self, $b: &mut BattleController, $me: $own, $($arg: $ty),*) $(-> $out)? {
                match self.base() {
                    Some(base) => base.$step($b, $me, $($arg),*),
                    None => $common,
                }
            })+
            $($extra)*
        }
    };
}

layered! {
    /// Projectile (cs 794758), by the slots that mx-Projectile lists.
    ProjectileClass (InstanceId) {
        /// v41 to v46.
        fn stops_at_max() -> bool = |b, me| false;
        fn stops_at_first() -> bool = |b, me| false;
        fn needs_source() -> bool = |b, me| false;
        fn forces_at_end() -> bool = |b, me| false;
        fn forces_on_reach() -> bool = |b, me| false;
        fn reaches_at_end() -> bool = |b, me| false;
        /// v50, v51, v52.
        fn life() -> Fp = |b, me| Fp::from(0);
        fn limit() -> i32 = |b, me| 0;
        fn keep() -> Fp = |b, me| Fp::from_float(b.shot(me).data.base.keep);
        /// v30, before anything of this flight is set.
        fn init() = |b, me| ();
        fn born() = |b, me| b.common_shot_born(me);
        fn tick(dt: Fp) = |b, me| b.common_tick_shot(me, dt);
        /// v47: whether it ends when its time is over.
        fn may_finish() -> bool = |b, me| true;
        fn stopped() = |b, me| b.common_shot_stopped(me);
        /// v55, once nothing refuses the hit.
        fn hit(target: InstanceId) = |b, me| b.common_shot_hit(me, target);
        /// v56: whether it has hit the target already. One that it has not is one from now on.
        fn has_hit(target: InstanceId) -> bool = |b, me| b.common_has_hit(me, target);
        extra {}
    }
}

/// What a collider meets: the frame around the map, or a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    Border,
    Enter(InstanceId),
    Exit(InstanceId),
    Stay(InstanceId),
}

layered! {
    /// Projectile.Behaviour (cs 795000).
    ProjectilePart (PartRef) {
        fn init(start: &Aim, target: &Aim) = |b, me| ();
        fn tick(dt: Fp) = |b, me| ();
        fn born() = |b, me| ();
        fn stopped() = |b, me| ();
        fn triggered() = |b, me| ();
        fn reached() = |b, me| ();
        fn hit(target: InstanceId) = |b, me| ();
        fn attack_time_changed(value: Fp) = |b, me| ();
        /// TryRegisterExtraActionNode, after every change of the scale of a hit (29EAB78).
        fn logic_attached(logic:InstanceId) = |b,me| ();
        fn register_extra() = |b, me| ();
        /// OnTriggerEnter2D and its like, within the physics step.
        fn touch(what: Touch) = |b, me| ();
        /// The same once the queue has brought it, also after the projectile has stopped in that step.
        fn touched(what: Touch) = |b, me| ();
        extra {
            /// Whether it is a movement, and then whether others can change its speed (v15).
            fn adjustable(&self) -> Option<bool> {
                self.base().and_then(|base| base.adjustable())
            }
            /// followsLogicProjectile (v17): its end is that of another one.
            fn follows_logic(&self) -> bool {
                self.base().is_some_and(|base| base.follows_logic())
            }
            fn bounces(&self)->bool{self.base().is_some_and(|base|base.bounces())}
            /// ChangeTraceTarget of a movement that bounces, or its end.
            fn retarget(&self, _: &mut BattleController, _: PartRef, _: Option<InstanceId>) {}
            /// The colliders that meet others, in the coordinates of the body.
            fn colliders(&self, b: &BattleController, me: PartRef) -> Vec<Shape> {
                self.base().map_or_else(Vec::new, |base| base.colliders(b, me))
            }
        }
    }
}
