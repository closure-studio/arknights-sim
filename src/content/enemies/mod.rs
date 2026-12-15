/// Enemy attributes after applying level and stage overrides.
#[derive(Clone, Copy)]
pub(crate) struct Stats {
    pub not_count_in_total: bool,
    pub life_point_reduce: i32,
    pub hp: i32,
    pub defense: i32,
    pub speed: f64,
}
