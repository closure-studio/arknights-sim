//! Gravity and hits move EnemyRistar along a contiguous line of matching tiles.
use super::{Site, target};
use crate::engine::{
    BattleController,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::parts::unit::ristar::{Hits, first_counter, refresh_count};
use crate::read::{Fields, Object, Result};
use crate::stage::{GridPosition as Grid, map::FOUR, route::CheckpointData};

type Node = Result<Box<dyn ActionNode>>;
const ZERO: Grid = Grid { row: 0, col: 0 };
const DIRECTION: &str = "ally_source_direction";

#[derive(Debug)]
enum Action {
    Vertical(ActionTargetType, f32),
    Adjacent { gravity: bool, keys: Vec<String> },
    Move { ally: bool, keys: Vec<String> },
}

pub(in crate::parts) fn vertical(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Vertical(
        target(o, "_source")?,
        o.float("_ignoredOffset")?,
    )))
}

pub(in crate::parts) fn adjacent(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Adjacent {
        gravity: o.bool("_isGravity")?,
        keys: o.words("_tileKeyList")?,
    }))
}

pub(in crate::parts) fn move_to(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Move {
        ally: o.bool("_isAllyTrigger")?,
        keys: o.words("_tileKeyList")?,
    }))
}

// 2BFE4C4 / 2BFF6D0: exclude the origin and stop at the first key outside the list.
fn road<'a>(
    b: &'a BattleController,
    mut at: Grid,
    direction: i32,
    keys: &'a [String],
) -> impl Iterator<Item = Grid> + 'a {
    std::iter::from_fn(move || {
        let &(row, col) = FOUR.get(direction as usize)?;
        at.row += row;
        at.col += col;
        b.on_map(at).then_some(at)
    })
    .take_while(|&at| keys.iter().any(|key| key == b.tile(at).key.as_ref()))
}

impl ActionNode for Action {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // RistarInVerticalMovement 325A930 tests any live enemy, not just EnemyRistar.
        if let Self::Vertical(who, offset) = self {
            let Some(id) = b
                .action_target(s, *who)
                .filter(|&id| b.is_enemy(id) && b.alive(id))
            else {
                return false;
            };
            let points = &b.cursor(b.main_cursor(id)).data.checkpoints;
            return points.len() == 2
                && (points[1].position.center().1 - b.enemy(id).map_position().1).abs() > *offset;
        }
        let Some(id) = s.target.filter(|&t| {
            b.any_unit(t)
                .is_some_and(|u| u.own.find::<Hits>().is_some())
        }) else {
            return false;
        };
        // HasTileAlongDirection 32DE840 uses the executing board, not the counter.
        if let Self::Adjacent { gravity, keys } = self {
            let dir = if *gravity {
                let Some(owner) = b.bottom(ZERO) else {
                    return false;
                };
                i32::from(b.unit(owner).direction)
            } else {
                b.board(board).int(DIRECTION).unwrap_or_default()
            };
            return road(b, b.grid(id), dir, keys).next().is_some();
        }
        // RistarMove 325A374 requires the controller even on an ally trigger.
        let Self::Move { ally, keys } = self else {
            unreachable!()
        };
        let Some(owner) = b.bottom(ZERO) else {
            return false;
        };
        let dir = if *ally {
            let Some(counter) = first_counter(b, id).and_then(|f| b.unit(id).buffs.board(f.uid))
            else {
                return false;
            };
            b.board(Some(counter)).int(DIRECTION).unwrap_or_default()
        } else {
            i32::from(b.unit(owner).direction)
        };
        let Some(end) = road(b, b.grid(id), dir, keys).last() else {
            return false;
        };
        let data = &b.cursor(b.main_cursor(id)).data;
        if data.checkpoints.first().is_none_or(|p| p.position == end) {
            return false;
        }
        // 325A724 / 325A784: same wait time on both paths, keep other fields when reusing.
        let mut route = (**data).clone();
        if route.checkpoints.len() < 2 {
            route.checkpoints.clear();
            route.move_and_wait(99999.);
        }
        let points = &mut route.checkpoints;
        points[0].kind = CheckpointData::MOVE;
        points[0].position = end;
        points[1].kind = 1;
        points[1].position = end;
        points[1].time = 99999.;
        b.reconstruct_route(id, ZERO, route.checkpoints);
        refresh_count(b, id, true);
        true
    }
}
