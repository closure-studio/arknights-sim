use crate::stage::GridPosition;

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
        route_index: usize,
        position: (f32, f32),
        spawn_offset: (f32, f32),
        stably: bool,
    ) -> Self {
        Self {
            index: 0,
            _route_index: route_index,
            // The locator cancels the original jitter, not the rounded displacement.
            _offset: (-spawn_offset.0, -spawn_offset.1),
            _next_grid: GridPosition::from_vector_position(position.0, position.1),
            _stably: stably,
        }
    }
}
