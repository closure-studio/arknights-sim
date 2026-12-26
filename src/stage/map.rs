use super::GridPosition;
use crate::math::{Vec2, nds, round_int};
use std::sync::Arc;

pub(super) const FOUR: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

pub(crate) const EIGHT: [(i32, i32); 8] = [
    FOUR[0],
    (1, 1),
    FOUR[1],
    (-1, 1),
    FOUR[2],
    (-1, -1),
    FOUR[3],
    (1, -1),
];

/// Torappu.MotionMode (cs 686825).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MotionMode {
    #[default]
    Walk = 0,
    Fly = 1,
}

impl MotionMode {
    /// Its member of MotionMask.
    pub(crate) fn bit(self) -> u8 {
        1 << self as u8
    }
}

impl GridPosition {
    pub(crate) fn center(self) -> Vec2 {
        (self.col as f32, self.row as f32)
    }

    /// GridPosition.FromVectorPosition (RVA 0x4155E14).
    pub fn from_vector_position(x: f32, y: f32) -> Self {
        Self {
            row: round_int(y),
            col: round_int(x),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Tile {
    pub(crate) key: Arc<str>,
    pub(crate) passable: u8,
    pub(crate) highland: bool,
    /// buildableType.
    pub(crate) buildable: i32,
    /// advancedBuildableMask: every bit is a condition that the operator must meet.
    pub(crate) conditions: i32,
    /// TileTypesMask (2C07DB4).
    pub(crate) kinds: i32,
    /// moveCost and isObstacleLike of its class.
    pub(crate) cost: i32,
    pub(crate) obstacle: bool,
    /// Whether its pathCostCategory is Trench.
    pub(crate) trench: bool,
    /// Whether an enemy that waits only at its start waits here (2B7CB28).
    pub(crate) starts: bool,
    /// m_baseHeight with m_tokenOverlapHeight, and how far it has risen (dynamicPositionDelta). The prefab
    /// of an admitted one has neither.
    pub(crate) height: f32,
    pub(crate) rise: f32,
}

impl Tile {
    /// The kind of one that `tileTypeDict` does not name.
    pub(super) const DEFAULT: i32 = 1;

    /// GetMoveCost (297F7D8). One with IgnoreTrench walks through a trench as through any other tile.
    pub(crate) fn move_cost(&self, profile: u8) -> i32 {
        if profile & 1 != 0 && self.trench {
            1
        } else {
            self.cost
        }
    }

    /// IsObstacleLike (29839CC).
    pub(crate) fn obstacle_like(&self, profile: u8) -> bool {
        match profile {
            0 => self.obstacle,
            _ => self.move_cost(profile) >= TileMap::OBSTACLE,
        }
    }
}

#[derive(Clone)]
pub(crate) struct TileMap {
    pub(crate) width: usize,
    pub(crate) height: usize,
    tiles: Vec<Tile>,
}

impl TileMap {
    /// The least moveCost that an obstacle has.
    pub(crate) const OBSTACLE: i32 = 1000;

    pub(super) fn new(width: usize, height: usize, mut tiles: Vec<Tile>) -> Self {
        // JSON starts at the top; native grid row zero is at the bottom (0x44374E4).
        for row in 0..height / 2 {
            let (top, bottom) = tiles.split_at_mut((height - 1 - row) * width);
            top[row * width..(row + 1) * width].swap_with_slice(&mut bottom[..width]);
        }
        Self {
            width,
            height,
            tiles,
        }
    }

    pub(crate) fn anchor(&self) -> (f32, f32) {
        (
            -((self.width - 1) as f32) / 2.0,
            -((self.height - 1) as f32) / 2.0,
        )
    }

    // SB3: the native invalid-cell correction also normalizes diagonal returns (0x2971B04).
    pub(crate) fn go_back(&self, p: GridPosition) -> Vec2 {
        let axis = |i: i32, size: usize| {
            if i < 0 {
                1.0
            } else if i as usize >= size {
                -1.0
            } else {
                0.0
            }
        };
        nds((axis(p.col, self.width), axis(p.row, self.height)))
    }

    pub(crate) fn contains(&self, p: GridPosition) -> bool {
        (p.row as usize) < self.height && (p.col as usize) < self.width
    }

    pub(crate) fn tile(&self, p: GridPosition) -> &Tile {
        &self.tiles[self.index(p)]
    }

    /// What rewrites the options of a tile changes at once who can go there (299A21C).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "T11 try_update_options, which writes them")
    )]
    pub(crate) fn tile_mut(&mut self, p: GridPosition) -> &mut Tile {
        let index = self.index(p);
        &mut self.tiles[index]
    }

    pub(super) fn index(&self, p: GridPosition) -> usize {
        p.row as usize * self.width + p.col as usize
    }

    pub(crate) fn passable(&self, p: GridPosition, mode: MotionMode) -> bool {
        self.contains(p) && self.tiles[self.index(p)].passable & mode.bit() != 0
    }

    /// CheckObstacleLikeOrUnpassable (2969CD4).
    pub(crate) fn obstructs(&self, p: GridPosition, mode: MotionMode) -> bool {
        !self.passable(p, mode) || mode == MotionMode::Walk && self.tile(p).obstacle
    }

    /// Whether the tile asks an operator for nothing but bit 1, the only one that a loadable
    /// operator has (2BEF1B0-2BEF1D8).
    pub(crate) fn admits_operator(&self, p: GridPosition) -> bool {
        self.tiles[self.index(p)].conditions & !1 == 0
    }

    /// The tiles with a BoxCollider2D, of 1 by 1 around their centre (Tile._InitCollider 29993A4).
    pub(crate) fn highland(&self, p: GridPosition) -> bool {
        self.contains(p) && self.tiles[self.index(p)].highland
    }
}
