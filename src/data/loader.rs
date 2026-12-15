use super::schema::{Database, Stage};
use crate::{Result, Scenario, simulation::clock::ticks};
impl Scenario {
    /// Compile one supported wave from local JSON buffers. No filesystem access.
    pub fn from_json(level: &[u8], enemies: &[u8]) -> Result<Self> {
        let stage: Stage = serde_json::from_slice(level)?;
        if stage.waves.len() != 1 {
            return Err(format!("expected one wave, got {}", stage.waves.len()).into());
        }
        if ticks(stage.options.cost_increase_time) == 0
            || stage.options.initial_cost > stage.options.max_cost
            || stage.options.max_life_point <= 0
        {
            return Err("invalid stage options".into());
        }
        let db: Database = serde_json::from_slice(enemies)?;
        let stats = db.resolve(&stage.enemy_db_refs)?;
        Self::compile(stage, &stats)
    }
}
