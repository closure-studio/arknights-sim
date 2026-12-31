//! ContinuousRangeWithConditions: the tiles that its character reaches from its own in some steps over tiles that suit.
use super::*;
use crate::engine::RangeRef;
use crate::parts::target::tile::Options;

#[derive(Debug)]
struct Continuous {
    /// `_depth`: how many steps.
    depth: i32,
    options: Options,
}

pub(in crate::parts) fn continuous(
    f: &mut dyn Fields,
    own: Colliders,
) -> Result<Arc<dyn RangeClass>> {
    use crate::read::{Rule, Unused};
    // get_extendable 2A9D0BC is false, UpdateExtend 2A9DED4 does nothing.
    f.ignore(Unused::Native, &["_extendable"]);
    if !own.shapes.is_empty() {
        return Err(f.reject("Collider2D", Rule::Scope("require no colliders of its own")));
    }
    let mut options = None;
    f.below("_options", &mut |fields| {
        options = Some(Options::read(fields)?);
        Ok(())
    })?;
    Ok(Arc::new(Continuous {
        depth: f.whole("_depth")?,
        options: options.expect("it has been read"),
    }))
}

impl Continuous {
    /// _SearchAndMark 2A9D5C0, which asks nothing of the first tile but that it is on the map.
    fn search(&self, b: &BattleController, root: GridPosition) -> Vec<GridPosition> {
        let mut found = Vec::new();
        let mut open = vec![root];
        for _ in 0..=self.depth {
            for at in std::mem::take(&mut open) {
                if found.contains(&at)
                    || !b.on_map(at)
                    || at != root && !self.options.accepts(b, at)
                {
                    continue;
                }
                found.push(at);
                open.extend(crate::stage::map::FOUR.map(|(row, col)| GridPosition {
                    row: at.row + row,
                    col: at.col + col,
                }));
            }
            if open.is_empty() {
                break;
            }
        }
        found
    }
    /// UpdateRangeByOptions 2A9D290.
    fn rebuild(&self, b: &mut BattleController, r: &RangeRef, id: InstanceId) {
        let (root, direction) = (b.grid(id), b.unit(id).direction);
        let tiles = self.search(b, root);
        // ConstructBoundingBoxes 44392F0 turns the grids against its direction.
        let offsets = tiles.iter().map(|at| {
            let offset = ((at.col - root.col) as f32, (at.row - root.row) as f32);
            let (col, row) = crate::engine::turned_up(offset, direction);
            GridPosition {
                row: row as i32,
                col: col as i32,
            }
        });
        let shapes = crate::engine::RangeRow::new(offsets.collect())
            .boxes
            .to_vec();
        // _RebuildBoxCollider 2A9D9B8 keeps as many colliders as there are boxes.
        let options = RangeOptions {
            id: Some(shapes.len().to_string().into()),
            radius: -1.,
        };
        let own = b.range_mut(r);
        own.loaded.clone_from(&options.id);
        own.origin = Some(shapes.clone());
        own.shapes = shapes;
        b.update_grids(r, id, tiles);
        Moved.update_options(b, r, &options);
    }
}
/// Only what the engine does once the colliders of a range are others.
#[derive(Debug)]
struct Moved;
impl RangeClass for Moved {}

impl RangeClass for Continuous {
    fn initialized(&self, b: &mut BattleController, r: &RangeRef, id: InstanceId) {
        // get_owner 2A9CD24: only a Character searches.
        if b.is_character(id) {
            self.rebuild(b, r, id);
        }
    }
    fn update_options(&self, b: &mut BattleController, r: &RangeRef, _: &RangeOptions) {
        if let Some(id) = b.grid_range(r).owner.lock(b) {
            self.initialized(b, r, id);
        }
    }
}
