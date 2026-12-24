mod admission;
mod assembly;
mod blackboard;
mod grant;
pub(crate) mod level;
pub(crate) mod map;
mod parameters;
pub(crate) mod prefab;
mod read;
mod skill;
pub(crate) mod squad;
mod talent;
pub use squad::{Input, Member, Module, Operation, Run};
pub(crate) mod route;
pub(crate) use talent::{ActiveTalent, Among, Aura, Passive};

pub use admission::ADMISSION_RULES;
pub use assembly::{
    AssembledMode, AssembledTalent, Assembly, Parameter, Parameters, SlotParameters, UnitRef,
};
pub use blackboard::{Blackboard, BlackboardValue};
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
use crate::entity::{AbilityData, Attack};
use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// An ability that is no attack: it has none of the settings of one.
fn no_attack(attack: Attack, after: Arc<[Passive]>) -> AbilityData {
    AbilityData {
        attack,
        interrupt_on_detach: false,
        end_anim: false,
        escape: Fp::from(0),
        at_event: false,
        after,
    }
}

/// A PPtr field that does not lead to a component of its declared class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceError {
    pub file: PathBuf,
    pub path: String,
    pub file_id: i32,
    pub path_id: i64,
    pub problem: ReferenceProblem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferenceProblem {
    /// Local, but the record has no such object.
    Missing,
    /// Points into another serialized file.
    External,
    Class {
        expected: &'static str,
        actual: String,
    },
}

impl fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (file, path) = (self.file.display(), &self.path);
        let (file_id, path_id) = (self.file_id, self.path_id);
        write!(f, "{file}: {path}: reference [{file_id},{path_id}] ")?;
        match &self.problem {
            ReferenceProblem::Missing => write!(f, "names no object in this record"),
            ReferenceProblem::External => {
                write!(f, "is external; require a local object (file ID 0)")
            }
            ReferenceProblem::Class { expected, actual } => {
                write!(f, "names {actual}; require {expected}")
            }
        }
    }
}

#[derive(Debug)]
pub enum LoadError {
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    Syntax {
        path: PathBuf,
        source: Box<dyn Error + Send + Sync>,
    },
    Shape {
        file: PathBuf,
        path: String,
        expected: &'static str,
    },
    Unsupported {
        file: PathBuf,
        path: String,
        rule: &'static str,
    },
    Reference(ReferenceError),
    /// An enemy prefab fails `ADMISSION_RULES[rule - 1]`.
    Admission {
        file: PathBuf,
        path: String,
        rule: usize,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Syntax { path, source } => {
                write!(f, "invalid JSON in {}: {source}", path.display())
            }
            Self::Shape {
                file,
                path,
                expected,
            } => write!(f, "{}: {path}: expected {expected}", file.display()),
            Self::Unsupported { file, path, rule } => {
                write!(f, "{}: {path}: {rule}", file.display())
            }
            Self::Reference(e) => e.fmt(f),
            Self::Admission { file, path, rule } => {
                let text = ADMISSION_RULES[rule - 1];
                write!(f, "{}: {path}: rule {rule}: {text}", file.display())
            }
        }
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Syntax { source, .. } => Some(source.as_ref()),
            Self::Shape { .. }
            | Self::Unsupported { .. }
            | Self::Reference(_)
            | Self::Admission { .. } => None,
        }
    }
}
