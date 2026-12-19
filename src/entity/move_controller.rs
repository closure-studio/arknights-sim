#[derive(Clone)]
pub(super) struct MoveController {
    _velocity: (f32, f32),
    _obstacle: (f32, f32),
    _obstacle_tick: u32,
    pub(super) foot_offset: (f32, f32),
}

impl MoveController {
    pub(super) fn start(p: (f32, f32), d: (f32, f32), o: (f32, f32)) -> Self {
        // Fitted map → world → map round trip. Cancelling the anchor changes the bits.
        let offset = |p: f32, d: f32, o: f32| ((p + d) + o) - o - p;
        Self {
            _velocity: (0.0, 0.0),
            _obstacle: (0.0, 0.0),
            _obstacle_tick: 0,
            foot_offset: (offset(p.0, d.0, o.0), offset(p.1, d.1, o.1)),
        }
    }
}
