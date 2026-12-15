//! Base block count in character attribute keyframes. Runtime links are pending.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocking {
    pub block_cnt: i32,
}
