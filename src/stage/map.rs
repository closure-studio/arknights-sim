use super::{Board, Scenario};
use crate::Tile;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Red,
    FlyingRed,
    Blue,
}

impl Tile {
    pub fn gate(&self) -> Option<Gate> {
        match self.tile_key.as_str() {
            "tile_start" => Some(Gate::Red),
            "tile_flystart" => Some(Gate::FlyingRed),
            "tile_end" => Some(Gate::Blue),
            _ => None,
        }
    }

    pub fn can_deploy_ranged(&self) -> bool {
        self.gate().is_none() && matches!(self.buildable_type, 2 | 3)
    }

    pub fn can_deploy_melee(&self) -> bool {
        self.gate().is_none() && matches!(self.buildable_type, 1 | 3)
    }
}

impl Board {
    pub(super) fn tile(&self, row: usize, col: usize) -> Option<&Tile> {
        self.tiles.get(*self.map.iter().rev().nth(row)?.get(col)?)
    }
}

impl Scenario {
    /// Coordinates start at the lower left, as in route and deployment data.
    pub fn tile(&self, row: usize, col: usize) -> Option<&Tile> {
        self.board.tile(row, col)
    }

    pub fn gates(&self) -> impl Iterator<Item = (usize, usize, Gate)> + '_ {
        self.board
            .map
            .iter()
            .rev()
            .enumerate()
            .flat_map(move |(row, cells)| {
                cells.iter().enumerate().filter_map(move |(col, &index)| {
                    Some((row, col, self.board.tiles.get(index)?.gate()?))
                })
            })
    }

    pub fn high_ground(&self, row: usize, col: usize) -> bool {
        self.tile(row, col).is_some_and(|t| t.height_type == 1)
    }
}
