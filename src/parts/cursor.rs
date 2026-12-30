//! What each class of cursor makes of the points of its route.
use crate::engine::BattleController;
use crate::entity::cursor::At;
use crate::math::{Vec2, norm, within};
use crate::parts::checkpoint::cell;
use crate::stage::RouteMap;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};

const REACH: f32 = f32::from_bits(0x3d4c_cccd);

/// PredictReached: where the next target lies, in which direction, and whether the step reaches it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Predicted {
    pub(crate) direction: Vec2,
    pub(crate) next: Vec2,
    pub(crate) reached: bool,
}

/// Route.CheckReached 2982CAC/2982CB8, independent of pending checkpoints.
pub(super) fn route_reached(battle: &BattleController, at: At) -> bool {
    let end = battle.cursor(at).data.end;
    let locator = battle.locator(at);
    cell(battle.map(), locator) == Some(end) && within(end.center(), locator, REACH)
}

/// DirectionCursor with the steps that others replace.
pub(crate) trait CursorClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// CheckReached 2975A64: whether it is at the end of its route.
    fn reached(&self, battle: &BattleController, at: At) -> bool {
        let cursor = battle.cursor(at);
        if cursor.data.every_checkpoint && cursor.index < cursor.points.len() {
            return false;
        }
        route_reached(battle, at)
    }

    /// PredictReached 297A2B0. It looks past the points that nobody moves to and leaves the cursor where
    /// it is.
    fn predict(&self, battle: &mut BattleController, at: At, step: f32) -> Predicted {
        let locator = battle.locator(at);
        let (x, y) = battle.next_target(at);
        let (u, v) = battle.cursor(at).offset;
        Predicted {
            direction: norm((x - locator.0, y - locator.1)),
            next: (x - u, y - v),
            reached: within((x, y), locator, step),
        }
    }

    /// GetNextDirection 2975B48, which may pass more than one point.
    fn direction(&self, battle: &mut BattleController, at: At) -> Vec2 {
        let mut from = battle.locator(at);
        let Some(grid) = cell(battle.map(), from) else {
            return battle.go_back(from);
        };
        if let Some((x, y)) = battle.center_first(at, grid) {
            return norm((x - from.0, y - from.1));
        }
        while battle.cursor(at).index < battle.cursor(at).points.len() {
            let index = battle.cursor(at).index;
            let mut here = battle.here(at, index);
            here.locator = from;
            let class = battle.cursor(at).points[index].class;
            let direction = class.direction(&here);
            if !class.reached(&here) {
                return direction;
            }
            if class.relocates() {
                from = battle.locator(at);
            }
            battle.move_next(at);
        }
        let stage = battle.stage();
        let node = battle.cursor(at).node(stage, RouteMap::Target, grid);
        let Some(node) = node.filter(|node| node.valid()) else {
            return (0., 0.);
        };
        let (x, y) = node.next_grid(grid).center();
        norm((x - from.0, y - from.1))
    }

    /// Reset 297A108.
    fn reset(&self, battle: &mut BattleController, at: At) {
        battle.rewind(at);
        battle.cursor_mut(at).visited.clear();
    }
}

#[derive(Debug)]
pub(crate) struct DirectionCursor;

impl CursorClass for DirectionCursor {}

/// TracePositionCursor 297CBC4: straight to the end of its route, which follows whom it traces.
#[derive(Debug)]
pub(crate) struct TracePositionCursor;

impl CursorClass for TracePositionCursor {
    /// 297D740.
    fn reached(&self, battle: &BattleController, at: At) -> bool {
        let cursor = battle.cursor(at);
        let (locator, end) = (battle.locator(at), cursor.data.end);
        cursor.marked
            || cell(battle.map(), locator) == Some(end) && within(end.center(), locator, REACH)
    }

    /// 297D20C.
    fn predict(&self, battle: &mut BattleController, at: At, step: f32) -> Predicted {
        let locator = battle.locator(at);
        let cursor = battle.cursor_mut(at);
        let ((x, y), (u, v)) = (cursor.data.end.center(), cursor.reached_offset);
        let next = (x + u, y + v);
        cursor.marked = cursor.marked || within(next, locator, step);
        if cursor.marked {
            return Predicted {
                direction: (0., 0.),
                next: locator,
                reached: true,
            };
        }
        Predicted {
            direction: norm((next.0 - locator.0, next.1 - locator.1)),
            next,
            reached: false,
        }
    }

    /// 297D4CC. Off the map it gives a place instead of a direction.
    fn direction(&self, battle: &mut BattleController, at: At) -> Vec2 {
        let locator = battle.locator(at);
        let Some(grid) = cell(battle.map(), locator) else {
            let (x, y) = battle.go_back(locator);
            return (locator.0 + x, locator.1 + y);
        };
        let cursor = battle.cursor(at);
        let node = cursor.node(battle.stage(), RouteMap::Target, grid);
        let Some(node) = node.filter(|node| node.valid()) else {
            return (0., 0.);
        };
        let ((x, y), (u, v)) = (node.next_grid(grid).center(), cursor.reached_offset);
        norm(((x + u) - locator.0, (y + v) - locator.1))
    }
}
