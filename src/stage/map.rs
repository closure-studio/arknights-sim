use super::GridPosition;
use crate::engine::PlayerSide;
use crate::math::{Vec2, nds, round_int};
use crate::parts::tile::TileClass;
use std::sync::Arc;

pub(crate) const FOUR: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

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
    pub(crate) board: super::Blackboard,
    pub(crate) terrain: Option<Arc<super::effects::Terrain>>,
    pub(crate) key: Arc<str>,
    pub(crate) class: Arc<dyn TileClass>,
    pub(crate) behaviours: Arc<[Arc<dyn TileClass>]>,
    pub(crate) passable: u8,
    /// m_gotoDirectionalPassableMask by [`MotionMode`]: a bit for each of [`FOUR`] in which one can go on.
    pub(crate) goes: [u8; 2],
    /// mapLayer. MapLayer has the numbers of PlayerSide, as which GetPlayerSideOnMap 2D93818 reads it.
    pub(crate) layer: PlayerSide,
    /// m_tokenOverlapHeight.
    pub(crate) overlap_height: Option<f32>,
    pub(crate) highland: bool,
    /// `tile_blockable` of its board.
    pub(crate) blockable: Option<bool>,
    /// Whether it has a BoxCollider2D, of 1 by 1 around its centre. What rewrites `highland` leaves that alone, as
    /// only the loading makes it (_InitCollider 29993A4).
    pub(crate) wall: bool,
    /// buildableType.
    pub(crate) buildable: i32,
    /// advancedBuildableMask: every bit is a condition that the operator must meet.
    pub(crate) conditions: i32,
    pub(crate) players: i32,
    pub(crate) overlap: bool,
    pub(crate) manual_overlap: bool,
    /// TileTypesMask (2C07DB4).
    pub(crate) kinds: i32,
    /// moveCost, which [`TileClass::move_cost`] gives.
    pub(crate) cost: i32,
    /// Whether its pathCostCategory is Trench.
    pub(crate) trench: bool,
    /// Whether an enemy that waits only at its start waits here (2B7CB28).
    pub(crate) starts: bool,
    /// m_baseHeight and dynamicPositionDelta.
    pub(crate) height: f32,
    pub(crate) rise: f32,
}

impl Tile {
    /// 2993734 / 2993A74: the prefab reader requires _locateHeightOffset to be zero.
    pub(crate) fn locate_height(&self) -> f32 {
        self.rise + self.height + self.overlap_height.unwrap_or(0.)
    }

    /// isMeleeBlockable 2994AA8.
    pub(crate) fn melee_blockable(&self) -> bool {
        self.blockable.unwrap_or(!self.highland)
    }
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
        self.move_cost(profile) >= TileMap::OBSTACLE
    }
}

#[derive(Clone)]
pub(crate) struct TileMap {
    pub(crate) width: usize,
    pub(crate) height: usize,
    tiles: Vec<Tile>,
    /// The blocked edges with a collider: of which tile, in which direction of [`FOUR`].
    edges: Vec<(GridPosition, usize)>,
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
            edges: Vec::new(),
        }
    }

    pub(crate) fn anchor(&self) -> (f32, f32) {
        (
            -((self.width - 1) as f32) / 2.0,
            -((self.height - 1) as f32) / 2.0,
        )
    }

    /// DeathArea.UpdateToMatch 27ECA30: map-space centres and sizes, in _up, _down, _left, _right order.
    pub(crate) fn border(&self) -> [(Vec2, Vec2); 4] {
        let (w, h) = (self.width as f32, self.height as f32);
        let (x, y) = (w * 0.5 - 0.5, h * 0.5 - 0.5);
        [
            ((x, h), (w + 2., 1.)),
            ((x, -1.), (w + 2., 1.)),
            ((-1., y), (1., h + 2.)),
            ((w, y), (1., h + 2.)),
        ]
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

    /// Tile.IsPassableGoTo (297F998), which only the routes ask, in the direction `to` of [`FOUR`].
    pub(super) fn goes(&self, p: GridPosition, mode: MotionMode, to: usize) -> bool {
        self.passable(p, mode) && self.tile(p).goes[mode as usize] & (1 << to) != 0
    }

    /// GetGotoDirectionalPassableMask (297189C): nobody in `modes` goes from `p` in the direction `to` of [`FOUR`],
    /// nor comes back from there.
    pub(crate) fn close_edge(&mut self, p: GridPosition, to: usize, modes: u8) {
        // BlockedEdge._InitCollider 29864DC destroys that of FLY_ONLY.
        if modes != MotionMode::Fly.bit() {
            self.edges.push((p, to));
        }
        let beside = GridPosition {
            row: p.row + FOUR[to].0,
            col: p.col + FOUR[to].1,
        };
        for (cell, to) in [(p, to), (beside, (to + 2) % 4)] {
            if !self.contains(cell) {
                continue;
            }
            for mode in [MotionMode::Walk, MotionMode::Fly] {
                if modes & mode.bit() != 0 {
                    self.tile_mut(cell).goes[mode as usize] &= !(1 << to);
                }
            }
        }
    }

    /// CheckObstacleLikeOrUnpassable (2969CD4).
    pub(crate) fn obstructs(&self, p: GridPosition, mode: MotionMode) -> bool {
        !self.passable(p, mode) || mode == MotionMode::Walk && self.tile(p).obstacle_like(0)
    }

    /// The tiles that stop whoever slides.
    pub(crate) fn wall(&self, p: GridPosition) -> bool {
        self.contains(p) && self.tiles[self.index(p)].wall
    }
    /// The colliders of the map, in the order in which it creates them (Map.ImportData 296A064): those of the tiles
    /// by row and column, then those of the blocked edges, 1 by .2 (prefab `edge`), whose object turns about the
    /// centre of the tile (2986340). Each is a number, the centre of its tile in world space, and its lower left and
    /// upper right corner from there.
    pub(crate) fn walls(&self) -> impl Iterator<Item = (usize, Vec2, [Vec2; 2])> + '_ {
        let centre = move |p: GridPosition| {
            let ((x, y), (u, v)) = (p.center(), self.anchor());
            (x + u, y + v)
        };
        let grids = (0..self.height as i32)
            .flat_map(|row| (0..self.width as i32).map(move |col| GridPosition { row, col }));
        let tiles = grids.filter(|&p| self.wall(p));
        let tiles = tiles.map(move |p| (self.index(p), centre(p), [(-0.5, -0.5), (0.5, 0.5)]));
        let edges = self.edges.iter().zip(self.tiles.len()..);
        tiles.chain(edges.map(move |(&(p, to), index)| {
            const NEAR: f32 = 0.5 - 0.5 * 0.2;
            const FAR: f32 = 0.5 + 0.5 * 0.2;
            let corners = match to {
                0 => [(-0.5, NEAR), (0.5, FAR)],
                1 => [(NEAR, -0.5), (FAR, 0.5)],
                2 => [(-0.5, -FAR), (0.5, -NEAR)],
                _ => [(-FAR, -0.5), (-NEAR, 0.5)],
            };
            (index, centre(p), corners)
        }))
    }
    /// Whether the one with this number is still there.
    pub(crate) fn has_wall(&self, index: usize) -> bool {
        self.tiles.get(index).is_none_or(|tile| tile.wall)
    }
    pub(crate) fn highland(&self, p: GridPosition) -> bool {
        self.contains(p) && self.tiles[self.index(p)].highland
    }
}

#[cfg(test)]
impl TileMap {
    /// One of roads alone.
    pub(crate) fn open(height: usize, width: usize) -> Self {
        let tile = Tile {
            board: Default::default(),
            terrain: None,
            key: "tile_road".into(),
            class: Arc::new(crate::parts::tile::Plain),
            behaviours: Arc::default(),
            passable: 3,
            goes: [15; 2],
            layer: PlayerSide::Default,
            overlap_height: None,
            highland: false,
            blockable: None,
            wall: false,
            buildable: 0,
            conditions: 0,
            players: 0,
            overlap: true,
            manual_overlap: false,
            kinds: Tile::DEFAULT,
            cost: 1,
            trench: false,
            starts: false,
            height: 0.,
            rise: 0.,
        };
        Self::new(width, height, vec![tile; width * height])
    }
}
