//! Every enemy that a level can bring: what the tables say of it, and what its prefab does.
mod data;
mod entry;
mod spec;
#[cfg(test)]
mod tests;
pub(crate) use data::EnemyData;
#[cfg(test)]
pub(crate) use data::extra_ep;
pub(in crate::stage) use data::is_empty;
pub use data::{EnemyParameters, EnemySkill};
pub(crate) use entry::{EnemyEntries, EnemyEntry};
