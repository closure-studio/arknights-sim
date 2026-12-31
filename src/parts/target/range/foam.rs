use super::*;
use crate::parts::target::tile::Options;

/// FoamSpreadRange: it spreads from tile to tile around its character, and lies where it got to.
#[derive(Debug)]
struct Foam {
    /// `_spreadOffsetsRightBasis`, for one that faces right.
    offsets: Vec<GridPosition>,
    through_invalid: bool,
    other_seeds: bool,
    feet: bool,
    options: Options,
    ignores_hit_range: bool,
    /// `_maxNum`, if `_limitTargetNum`, or 256 (2AA7EA8).
    most: i32,
}

pub(in crate::parts) fn foam(f: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    use crate::read::{Rule, Unused};
    // get_extendable 2AA6C10 is false, UpdateExtend 2AA8474 does nothing.
    f.ignore(Unused::Native, &["_extendable"]);
    if !own.shapes.is_empty() {
        return Err(f.reject("Collider2D", Rule::Scope("require no colliders of its own")));
    }
    // Nothing shipped asks for the queue of BFS (2AA7910).
    f.member("_traversalMode", &[("DFS", 1)], Rule::Scope("require DFS"))?;
    let most = if f.truth("_limitTargetNum")? {
        f.whole("_maxNum")?
    } else {
        f.ignore(Unused::Native, &["_maxNum"]);
        256
    };
    let mut options = None;
    f.below("_options", &mut |fields| {
        options = Some(Options::read(fields)?);
        Ok(())
    })?;
    Ok(Arc::new(Foam {
        offsets: offsets(f, "_spreadOffsetsRightBasis")?,
        through_invalid: f.truth("_expandThroughInvalidTiles")?,
        other_seeds: f.truth("_fallbackToOtherSeedOffsets")?,
        feet: f.truth("_prioritizeFeetTile")?,
        options: options.expect("it has been read"),
        ignores_hit_range: f.truth("_ignoreHitRange")?,
        most,
    }))
}

impl Foam {
    /// _ValidateTile 2AA8658 asks whether its owner reaches itself (2AA87E4), not that tile.
    fn valid(&self, b: &BattleController, id: InstanceId, at: GridPosition) -> bool {
        (self.ignores_hit_range || b.in_hit_range(id, Some(id), b.grid(id)))
            && self.options.accepts(b, at)
    }
    /// _ComputeFoamWorldTiles 2AA7400, in the order in which it reaches them.
    fn spread(&self, b: &BattleController, id: InstanceId, most: i32) -> Vec<GridPosition> {
        let mut tiles = Vec::new();
        if most < 1 || self.offsets.is_empty() {
            return tiles;
        }
        let mut most = most as usize;
        let (from, direction) = (b.grid(id), b.unit(id).direction);
        let beside = |at: GridPosition, offset: &GridPosition| {
            // RotateVector from RIGHT to where it faces.
            let up = crate::engine::turned_up((offset.col as f32, offset.row as f32), 1);
            let (col, row) = crate::engine::turned_up(up, (4 - direction) % 4);
            GridPosition {
                row: at.row + row as i32,
                col: at.col + col as i32,
            }
        };
        let valid = |at| b.on_map(at) && self.valid(b, id, at);
        if self.feet {
            if valid(from) {
                tiles.push(from);
            }
            if tiles.len() >= most {
                return tiles;
            }
            // 2AA7820: without the tile at its feet there is room for one less.
            most -= usize::from(tiles.is_empty());
        }
        // _TryAddSeedTiles 2AA8848: the others only if the first one fails.
        let mut open = Vec::new();
        let first = beside(from, &self.offsets[0]);
        if valid(first) {
            tiles.push(first);
            open.push(first);
        } else if self.other_seeds {
            for offset in &self.offsets[1..] {
                if tiles.len() >= most {
                    break;
                }
                let at = beside(from, offset);
                if valid(at) {
                    tiles.push(at);
                    open.push(at);
                }
            }
        }
        let mut visited = tiles.clone();
        while tiles.len() < most {
            let Some(from) = open.pop() else { break };
            for offset in self.offsets.iter().rev() {
                let at = beside(from, offset);
                if visited.contains(&at) {
                    continue;
                }
                visited.push(at);
                if !b.on_map(at) {
                    continue;
                }
                let valid = self.valid(b, id, at);
                if valid {
                    tiles.push(at);
                }
                if valid || self.through_invalid {
                    open.push(at);
                }
                if tiles.len() >= most {
                    break;
                }
            }
        }
        tiles
    }
}

impl RangeClass for Foam {
    fn init(&self, _: &mut Range, _: &RangeOptions, _: &RangeTable) {}
    fn set_board(&self, r: &mut Range, board: &crate::engine::Blackboard) {
        r.grid_board = Some(Arc::new(board.clone()));
    }
    fn initialized(&self, b: &mut BattleController, r: &crate::engine::RangeRef, id: InstanceId) {
        // UpdateRangeByOptions 2AA6E64: only a Character spreads it.
        let tiles = if b.is_character(id) {
            let board = b.grid_range(r).grid_board.as_ref();
            let most = board.and_then(|board| board.int("max_cnt"));
            self.spread(b, id, most.unwrap_or(self.most))
        } else {
            Vec::new()
        };
        let (from, direction) = (b.grid(id), b.unit(id).direction);
        // ConstructBoundingBoxes 44392F0 turns the grids against its direction.
        let offsets = tiles.iter().map(|at| {
            let offset = ((at.col - from.col) as f32, (at.row - from.row) as f32);
            let (col, row) = crate::engine::turned_up(offset, direction);
            GridPosition {
                row: row as i32,
                col: col as i32,
            }
        });
        let shapes = crate::engine::RangeRow::new(offsets.collect())
            .boxes
            .to_vec();
        // _RebuildBoxCollider 2AA7F58 keeps as many colliders as there are boxes.
        let options = RangeOptions {
            id: Some(shapes.len().to_string().into()),
            radius: -1.,
        };
        let own = b.range_mut(r);
        own.grids = tiles.into();
        own.loaded.clone_from(&options.id);
        own.origin = Some(shapes.clone());
        own.shapes = shapes;
        b.update_range_options(r, &options);
    }
}
