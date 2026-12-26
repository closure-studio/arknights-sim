pub(crate) type Vec2 = (f32, f32);
/// FOUR_WAYS: up, right, down and left.
pub(crate) const DIRECTIONS: [Vec2; 4] = [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)];
pub(crate) const EPS: f32 = f32::from_bits(0x3727_c5ac);

pub(crate) fn norm((x, y): Vec2) -> Vec2 {
    let length = (x * x + y * y).sqrt();
    if length > EPS {
        (x / length, y / length)
    } else {
        (0.0, 0.0)
    }
}

pub(crate) fn nds(v: Vec2) -> Vec2 {
    if v.0.abs() > EPS || v.1.abs() > EPS {
        norm(v)
    } else {
        (0.0, 0.0)
    }
}

pub(crate) fn is_zero((x, y): Vec2) -> bool {
    x.abs() <= EPS && y.abs() <= EPS
}

pub(crate) fn within(a: Vec2, b: Vec2, radius: f32) -> bool {
    let x = a.0 - b.0;
    let y = a.1 - b.1;
    x * x + y * y <= radius * radius
}

pub(crate) fn round_int(value: f32) -> i32 {
    // Native signed conversion maps positive infinity to MIN (0x26F99D4).
    if value == f32::INFINITY {
        i32::MIN
    } else {
        nearest(f64::from(value)) as i32
    }
}

fn nearest(value: f64) -> f64 {
    if value.fract().abs() == 0.5 {
        value.round_ties_even()
    } else if value >= 0.0 {
        // Unlike round_ties_even, the native non-tie path maps -0 to +0.
        (value + 0.5).floor()
    } else {
        (value - 0.5).ceil()
    }
}

pub(crate) fn store((x, y): (f32, f32)) -> (f32, f32) {
    (round4(x), round4(y))
}

/// Deterministic position rounding (Math.Round(double, 4, ToEven), RVA 0x9227424).
pub fn round4(value: f32) -> f32 {
    let v = f64::from(value);
    if v.abs() < 1e16 {
        (nearest(v * 1e4) / 1e4) as f32
    } else {
        value
    }
}
