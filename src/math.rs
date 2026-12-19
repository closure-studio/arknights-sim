pub(crate) fn nearest(value: f64) -> f64 {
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
