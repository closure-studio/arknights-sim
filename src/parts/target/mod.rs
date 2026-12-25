//! Whom an effect can reach.
use crate::entity::Reach;
use serde_json::Value;

pub(crate) mod options;
pub(super) mod sort;

/// The range `id` of the table `ranges`, if it has one with grids.
pub(crate) fn tiles(ranges: &Value, id: &str) -> Option<Reach> {
    let grids = ranges[id]["grids"].as_array();
    let grids = grids.filter(|grids| !grids.is_empty())?.iter();
    let tile = |g: &Value| Some((g["col"].as_i64()? as f32, g["row"].as_i64()? as f32));
    Some(Reach::Tiles(grids.map(tile).collect::<Option<_>>()?))
}
