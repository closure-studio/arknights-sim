//! What reads the classes that the data names. A part reads every raw field of its class, and
//! [`registry`] names it. Nothing here knows a stage, a squad or a prefab.

pub(crate) mod ability;
pub(crate) mod behaviour;
pub(crate) mod buff;
pub(crate) mod card;
pub(crate) mod checker;
pub(crate) mod checkpoint;
pub(crate) mod controller;
pub(crate) mod cursor;
pub(crate) mod effect;
pub(crate) mod enemy;
pub(crate) mod env;
pub(crate) mod global;
pub(crate) mod mode;
pub(crate) mod node;
pub(crate) mod projectile;
pub(crate) mod registry;
pub(crate) mod schedule;
pub(crate) mod skill;
pub(crate) mod talent;
pub(crate) mod target;
pub(crate) mod tile;
pub(crate) mod unit;

pub(crate) use node::query::COMPARE;
#[cfg(test)]
pub(crate) use registry::SKILL_NODE_NAMES;
pub(crate) use registry::{
    ABILITIES, BEHAVIOURS, CHECKERS, ENEMY_SKILL_BEHAVIOURS, ENEMY_SKILLS, HANDLERS, MODES,
    MOVE_CONTROLLERS, NODES, PLUGINS, PREPROCESSORS, PROJECTILE_PARTS, PROJECTILES, RANGES,
    SELECTORS, SKILL_BEHAVIOURS, SKILLS, STILL_ANIMATORS, SelectorSource, Still, TALENTS, TRIGGERS,
    VALIDATORS, find, sorts, tile_filters,
};
pub(crate) use registry::{is_range, is_selector};
