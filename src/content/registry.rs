use super::{
    devices,
    operators::{PROFILES, Profile},
};
use crate::{Operator, Result};
/// Only return metadata for explicitly registered operator IDs.
pub fn operator(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}
#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Operator,
    Summon,
    Device,
    Enemy,
}
pub fn kind(id: &str) -> Option<Kind> {
    if id.starts_with(devices::PREFIX) {
        return Some(Kind::Device);
    }
    match id.split_once('_')?.0 {
        "char" => Some(Kind::Operator),
        "token" => Some(Kind::Summon),
        "enemy" => Some(Kind::Enemy),
        _ => None,
    }
}
use std::collections::BTreeSet;
pub(crate) fn validate(squad: &[Operator]) -> Result<()> {
    let mut ids = BTreeSet::new();
    for op in squad {
        if op.id.is_empty()
            || !ids.insert(&op.id)
            || op.attack <= 0
            || !op.range.is_finite()
            || op.range < 0.0
            || op.interval == 0
            || op.crit_bps > 10000
        {
            return Err(format!("invalid operator {}", op.id).into());
        }
    }
    Ok(())
}
