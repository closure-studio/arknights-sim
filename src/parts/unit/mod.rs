//! The classes of units. Each says what it replaces or adds in the steps of [`UnitClass`], and [`UNITS`] names
//! it: another one is an implementation here and a line there.
mod character;
mod device;
pub(crate) mod enemy;
mod prop_like_enemy;
#[cfg(test)]
mod tests;

use crate::engine::UnitClass;
use crate::read::{Fields, Result};
use character::CharacterClass;
use enemy::EnemyClass;
use prop_like_enemy::PropLikeEnemy;
use std::sync::Arc;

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
    ("Torappu.Battle.Token", UnitKind::Character, device::token),
    ("Torappu.Battle.Trap", UnitKind::Character, device::trap),
    (
        "Torappu.Battle.MapDependentTrap",
        UnitKind::Character,
        device::map_trap,
    ),
    (
        "Torappu.Battle.BossHudTrap",
        UnitKind::Character,
        device::trap,
    ),
    (
        "Torappu.Battle.GiantTrap",
        UnitKind::Character,
        device::giant,
    ),
    (
        "Torappu.Battle.RallyPoint",
        UnitKind::Character,
        device::rally,
    ),
    (
        "Torappu.Battle.PropLikeTrap",
        UnitKind::Character,
        device::prop,
    ),
    (
        "Torappu.Battle.PropLikeStaticBlockToken",
        UnitKind::Character,
        device::cage,
    ),
    (
        "Torappu.Battle.SandboxResTrap",
        UnitKind::Character,
        device::sandbox,
    ),
    (
        "Torappu.Battle.SandboxV3ResTrap",
        UnitKind::Character,
        device::sandbox_v3,
    ),
    ("Torappu.Battle.Enemy", UnitKind::Enemy, |_| {
        Ok(Arc::new(EnemyClass))
    }),
    (
        "Torappu.Battle.PropLikeEnemy",
        UnitKind::Enemy,
        PropLikeEnemy::read,
    ),
];
