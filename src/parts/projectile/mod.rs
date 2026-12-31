//! The classes of projectiles and of their parts (chapter 27 of P5_BATTLE_FRAMEWORK.md). The registry has a
//! line for each.
#[cfg(test)]
mod a3_tests;
#[cfg(test)]
mod a5_tests;
pub(crate) mod action;
pub(crate) mod aura;
#[cfg(test)]
mod b4_tests;
#[cfg(test)]
mod b5_tests;
pub(crate) mod bounce;
pub(crate) mod cache_atk;
pub(crate) mod class;
mod condition;
pub(crate) mod extra;
pub(super) mod face_target;
pub(crate) mod funnel;
mod graphic_follow;
pub(crate) mod hit;
mod keyframes;
#[cfg(test)]
mod leizi2_tests;
pub(crate) mod movement;
#[cfg(test)]
mod oblvns_tests;
pub(super) mod phenxi;
pub(crate) mod polygon;
pub(crate) mod pull;
#[cfg(test)]
mod r3_w3;
pub(super) mod random_hit_effect_behaviour;
pub(crate) mod read;
pub(crate) mod selector;
pub(super) mod shooting_scale;
pub(super) mod time_scale;
#[cfg(test)]
mod w3_tests;

/// A part that only shows or sounds. It has its place and its UID among the others.
#[derive(Debug)]
pub(crate) struct Shown;
impl crate::engine::projectile::ProjectilePart for Shown {}
