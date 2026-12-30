use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController as B,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
    scheduler::summon::RouteSpawn,
};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::{
    GridPosition as Grid,
    map::{EIGHT, FOUR, MotionMode, TileMap},
    route::RouteData,
};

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

// 2BFE4C4 / 3255FD0: include the start, but the garage tests its first neighbour first.
fn forward(map: &TileMap, start: Grid, dir: usize, mode: MotionMode, endpoints: bool) -> Grid {
    let (dr, dc) = FOUR[dir];
    let mut end = start;
    for _ in 0..map.width.max(map.height) {
        let at = Grid {
            row: end.row + dr,
            col: end.col + dc,
        };
        if !map.contains(at) || endpoints && endpoint(&map.tile(at).key) || map.obstructs(at, mode)
        {
            break;
        }
        end = at;
    }
    end
}

#[derive(Debug)]
struct Garage {
    source: Target,
    key: String,
    mode: MotionMode,
    spawn: RouteSpawn,
    offset: f32,
    endpoints: bool,
}

pub(in crate::parts) fn garage(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Garage {
        source: target(o, "_source")?,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        mode: one_of(
            o,
            "_motionMode",
            &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
            Data("require a MotionMode"),
        )?,
        spawn: RouteSpawn {
            harmless: o.bool("_unharmful")?,
            always_killed: o.bool("_alwaysCountAsKilled")?,
            ..Default::default()
        },
        offset: o.float("_endPosOffsetAlongDirection")?,
        endpoints: o.bool("_ignoreStartOrExit")?,
    }))
}

impl ActionNode for Garage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 3255D28 / 32561A8: the void array overload has no map random draw.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(host) = b
            .action_target(s, self.source)
            .filter(|&id| b.any_unit(id).is_some())
        else {
            return false;
        };
        let key = b
            .board(board)
            .text("enemy_key")
            .unwrap_or(&self.key)
            .to_owned();
        if key.is_empty() {
            return false;
        }
        let dir = usize::from(b.unit(host).direction);
        let start = b.grid(host);
        let end = forward(b.map(), start, dir, self.mode, self.endpoints);
        let mut data = RouteData::new(self.mode, start, end);
        data.every_checkpoint = true;
        data.move_and_wait(0.);
        let (x, y) = crate::math::DIRECTIONS[dir];
        data.checkpoints[0].reach_offset = (x * self.offset, y * self.offset);
        b.spawn_array(b.current_sid(), &key, Some(host), data, &self.spawn, None);
        true
    }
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
