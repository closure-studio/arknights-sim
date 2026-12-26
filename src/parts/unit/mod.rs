//! The classes of units. Each says what it replaces or adds in the steps of [`UnitClass`], and [`UNITS`] names
//! it: another one is an implementation here and a line there.
mod bounce;
mod character;
pub(crate) mod enemy;
pub(crate) mod followers;
mod football;
mod giant_boss;
mod move_back;
mod prop_like_enemy;
mod ristar;
#[cfg(test)]
mod tests;
mod trace_target;

use crate::engine::UnitClass;
use crate::read::{Fields, Result};
use bounce::Bounce;
use character::CharacterClass;
use enemy::EnemyClass;
use followers::{Follower, ObjectFollower};
use football::Football;
pub(crate) use football::bar;
use giant_boss::GiantBoss;
use move_back::MoveBack;
use prop_like_enemy::PropLikeEnemy;
use ristar::Ristar;
use std::sync::Arc;
use trace_target::TraceTarget;

/// Which fields a class has beside its own.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum UnitKind {
    Character,
    Enemy,
}

/// What reads the fields that only the class has.
type UnitReader = fn(&mut dyn Fields) -> Result<Arc<dyn UnitClass>>;

/// One line for each class. A unit of any other cannot be loaded.
pub(crate) const UNITS: &[(&str, UnitKind, UnitReader)] = &[
    (
        "Torappu.Battle.Character",
        UnitKind::Character,
        CharacterClass::read,
    ),
    ("Torappu.Battle.Enemy", UnitKind::Enemy, |_| {
        Ok(Arc::new(EnemyClass))
    }),
    (
        "Torappu.Battle.PropLikeEnemy",
        UnitKind::Enemy,
        PropLikeEnemy::read,
    ),
    (
        "Torappu.Battle.EnemyGiantBoss",
        UnitKind::Enemy,
        GiantBoss::read,
    ),
    (
        "Torappu.Battle.FootballEnemy",
        UnitKind::Enemy,
        Football::read,
    ),
    ("Torappu.Battle.EnemyRistar", UnitKind::Enemy, Ristar::read),
    ("Torappu.Battle.BounceEnemy", UnitKind::Enemy, |_| {
        Ok(Arc::new(Bounce))
    }),
    (
        "Torappu.Battle.TakeDamageMoveBackEnemy",
        UnitKind::Enemy,
        MoveBack::read,
    ),
    ("Torappu.Battle.FollowerEnemy", UnitKind::Enemy, |_| {
        Ok(Arc::new(Follower))
    }),
    (
        "Torappu.Battle.BObjectFollowerEnemy",
        UnitKind::Enemy,
        ObjectFollower::read,
    ),
    (
        "Torappu.Battle.TraceTargetEnemy",
        UnitKind::Enemy,
        TraceTarget::read,
    ),
    // Only the colour of its HP bar differs (isEnemyLikeNeutral 2BA41AC).
    ("Torappu.Battle.EnemyLikeNeutral", UnitKind::Enemy, |_| {
        Ok(Arc::new(EnemyClass))
    }),
];
