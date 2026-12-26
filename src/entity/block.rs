use crate::engine::{InstanceId, PeriodicTicker};
use crate::stage::map::MotionMode;

/// Torappu.Battle.BlockManager with what its owner says of it.
#[derive(Clone)]
pub(crate) struct BlockManager {
    /// blockSideMask by the bits of [`super::BattleSide`]. Without one it blocks nobody.
    pub sides: u8,
    /// m_changableBlockMode of an operator. An enemy blocks as it moves.
    pub mode: MotionMode,
    /// `_ignoreBlockMode`: it blocks whoever goes in another mode too.
    pub any: bool,
    /// m_findBlockeeTicker, ready at first.
    pub search: PeriodicTicker,
    /// Whom it blocks, as they came.
    pub list: Vec<InstanceId>,
}

impl BlockManager {
    pub fn new(sides: u8, mode: MotionMode, any: bool) -> Self {
        Self {
            sides,
            mode,
            any,
            search: PeriodicTicker::new(3),
            list: Vec::new(),
        }
    }
}
