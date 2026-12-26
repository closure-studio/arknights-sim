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
}

impl Tile {
    /// The kind of one that `tileTypeDict` does not name.
    pub(super) const DEFAULT: i32 = 1;
}

#[derive(Clone)]
pub(crate) struct TileMap {
    pub(crate) width: usize,
    pub(crate) height: usize,
    tiles: Vec<Tile>,
}

impl TileMap {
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

    pub(super) fn index(&self, p: GridPosition) -> usize {
        p.row as usize * self.width + p.col as usize
    }

    pub(crate) fn passable(&self, p: GridPosition, mode: i32) -> bool {
        self.contains(p) && self.tiles[self.index(p)].passable & (1 << mode) != 0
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
