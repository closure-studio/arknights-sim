//! The classes of units. Each says what it replaces or adds in the steps of [`UnitClass`], and [`UNITS`] names
//! it: another one is an implementation here and a line there.
mod character;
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
    ("Torappu.Battle.Enemy", UnitKind::Enemy, |_| {
        Ok(Arc::new(EnemyClass))
    }),
    (
        "Torappu.Battle.PropLikeEnemy",
        UnitKind::Enemy,
        PropLikeEnemy::read,
    ),
];
