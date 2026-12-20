mod admission;
pub(crate) mod level;
pub(crate) mod map;
pub(crate) mod prefab;
mod read;
pub(crate) mod route;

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
        }
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Syntax { source, .. } => Some(source.as_ref()),
            Self::Shape { .. } | Self::Unsupported { .. } => None,
        }
    }
}

struct Digest(std::cell::Cell<u64>);

impl Digest {
    fn new() -> Self {
        Self(std::cell::Cell::new(0xcbf29ce484222325))
    }

    fn feed(&self, bytes: &[u8]) {
        let mut state = self.0.get();
        for &byte in bytes {
            state = (state ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
        self.0.set(state);
    }
}
