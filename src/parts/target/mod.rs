//! Whom an effect can reach.
use crate::engine::{RangeRow, RangeTable, turned_up};
use crate::stage::GridPosition;
use serde_json::Value;

pub(crate) mod options;
pub(crate) mod range;
pub(super) mod selector;
pub(super) mod sort;
pub(crate) mod tile;
pub(super) mod trigger;
pub(super) mod validator;

/// The rows of range_table.json with grids that can be read. A row gives them for the direction it names.
pub(crate) fn ranges(table: &Value) -> RangeTable {
    let row = |row: &Value| {
        let direction = row["direction"].as_u64().filter(|&d| d < 4)? as u8;
        let grids = row["grids"].as_array().filter(|grids| !grids.is_empty())?;
        let tile = |g: &Value| {
            let at = (g["col"].as_i64()? as f32, g["row"].as_i64()? as f32);
            let (col, row) = turned_up(at, direction);
            Some(GridPosition {
                row: row as i32,
                col: col as i32,
            })
        };
        let tiles = grids.iter().map(tile).collect::<Option<_>>()?;
        Some(RangeRow::new(tiles))
    };
    let rows = table.as_object().into_iter().flatten();
    rows.filter_map(|(id, value)| Some((id.clone(), row(value)?)))
        .collect()
}
