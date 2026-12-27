//! Battle-owned ability components. Calls on BattleController dispatch to the most derived class.
mod cast;
mod class;
mod contacts;
mod host;
mod spell;
mod timing;
mod unit;

pub(crate) use crate::parts::ability::hit::HitState;
pub(crate) use class::{AbilityClass, BehaviourClass, BuffList};
pub(crate) use host::{AttackHook, AttackHooks, Channel};
pub(crate) use timing::{Animated, Clock, EasyToStart, Face, ResetAt, anim_slow_down};
