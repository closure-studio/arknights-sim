//! Resource values in a skill level's spData.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCost {
    pub sp_type: i32,
    pub sp_cost: i32,
    pub init_sp: i32,
    pub max_charge_time: i32,
}
