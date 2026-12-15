pub const FPS: usize = 30;
pub fn ticks(seconds: f64) -> usize {
    (seconds * FPS as f64).round_ties_even() as usize
}
