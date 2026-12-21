mod admission;
pub(crate) mod level;
pub(crate) mod map;
pub(crate) mod prefab;
mod read;
pub(crate) mod squad;
pub use squad::{Input, Member, Operation, Run};
pub(crate) mod route;

pub use admission::ADMISSION_RULES;
pub use level::{GameData, Stage};
pub use prefab::{AssetKind, PrefabData};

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

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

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
            Self::Shape { .. } | Self::Unsupported { .. } | Self::Admission { .. } => None,
        }
    }
}
