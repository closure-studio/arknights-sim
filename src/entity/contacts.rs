//! MultiEnterExitHandler: a unit may overlap several fixtures of the same range.
use crate::engine::RangeRef;
use crate::entity::{AbilityRef, PartRef};
use std::collections::BTreeMap;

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
    /// Indices of the owner's overlapping shapes, by target UID.
    pub pairs: BTreeMap<u32, Vec<usize>>,
    /// m_targetMap: TargetRef.refCnt by the UID of the key. Nobody exits once dead, so those stay until the clear.
    pub inside: BTreeMap<u32, u32>,
}

impl Contacts {
    pub fn new(owner: Toucher, index: u32) -> Self {
        Self {
            owner,
            index,
            border: false,
            pairs: BTreeMap::new(),
            inside: BTreeMap::new(),
        }
    }
    /// DoMultiEnter 7DB5018 and DoMultiExit 7DB51BC: whether it is the first pair with this target, or was the last.
    pub fn count(&mut self, target: u32, entered: bool) -> bool {
        let pairs = self.inside.entry(target).or_default();
        if entered {
            *pairs += 1;
            return *pairs == 1;
        }
        *pairs -= 1;
        *pairs == 0 && self.inside.remove(&target).is_some()
    }
}
