use crate::math::{Vec2, norm, within};
use crate::stage::route::{Checkpoint, Route};
use crate::stage::{GridPosition, RouteMap, RouteNode, Stage};

const STABLY: f32 = 0.25;

#[derive(Clone)]
pub(super) struct DirectionCursor {
    pub(super) index: usize,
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

impl DirectionCursor {
    pub(super) fn new(
        stage: &Stage,
        route_index: usize,
        position: Vec2,
        spawn_offset: Vec2,
        stably: bool,
    ) -> Self {
        let mut cursor = Self {
            index: 0,
            route_index,
            // Cancel the original jitter, not the rounded displacement.
            offset: (-spawn_offset.0, -spawn_offset.1),
            next_grid: GridPosition::from_vector_position(position.0, position.1),
        };
        if stably {
            // With no checkpoints, the cursor has already followed the target map once at birth.
            let (x, y) = cursor.locator(position);
            cursor.next_grid = cursor.next_grid(stage, GridPosition::from_vector_position(x, y));
        }
        cursor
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

    fn node(&self, stage: &Stage, map: RouteMap, grid: GridPosition) -> RouteNode {
        let Some(node) = stage.route_node(self.route_index, map, grid) else {
            unreachable!(
                "target and MOVE maps cover every in-map cell, including the spawn locator (in-map start and spawnRandomRange x and y in [0, 0.5])"
            )
        };
        node
    }

    fn next_grid(&self, stage: &Stage, grid: GridPosition) -> GridPosition {
        // Only routes without checkpoints visit every node stably.
        safe_next(self.node(stage, RouteMap::Target, grid), grid)
    }

    fn stable_target(&mut self, stage: &Stage, grid: GridPosition, locator: Vec2) -> Option<Vec2> {
        let route = self.route(stage);
        if !route.checkpoints.is_empty() {
            return None;
        }
        if grid != self.next_grid {
            self.next_grid = self.next_grid(stage, grid);
        }
        if stage.map.passable(self.next_grid, route.mode) {
            let center = self.next_grid.center();
            if !within(locator, center, STABLY) {
                return Some(center);
            }
            self.next_grid = self.next_grid(stage, self.next_grid);
        }
        None
    }

    pub(super) fn next_direction(&mut self, stage: &Stage, locator: Vec2) -> Vec2 {
        let grid = GridPosition::from_vector_position(locator.0, locator.1);
        if !stage.map.contains(grid) {
            return stage.map.go_back(grid);
        }
        if let Some((x, y)) = self.stable_target(stage, grid, locator) {
            return norm((x - locator.0, y - locator.1));
        }
        let map = match self.route(stage).checkpoints.get(self.index) {
            Some(Checkpoint::Move { .. }) => RouteMap::Checkpoint(self.index),
            Some(Checkpoint::WaitForSeconds { .. }) => return (0.0, 0.0),
            None => RouteMap::Target,
        };
        let node = self.node(stage, map, grid);
        if node.distance < 0 {
            return (0.0, 0.0);
        }
        let (x, y) = safe_next(node, grid).center();
        norm((x - locator.0, y - locator.1))
    }
}
