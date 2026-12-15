mod amiya;
mod fang;
mod kroos;
/// IDs from character_table. These carry no combat behavior.
pub struct Profile {
    pub id: &'static str,
    pub skills: &'static [&'static str],
}
pub static PROFILES: &[Profile] = &[fang::PROFILE, kroos::PROFILE, amiya::PROFILE];
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    pub id: String,
    pub cost: usize,
    pub attack: i32,
    pub range: f64,
    pub interval: usize,
    #[serde(default)]
    pub crit_bps: u16,
}
