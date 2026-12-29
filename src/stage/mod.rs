mod assembly;
#[cfg(test)]
mod assembly_tests;
mod collect;
pub(crate) mod effects;
pub(crate) mod rune;
pub(crate) mod script;
pub(crate) mod story;
pub(crate) use story::{BattleInput, StoryState};
pub(crate) mod enemy;
pub(crate) mod level;
pub(crate) mod map;
mod parameters;
pub(crate) mod prefab;
mod preset;
pub(crate) mod schedule;
mod skill;
pub(crate) mod squad;
mod talent;
pub use squad::{Input, Member, Module, Operation, Run};
pub(crate) mod route;
pub(crate) use map::Tile;

pub use crate::engine::blackboard::{Blackboard, BlackboardValue};
pub use crate::read::{Failure, Kind, LoadError, ReferenceError, ReferenceProblem, Rule};
pub use assembly::{
    AssembledMode, AssembledTalent, Assembly, Parameter, Parameters, SlotParameters, UnitRef,
};
pub use enemy::{EnemyParameters, EnemySkill};
pub use level::{GameData, Stage};
pub use parameters::{
    Board, CandidateParameters, EnemyLayer, MemberParameters, SkillParameters, SkillType, Source,
    SpData,
};
pub use prefab::{
    Ability, AssetKind, LegacyClip, PrefabData, Selector, Talent, Trigger, UnitAbility, UnitMode,
};

pub use skill::{BuffCast, SkillCast, SkillConfig, SpConfig, SpSource};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GridPosition {
    pub row: i32,
    pub col: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteMap {
    Target,
    Checkpoint(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteNode {
    pub next: Option<GridPosition>,
    pub distance: i32,
}
