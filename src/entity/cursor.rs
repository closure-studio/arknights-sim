use crate::engine::Fp;
use crate::math::{Vec2, norm, within};
use crate::stage::route::{Checkpoint as RouteCheckpoint, Route};
use crate::stage::{GridPosition, RouteMap, RouteNode, Stage};

const REACH: f32 = f32::from_bits(0x3d4c_cccd);
const STABLY: f32 = 0.25;

#[derive(Clone, Copy)]
enum Checkpoint {
    Move { target: Vec2, next_map: RouteMap },
    WaitForSeconds { time: Fp },
}

impl Checkpoint {
    fn begin(route: &Route, index: usize) -> Option<Self> {
        Some(match *route.checkpoints.get(index)? {
            RouteCheckpoint::Move { target, .. } => Self::Move {
                target: target.center(),
                next_map: RouteMap::Checkpoint(index),
            },
            RouteCheckpoint::WaitForSeconds { time } => Self::WaitForSeconds { time },
        })
    }
}

#[derive(Clone)]
pub(super) struct DirectionCursor {
    pub(super) index: usize,
    current: Option<Checkpoint>,
    route_index: usize,
    offset: Vec2,
    next_grid: GridPosition,
}

// GetSafeNextGrid (0x2983930) uses the cell itself if the table has no outgoing edge.
fn safe_next(node: RouteNode, grid: GridPosition) -> GridPosition {
    match node.next {
        Some(next) => next,
        None => grid,
    }
}

/// GetSafeNextDirection (0x2982340).
fn heading(node: RouteNode, grid: GridPosition) -> Vec2 {
    let (a, b) = grid.center();
    let (u, v) = safe_next(node, grid).center();
    norm((u - a, v - b))
}

impl DirectionCursor {
    pub(super) fn new(
        route_index: usize,
        position: Vec2,
        spawn_offset: Vec2,
        route: &Route,
    ) -> Self {
        Self {
            index: 0,
            current: Checkpoint::begin(route, 0),
            route_index,
            // Cancel the original jitter, not the rounded displacement.
            offset: (-spawn_offset.0, -spawn_offset.1),
            next_grid: GridPosition::from_vector_position(position.0, position.1),
        }
    }

    pub(super) fn route<'a>(&self, stage: &'a Stage) -> &'a Route {
        let Some(route) = &stage.routes[self.route_index] else {
            unreachable!("Stage::load requires an existing WALK or FLY route for SPAWN")
        };
        route
    }

    pub(super) fn locator(&self, position: Vec2) -> Vec2 {
        (position.0 + self.offset.0, position.1 + self.offset.1)
    }

    fn advance(&mut self, stage: &Stage) {
        self.index += 1;
        self.current = Checkpoint::begin(self.route(stage), self.index);
    }

    fn reached(
        &self,
        stage: &Stage,
        checkpoint: Checkpoint,
        locator: Vec2,
        grid: GridPosition,
    ) -> bool {
        match checkpoint {
            Checkpoint::Move { target, next_map } => {
                // SB4: alwaysCheckCurrentPoint is false, so an invalid cell also counts as reached.
                !stage.map.contains(grid)
                    || self.node(stage, next_map, grid).distance < 0
                    || within(locator, target, REACH)
            }
            Checkpoint::WaitForSeconds { time } => time <= Fp::from(0),
        }
    }

    pub(super) fn tick(&mut self, stage: &Stage, locator: Vec2, dt: Fp) {
        let Some(checkpoint) = &mut self.current else {
            return;
        };
        if let Checkpoint::WaitForSeconds { time } = checkpoint {
            *time = (*time - dt).max(Fp::from(0));
        }
        let checkpoint = *checkpoint;
        let grid = GridPosition::from_vector_position(locator.0, locator.1);
        if self.reached(stage, checkpoint, locator, grid) {
            self.advance(stage);
        }
    }

    pub(super) fn at_exit(&self, stage: &Stage, locator: Vec2) -> bool {
        // SB5: visitEveryCheckPoint is false; even an unfinished route can exit here.
        let end = self.route(stage).end;
        GridPosition::from_vector_position(locator.0, locator.1) == end
            && within(end.center(), locator, REACH)
    }

    /// GetContDirectionAfterEnd (0x2982B0C) gives columns priority at corners.
    pub(super) fn direction_after_exit(&self, stage: &Stage) -> Vec2 {
        let end = self.route(stage).end;
        if end.col <= 0 {
            (-1.0, 0.0)
        } else if end.col as usize + 1 >= stage.map.width {
            (1.0, 0.0)
        } else if end.row <= 0 {
            (0.0, -1.0)
        } else if end.row as usize + 1 >= stage.map.height {
            (0.0, 1.0)
        } else {
            // SB10: an interior exit has no continuation, even with residual velocity.
            (0.0, 0.0)
        }
    }

    fn node(&self, stage: &Stage, map: RouteMap, grid: GridPosition) -> RouteNode {
        let Some(node) = stage.route_node(self.route_index, map, grid) else {
            unreachable!(
                "target and MOVE maps cover every in-map cell, including the spawn locator (in-map start and spawnRandomRange x and y in [0, 0.5])"
            )
        };
        node
    }

    pub(super) fn estimate(&self, stage: &Stage, position: Vec2) -> f32 {
        let route = self.route(stage);
        let (map, target, tail) = route
            .checkpoints
            .iter()
            .enumerate()
            .skip(self.index)
            .find_map(|(i, c)| match c {
                RouteCheckpoint::Move { target, remaining } => {
                    Some((RouteMap::Checkpoint(i), *target, *remaining))
                }
                _ => None,
            })
            .unwrap_or((RouteMap::Target, route.end, 0));
        let (x, y) = self.locator(position);
        let cell = GridPosition::from_vector_position(x, y);
        let Some(node) = stage
            .route_node(self.route_index, map, cell)
            .filter(|n| n.distance >= 0)
        else {
            let (a, b) = target.center();
            return ((a - x) * (a - x) + (b - y) * (b - y)).sqrt();
        };
        let (a, b) = cell.center();
        let (dx, dy) = heading(node, cell);
        (a - x) * dx + (b - y) * dy + (node.distance + tail) as f32
    }

    fn target_next(&self, stage: &Stage, grid: GridPosition) -> GridPosition {
        // Only routes without checkpoints visit every node stably.
        safe_next(self.node(stage, RouteMap::Target, grid), grid)
    }

    fn stable_target(&mut self, stage: &Stage, grid: GridPosition, locator: Vec2) -> Option<Vec2> {
        let route = self.route(stage);
        if !route.checkpoints.is_empty() {
            return None;
        }
        if grid != self.next_grid {
            self.next_grid = self.target_next(stage, grid);
        }
        if stage.map.passable(self.next_grid, route.mode) {
            let center = self.next_grid.center();
            if !within(locator, center, STABLY) {
                return Some(center);
            }
            self.next_grid = self.target_next(stage, self.next_grid);
        }
        None
    }

    /// PredictReached (0x297A36C) looks past waits without advancing the cursor. It returns the
    /// position of the next target and whether `step` reaches it.
    pub(super) fn predict_reached(
        &mut self,
        stage: &Stage,
        locator: Vec2,
        step: f32,
    ) -> (Vec2, bool) {
        let target = self.next_target(stage, locator);
        let position = (target.0 - self.offset.0, target.1 - self.offset.1);
        (position, within(target, locator, step))
    }

    /// GetNextTurn (0x297AF50): where the route heads after `direction`, or (0, 0) at its end.
    pub(super) fn next_turn(&self, stage: &Stage, locator: Vec2, (x, y): Vec2) -> Vec2 {
        let grid = GridPosition::from_vector_position(locator.0, locator.1);
        if !stage.map.contains(grid) {
            return (0.0, 0.0);
        }
        let ahead = self.route(stage).checkpoints.iter().enumerate();
        let next = ahead
            .skip(self.index)
            .find(|(_, c)| matches!(c, RouteCheckpoint::Move { target, .. } if *target != grid));
        let (map, direction) = match next {
            Some((i, _)) => {
                let map = RouteMap::Checkpoint(i);
                (map, self.direction(stage, map, grid, locator))
            }
            None => {
                let map = RouteMap::Target;
                (map, heading(self.node(stage, map, grid), grid))
            }
        };
        // SimilarDirection (0x2BFF590).
        if x * direction.0 + y * direction.1 > 0.9 {
            self.turn_after(stage, map, grid)
        } else {
            direction
        }
    }

    /// `_GetNextTurn` (0x2983600). The target of a MOVE map continues on the next one, as
    /// `_ReconstructNextMapInto` (0x29817FC) links them.
    fn turn_after(&self, stage: &Stage, mut map: RouteMap, mut grid: GridPosition) -> Vec2 {
        let checkpoints = &self.route(stage).checkpoints;
        loop {
            let node = self.node(stage, map, grid);
            let Some(next) = node.next else {
                return (0.0, 0.0);
            };
            if let RouteMap::Checkpoint(i) = map {
                if matches!(checkpoints[i], RouteCheckpoint::Move { target, .. } if target == next)
                {
                    let later = checkpoints[i + 1..]
                        .iter()
                        .position(|c| matches!(c, RouteCheckpoint::Move { .. }));
                    map = later.map_or(RouteMap::Target, |n| RouteMap::Checkpoint(i + 1 + n));
                }
            }
            let (x, y) = heading(node, grid);
            let turn = heading(self.node(stage, map, next), next);
            let (dx, dy) = (turn.0 - x, turn.1 - y);
            if dx * dx + dy * dy >= 1e-10 {
                return turn;
            }
            grid = next;
        }
    }

    fn next_target(&mut self, stage: &Stage, locator: Vec2) -> Vec2 {
        let grid = GridPosition::from_vector_position(locator.0, locator.1);
        if !stage.map.contains(grid) {
            // SB3: prediction needs a point, whereas direction returns the correction itself.
            let (dx, dy) = stage.map.go_back(grid);
            return (locator.0 + dx, locator.1 + dy);
        }
        if let Some(center) = self.stable_target(stage, grid, locator) {
            return center;
        }
        let route = self.route(stage);
        for checkpoint in &route.checkpoints[self.index..] {
            if let RouteCheckpoint::Move { target, .. } = checkpoint {
                return target.center();
            }
        }
        route.end.center()
    }

    pub(super) fn next_direction(&mut self, stage: &Stage, locator: Vec2) -> Vec2 {
        let grid = GridPosition::from_vector_position(locator.0, locator.1);
        if !stage.map.contains(grid) {
            // SB3: the locator can be out of bounds even when the enemy is in bounds.
            return stage.map.go_back(grid);
        }
        if let Some((x, y)) = self.stable_target(stage, grid, locator) {
            return norm((x - locator.0, y - locator.1));
        }
        while let Some(checkpoint) = self.current {
            let direction = match checkpoint {
                Checkpoint::Move { next_map, .. } => self.direction(stage, next_map, grid, locator),
                Checkpoint::WaitForSeconds { .. } => (0.0, 0.0),
            };
            if !self.reached(stage, checkpoint, locator, grid) {
                return direction;
            }
            // SB4: movement can consume multiple already-reached checkpoints before CursorTick.
            self.advance(stage);
        }
        self.direction(stage, RouteMap::Target, grid, locator)
    }

    fn direction(&self, stage: &Stage, map: RouteMap, grid: GridPosition, locator: Vec2) -> Vec2 {
        let node = self.node(stage, map, grid);
        if node.distance < 0 {
            return (0.0, 0.0);
        }
        let (x, y) = safe_next(node, grid).center();
        norm((x - locator.0, y - locator.1))
    }
}
