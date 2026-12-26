//! Battle-owned ability components. Calls on BattleController dispatch to the most derived class.
mod cast;
mod class;
mod contacts;
mod hit;
mod host;
mod spell;
mod timing;
mod unit;

pub(crate) use class::{AbilityClass, BehaviourClass, BuffList};
pub(crate) use hit::{BasicAttack, HitList, HitState, merge_scale};
pub(crate) use host::{AttackHook, AttackHooks, Channel};
pub(crate) use timing::{Animated, Clock, EasyToStart, Face, ResetAt};
