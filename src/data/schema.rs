use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct StageTable {
    pub(super) stages: BTreeMap<String, StageRow>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StageRow {
    pub(super) level_id: Option<String>,
    pub(super) stage_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Options {
    pub(crate) character_limit: usize,
    pub(crate) initial_cost: usize,
    pub(crate) max_cost: usize,
    pub(crate) max_life_point: i32,
    pub(crate) cost_increase_time: f64,
    pub(crate) move_multiplier: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stage {
    pub(crate) options: Options,
    pub(crate) map_data: Board,
    pub(crate) routes: Vec<Route>,
    pub(crate) waves: Vec<Wave>,
    pub(crate) enemy_db_refs: Vec<Reference>,
}
#[derive(Deserialize)]
pub(crate) struct Board {
    pub(crate) tiles: Vec<Tile>,
    pub(crate) map: Vec<Vec<usize>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub tile_key: String,
    pub height_type: u32,
    pub passable_mask: u32,
    pub buildable_type: u32,
}
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Point {
    pub(crate) row: i32,
    pub(crate) col: i32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Route {
    #[serde(default)]
    pub(crate) motion_mode: u32,
    pub(crate) start_position: Point,
    pub(crate) end_position: Point,
    pub(crate) checkpoints: Option<Vec<Checkpoint>>,
}
#[derive(Deserialize)]
pub(crate) struct Checkpoint {
    pub(crate) r#type: u32,
    pub(crate) position: Point,
    pub(crate) time: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Wave {
    #[serde(default)]
    pub(crate) post_delay: f64,
    pub(crate) pre_delay: f64,
    pub(crate) max_time_waiting_for_next_wave: Option<f32>,
    pub(crate) fragments: Vec<Fragment>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Fragment {
    pub(crate) pre_delay: f64,
    pub(crate) actions: Vec<Action>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Action {
    pub(crate) action_type: u32,
    pub(crate) key: String,
    pub(crate) count: usize,
    pub(crate) pre_delay: f64,
    pub(crate) interval: f64,
    pub(crate) route_index: usize,
    #[serde(default)]
    pub(crate) auto_preview_route: bool,
    #[serde(default)]
    pub(crate) auto_display_enemy_info: bool,
    // Supported executors release blockFragment at dispatch (0x289DDA8).
    #[serde(rename = "blockFragment")]
    _block_fragment: bool,
    pub(crate) managed_by_scheduler: Option<bool>,
    #[serde(default)]
    pub(crate) dont_block_wave: bool,
    #[serde(default)]
    pub(crate) not_count_in_total: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reference {
    pub(crate) id: String,
    pub(crate) level: usize,
    pub(crate) overwritten_data: Option<Data>,
}
#[derive(Deserialize)]
pub(crate) struct Database {
    pub(crate) enemies: Vec<Entry>,
}
#[derive(Deserialize)]
pub(crate) struct Entry {
    pub(crate) key: String,
    pub(crate) value: Vec<Level>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Level {
    pub(crate) level: usize,
    pub(crate) enemy_data: Data,
}
#[derive(Deserialize)]
pub(crate) struct Data {
    #[serde(rename = "notCountInTotal")]
    pub(crate) not_count_in_total: Option<Field<bool>>,
    #[serde(rename = "lifePointReduce")]
    pub(crate) life_point_reduce: Option<Field<i32>>,
    pub(crate) attributes: Attributes,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Attributes {
    pub(crate) max_hp: Field<i32>,
    pub(crate) def: Field<i32>,
    pub(crate) move_speed: Field<f64>,
}
#[derive(Deserialize)]
pub(crate) struct Field<T> {
    pub(crate) m_defined: bool,
    pub(crate) m_value: T,
}
