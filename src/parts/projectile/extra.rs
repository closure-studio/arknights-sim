//! Per-card lines of passable tiles (2A7F458, 2A7F978).
#[derive(Clone, Default)]
pub(crate) struct Tiles {
    pub lines: [Vec<crate::stage::GridPosition>; 2],
    #[cfg(test)]
    pub current: Option<crate::engine::ObjectPtr>,
}
