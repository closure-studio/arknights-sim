//! MultiEnterExitHandler: a unit may overlap several fixtures of the same range.
use crate::engine::{ObjectPtr, RangeRef};
use crate::entity::{AbilityRef, PartRef};

/// Whose colliders they are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Toucher {
    /// Those of a range of its ability, around its unit.
    Aura(AbilityRef, RangeRef),
    /// Those of a projectile, for the part that has them.
    Part(PartRef),
}

#[derive(Clone)]
pub(crate) struct Contacts {
    pub owner: Toucher,
    pub index: u32,
    /// Whether a projectile touches the frame around the map.
    pub border: bool,
    pub inside: Vec<(ObjectPtr, usize)>,
}

impl Contacts {
    pub fn new(owner: Toucher, index: u32) -> Self {
        Self {
            owner,
            index,
            border: false,
            inside: Vec::new(),
        }
    }
    /// Inference from TargetRef.refCnt: count collider pairs, notify only on zero crossings.
    pub fn update(&mut self, target: ObjectPtr, count: usize) -> Option<bool> {
        match self.inside.iter().position(|&(ptr, _)| ptr == target) {
            None if count == 0 => None,
            None => {
                self.inside.push((target, count));
                Some(true)
            }
            Some(i) if count == 0 => {
                self.inside.remove(i);
                Some(false)
            }
            Some(i) => {
                self.inside[i].1 = count;
                None
            }
        }
    }
    pub fn retain(&mut self, mut live: impl FnMut(ObjectPtr) -> bool) {
        self.inside.retain(|&(ptr, _)| live(ptr));
    }
}
