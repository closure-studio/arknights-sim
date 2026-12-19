use crate::stage::{GridPosition, RouteMap, Stage};

#[derive(Clone)]
pub(super) struct DirectionCursor {
    pub(super) index: i32,
    _route_index: usize,
    _offset: (f32, f32),
    _next_grid: GridPosition,
    _stably: bool,
}

impl DirectionCursor {
    pub(super) fn new(
        stage: &Stage,
        route_index: usize,
        position: (f32, f32),
        spawn_offset: (f32, f32),
        stably: bool,
    ) -> Self {
        // The locator cancels the original jitter, not the rounded displacement.
        let offset = (-spawn_offset.0, -spawn_offset.1);
        let next_grid = if stably {
            // With no checkpoints, the cursor has already followed the target map once at birth.
            let grid =
                GridPosition::from_vector_position(position.0 + offset.0, position.1 + offset.1);
            let Some(node) = stage.route_node(route_index, RouteMap::Target, grid) else {
                unreachable!(
                    "Stage::load requires an in-map start, a target map and spawnRandomRange x and y in [0, 0.5] for each SPAWN"
                )
            };
            // GetSafeNextGrid (0x2983930) returns the node's own cell at the target.
            match node.next {
                Some(next) => next,
                None => grid,
            }
        } else {
            GridPosition::from_vector_position(position.0, position.1)
        };
        Self {
            index: 0,
            _route_index: route_index,
            _offset: offset,
            _next_grid: next_grid,
            _stably: stably,
        }
    }
}
