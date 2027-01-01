use crate::engine::{InstanceId, PeriodicTicker};
use crate::stage::map::MotionMode;

/// One entry of BlockedEnemyManager. The list has objects: an enemy can come back out of its pool as another one and
/// is the same one here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Blockee {
    pub enemy: InstanceId,
    /// [`super::Unit::object`].
    pub object: u32,
    /// blockVolume when it was read last.
    pub volume: i32,
}

/// Torappu.Battle.BlockManager with what its owner says of it.
#[derive(Clone)]
pub(crate) struct BlockManager {
    /// blockSideMask by the bits of [`super::BattleSide`]. Without one it blocks nobody.
    pub sides: u8,
    /// m_changableBlockMode of an operator. An enemy blocks as it moves.
    pub mode: MotionMode,
    /// The mode last checked by Character.OnTick, including the tile-derived getter.
    pub old_mode: MotionMode,
    /// `_ignoreBlockMode`: it blocks whoever goes in another mode too.
    pub any: bool,
    /// m_findBlockeeTicker, ready at first.
    pub search: PeriodicTicker,
    /// m_blockedEnemies, as they came. `BattleController::blockees` says who they are.
    pub list: Vec<Blockee>,
    /// m_totalVolume, which is kept beside the list.
    pub total: i32,
}

impl BlockManager {
    pub fn new(sides: u8, mode: MotionMode, any: bool) -> Self {
        Self {
            sides,
            mode,
            old_mode: mode,
            any,
            search: PeriodicTicker::new(3),
            list: Vec::new(),
            total: 0,
        }
    }
}
