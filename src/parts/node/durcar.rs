use super::Site;
use crate::engine::{
    BattleController as B,
    action::{ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Fields, Object, Result, Unused};
use crate::stage::{GridPosition as Grid, map::EIGHT};

#[derive(Debug)]
struct Overlap {
    ignore_mask: Option<i32>,
    endpoints: bool,
    height: bool,
    ignore_hole: bool,
}

pub(in crate::parts) fn overlap(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let ignore_mask = if o.bool("_ignoreCheckSomeTiles")? {
        Some(o.mask("_ignoredAdvancedBuildMask", crate::parts::tile::ADVANCED)?)
    } else {
        o.ignore(Unused::Native, &["_ignoredAdvancedBuildMask"]);
        None
    };
    Ok(Box::new(Overlap {
        ignore_mask,
        endpoints: o.bool("_checkStartOrExit")?,
        height: o.bool("_checkHeightType")?,
        ignore_hole: o.bool("_ignoreHole")?,
    }))
}

// 29703CC / 2993C64 / 2993BD4
fn endpoint(key: &str) -> bool {
    key.contains("tile_start") || key.contains("tile_end")
}

impl ActionNode for Overlap {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }

    // 3256BC0: use the main cursor and path motion, not the current movement mode.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b
            .action_target(s, Target::BuffOwner)
            .filter(|&id| b.is_enemy(id))
        else {
            return false;
        };
        let enemy = b.enemy(id);
        let (x, y) = enemy.map_position();
        let center = Grid::from_vector_position(x, y);
        let cursor = b.cursor(b.main_cursor(id));
        let map = b.map();
        EIGHT.into_iter().any(|(dr, dc)| {
            let at = Grid {
                row: center.row + dr,
                col: center.col + dc,
            };
            if cursor.index == 0 && at == cursor.data.start {
                return false;
            }
            if map.contains(at) {
                let tile = map.tile(at);
                let blocked = if self.ignore_hole {
                    !map.passable(at, enemy.path)
                } else {
                    map.obstructs(at, enemy.path)
                };
                if !(blocked
                    || self.height && tile.highland
                    || self.endpoints && endpoint(&tile.key))
                    || self.ignore_mask == Some(tile.conditions)
                {
                    return false;
                }
            }
            // 32570EC–3257104: keep both f32 subtractions and strict comparisons.
            (dc == 0 || (at.col as f32 - x).abs() - 0.15 - 0.5 < 0.)
                && (dr == 0 || (at.row as f32 - y).abs() - 0.15 - 0.5 < 0.)
        })
    }
}
