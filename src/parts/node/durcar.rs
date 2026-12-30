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

#[derive(Debug)]
struct Forward {
    offset: f32,
    endpoints: bool,
    fall: bool,
    mid: Option<f32>,
}

impl Forward {
    fn read(o: &mut Object<'_>, fall: bool) -> Result<Self> {
        Ok(Self {
            offset: o.float("_endPosOffsetAlongDirection")?,
            endpoints: o.bool("_ignoreStartOrExit")?,
            fall,
            mid: None,
        })
    }

    // 2BFE4C4 / 3255FD0 / 325767C: the turn inserts an extra origin, so it tests the origin too.
    fn route(
        &self,
        map: &TileMap,
        start: Grid,
        dir: usize,
        mode: MotionMode,
        turn: bool,
    ) -> RouteData {
        let (dr, dc) = FOUR[dir];
        let (x, y) = crate::math::DIRECTIONS[dir];
        let mut data = RouteData::new(mode, start, start);
        data.every_checkpoint = true;
        for step in i32::from(!turn)..=map.width.max(map.height) as i32 {
            let at = Grid {
                row: start.row + dr * step,
                col: start.col + dc * step,
            };
            if !map.contains(at) || self.endpoints && endpoint(&map.tile(at).key) {
                break;
            }
            let blocked = if self.fall || self.mid.is_some() {
                !map.passable(at, mode)
            } else {
                map.obstructs(at, mode)
            };
            if blocked {
                break;
            }
            data.end = at;
            // 3256788–32567C4: the rock visits every passable tile, even holes.
            if let Some(mid) = self.mid {
                data.move_and_wait(0.);
                data.checkpoints.last_mut().unwrap().reach_offset = (x * mid, y * mid);
            }
            // 3257808: a hole is the destination, not an obstacle before it.
            if self.fall && map.tile(at).kinds & 2 != 0 {
                break;
            }
        }
        if self.mid.is_none() {
            data.move_and_wait(0.);
        }
        if turn {
            data.checkpoints[0].position = start;
            data.move_and_wait(0.);
        }
        if let Some(last) = data.checkpoints.last_mut() {
            last.reach_offset = (x * self.offset, y * self.offset);
        }
        data
    }
}

#[derive(Debug)]
struct Turn {
    character: Target,
    enemy: Target,
    from_board: bool,
    scan: Forward,
}

pub(in crate::parts) fn turn(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let fall = o.bool("_routeCanFallInHole")?;
    Ok(Box::new(Turn {
        character: target(o, "_character")?,
        enemy: target(o, "_enemy")?,
        from_board: o.bool("_setDirectByBB")?,
        scan: Forward::read(o, fall)?,
    }))
}

impl ActionNode for Turn {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }

    // 325723C / 32575B8 / 32579A0: only the character path requires a directional deployment.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let character = b
            .action_target(s, self.character)
            .filter(|&id| b.is_character(id));
        if character.is_none() && !self.from_board {
            return false;
        }
        let Some(enemy) = b.action_target(s, self.enemy).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let (start, dir) = if self.from_board {
            let Some(name) = b.board(board).text("direction") else {
                return false;
            };
            let Some(dir) = super::spatial::direction_index(name) else {
                return false;
            };
            (b.grid(enemy), dir)
        } else {
            let id = character.unwrap();
            if !b.character(id).build_condition.need_specify_direction {
                return false;
            }
            (b.grid(id), usize::from(b.unit(id).direction))
        };
        let route = self
            .scan
            .route(b.map(), start, dir, b.enemy(enemy).path, true);
        b.reconstruct_route(enemy, route.end, route.checkpoints);
        true
    }
}

#[derive(Debug)]
struct Garage {
    source: Target,
    key: String,
    mode: MotionMode,
    spawn: RouteSpawn,
    scan: Forward,
}

pub(in crate::parts) fn garage(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let scan = Forward::read(o, false)?;
    garage_with(o, scan)
}

pub(in crate::parts) fn rockfl(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let scan = Forward {
        offset: o.float("_endPosOffsetAlongDirection")?,
        endpoints: false,
        fall: false,
        mid: Some(o.float("_midPosOffsetAlongDirection")?),
    };
    garage_with(o, scan)
}

fn garage_with(o: &mut Object<'_>, scan: Forward) -> Result<Box<dyn ActionNode>> {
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
        scan,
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
        let data = self
            .scan
            .route(b.map(), b.grid(host), dir, self.mode, false);
        // 32568EC: no last checkpoint means the native array access fails before spawning.
        if data.checkpoints.is_empty() {
            return false;
        }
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
