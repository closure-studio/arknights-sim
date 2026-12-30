use super::{Action, ActionTargetType, BoardRef, Command, Node, Object, Site};
use crate::engine::{BattleController, BlinkTime, InstanceId};
use crate::parts::node::optional_key;
use crate::stage::GridPosition;

#[derive(Debug)]
pub(super) struct Blink {
    disappear: bool,
    whole_clips: bool,
    immediate: bool,
    destination: Destination,
}

#[derive(Debug)]
enum Destination {
    World,
    Grid {
        reject_root: bool,
        switch: bool,
    },
    Location,
    Next {
        or_end: bool,
    },
    Checkpoint {
        branch: Option<String>,
        start: bool,
        skip: bool,
    },
    Distance(String),
}

pub(in crate::parts) fn read(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let world = v.bool("_useRowAndColAsWorldPosition")?;
    let grid = v.bool("_useRowAndColOnBlackboard")?;
    let reject_root = v.bool("_failIfTargetGridIsRoot")?;
    let switch = v.bool("_switchState")?;
    let force = v.bool("_forceToMapPosition")?;
    let next = v.bool("_toNextCheckpoint")?;
    let or_end = v.bool("_toEndIfNoCheckpoint")?;
    let map = v.bool("_toMapPosition")?;
    let change = v.bool("_useNewRouteBeforeBlink")?;
    let branch = optional_key(v, "_branchId")?.unwrap_or_default();
    let start = v.bool("_newRouteStartPointAsTargetPosition")?;
    let skip = v.bool("_skipDisappearCheckpoint")?;
    let key = optional_key(v, "_distanceCustomKey")?;
    let destination = if world {
        Destination::World
    } else if grid {
        Destination::Grid {
            reject_root,
            switch,
        }
    } else if force {
        Destination::Location
    } else if next {
        Destination::Next { or_end }
    } else if map {
        Destination::Checkpoint {
            branch: change.then_some(branch),
            start,
            skip,
        }
    } else {
        Destination::Distance(key.unwrap_or_else(|| "dist".into()))
    };
    let blink = Blink {
        disappear: v.bool("_forceSetDisappear")?,
        whole_clips: v.bool("_useAnimSpeed")?,
        immediate: v.bool("_withoutSwitchToBlinkState")?,
        destination,
    };
    Ok(Box::new(Command(
        ActionTargetType::Source,
        Action::Blink(blink),
    )))
}

/// TryParseGridPosition 2BF95A0 searches for the first (row,col) match, not the whole string (99DD3F8).
pub(in crate::parts::node) fn location(text: &str) -> Option<GridPosition> {
    let (row, col) = text.split('(').skip(1).find_map(|s| {
        let (row, col) = s.split_once(')')?.0.split_once(',')?;
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        (digits(row) && digits(col)).then_some((row, col))
    })?;
    Some(GridPosition {
        row: row.parse().ok()?,
        col: col.parse().ok()?,
    })
}

/// 297BBDC / 297C168: sum straight segments through position checkpoints without advancing the cursor.
fn distance(b: &mut BattleController, id: InstanceId, goal: Option<GridPosition>) -> Option<f32> {
    let at = b.move_cursor(id);
    let mut from = b.locator(at);
    let cursor = b.cursor_mut(at);
    let mut index = cursor.index;
    let mut total = 0.;
    while let Some(point) = cursor.points.get(index) {
        if point.class.placed() {
            let to = cursor.target(index);
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            total += (dx * dx + dy * dy).sqrt();
            if goal.is_none_or(|grid| grid == point.data.position) {
                return Some(total);
            }
            from = to;
        }
        let next = cursor.peek(index);
        if next == index {
            break;
        }
        index = next;
    }
    None
}

impl Blink {
    /// BlinkNode.Execute 335BCD4. A changed route stays changed even if the destination fails.
    pub(super) fn execute(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        board: Option<&BoardRef>,
    ) -> bool {
        if self.disappear {
            b.set_disappeared(id, true);
            b.set_disappeared(id, false);
        }
        let bb = b.board(board);
        let time = (!self.immediate).then(|| BlinkTime {
            hidden: bb.number("delay").unwrap_or_default(),
            whole_clips: self.whole_clips,
        });
        let (length, skip) = match &self.destination {
            Destination::World => {
                let Some((x, y)) = bb.number("col").zip(bb.number("row")) else {
                    return false;
                };
                if !b
                    .map()
                    .passable(GridPosition::from_vector_position(x, y), b.enemy(id).path)
                {
                    return false;
                }
                b.force_position(id, (x, y));
                return true;
            }
            Destination::Grid {
                reject_root,
                switch,
            } => {
                let Some((row, col)) = bb.int("row").zip(bb.int("col")) else {
                    return false;
                };
                let tile = GridPosition { row, col };
                return (!reject_root || b.grid(id) != tile) && b.blink_to_tile(id, tile, !switch);
            }
            Destination::Location => {
                let Some(tile) = bb.text("location").and_then(location) else {
                    return false;
                };
                return b.blink_to_tile(id, tile, true);
            }
            Destination::Next { or_end } => {
                let length = distance(b, id, None).or_else(|| {
                    or_end.then(|| {
                        b.cursor(b.main_cursor(id))
                            .estimate(b.stage(), b.enemy(id).map_position())
                    })
                });
                (length, false)
            }
            Destination::Checkpoint {
                branch,
                start,
                skip,
            } => {
                if let Some(default) = branch {
                    let key = bb.text("branch_id").unwrap_or(default).to_owned();
                    let index = bb.int("action_index").unwrap_or(0);
                    if key.is_empty() {
                        return false;
                    }
                    let Some((route, _)) = b.branch_route(b.current_sid(), &key, index) else {
                        return false;
                    };
                    let data = (*b.stage().routes.get(&route).data).clone();
                    let route = b.generate_route(data);
                    b.reassign_route(id, route, 0);
                }
                let goal = if *start {
                    b.cursor(b.main_cursor(id)).data.start
                } else if let Some(tile) = b.board(board).text("location").and_then(location) {
                    tile
                } else {
                    return false;
                };
                (distance(b, id, Some(goal)), *skip)
            }
            Destination::Distance(key) => (bb.number(key), false),
        };
        length.is_some_and(|length| b.blink(id, length, time, skip))
    }
}
