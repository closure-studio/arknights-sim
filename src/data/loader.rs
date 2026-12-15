use super::schema::{Database, Stage, StageTable};
use crate::{Result, Scenario, simulation::clock::ticks};
use std::{error::Error, fmt};

struct StageTableError(Box<dyn Error + Send + Sync>);

impl fmt::Display for StageTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "stage_table.json: {}", self.0)
    }
}

impl fmt::Debug for StageTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Error for StageTableError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.0.as_ref())
    }
}

fn asset_key(id: &str) -> String {
    let mut key = id.replace('\\', "/");
    key.make_ascii_lowercase();
    if key.ends_with(".json") {
        key.truncate(key.len() - ".json".len());
    }
    key
}

impl StageTable {
    fn resolve_campaign(stage_table: &[u8], level_id: &str) -> Result<bool> {
        let table: Self = serde_json::from_slice(stage_table)?;
        let key = asset_key(level_id);
        let mut types = table
            .stages
            .into_values()
            .filter_map(|row| (asset_key(&row.level_id?) == key).then_some(row.stage_type));
        let Some(first) = types.next() else {
            return Ok(false);
        };
        if types.any(|kind| kind != first) {
            return Err(format!(
                "conflicting stageType values for levelId {level_id}: all matching rows must agree"
            )
            .into());
        }
        Ok(first == "CAMPAIGN")
    }
}

impl Scenario {
    /// `from_stage_json` uses the stage table because level JSON alone omits the stage type.
    pub fn from_stage_json(
        level: &[u8],
        enemies: &[u8],
        stage_table: &[u8],
        level_id: &str,
    ) -> Result<Self> {
        let is_campaign =
            StageTable::resolve_campaign(stage_table, level_id).map_err(StageTableError)?;
        let mut scenario = Self::from_json(level, enemies)?;
        scenario.is_campaign = is_campaign;
        Ok(scenario)
    }

    /// Compile ordinary waves from local JSON buffers. No filesystem access.
    pub fn from_json(level: &[u8], enemies: &[u8]) -> Result<Self> {
        let stage: Stage = serde_json::from_slice(level)?;
        if stage.waves.is_empty() {
            return Err("waves must contain at least one wave".into());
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
