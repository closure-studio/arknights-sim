//! Every enemy that a level can bring: what the tables say of it, and what its prefab does.
mod data;
mod entry;
mod spec;
pub(crate) use data::EnemyData;
#[cfg(test)]
pub(crate) use data::extra_ep;
pub use data::{EnemyParameters, EnemySkill};
pub(crate) use entry::{EnemyEntries, EnemyEntry};
