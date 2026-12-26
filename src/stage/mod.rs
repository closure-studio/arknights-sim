mod admission;
mod assembly;
mod collect;
pub(crate) mod level;
pub(crate) mod map;
mod parameters;
pub(crate) mod prefab;
mod skill;
pub(crate) mod squad;
mod talent;
pub use squad::{Input, Member, Module, Operation, Run};
pub(crate) mod route;
pub(crate) use map::Tile;
#[cfg(test)]
pub(crate) use talent::ActiveTalent;
pub(crate) use talent::{Among, Aura};

pub use crate::engine::blackboard::{Blackboard, BlackboardValue};
pub use crate::read::{Failure, Kind, LoadError, ReferenceError, ReferenceProblem, Rule};
pub use admission::ADMISSION_RULES;
pub use assembly::{
    AssembledMode, AssembledTalent, Assembly, Parameter, Parameters, SlotParameters, UnitRef,
};
pub use level::{GameData, Stage};
pub use parameters::{
    Board, CandidateParameters, EnemyLayer, EnemyParameters, EnemySkill, MemberParameters,
    SkillParameters, SkillType, Source, SpData,
};
pub use prefab::{
    Ability, AssetKind, PrefabData, Selector, Talent, Trigger, UnitAbility, UnitMode,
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

use crate::engine::Fp;
use crate::entity::{AbilityBuff, AbilityData, Attack};
use std::sync::Arc;

/// An ability that is no attack: it has none of the settings of one.
fn no_attack(attack: Attack, after: Arc<[AbilityBuff]>) -> AbilityData {
    AbilityData {
        name: None,
        attack,
        interrupt_on_detach: false,
        end_anim: false,
        escape: Fp::from(0),
        selects: None,
        at_event: false,
        after,
    }
}
