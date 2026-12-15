use crate::Operator;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Deploy {
    pub slot: usize,
    pub row: usize,
    pub col: usize,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub frame: usize,
    pub deploy: Deploy,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Replay {
    pub seed: u64,
    pub squad: Vec<Operator>,
    pub timeline: Vec<Order>,
}
