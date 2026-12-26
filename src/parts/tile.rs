//! Readers of the extra build conditions serialized on the character, not on the map.
use crate::entity::card::TileCondition;
use serde_json::Value;

type Reader = fn(&Value) -> Option<TileCondition>;
pub(crate) const BUILD_CONDITIONS: &[(&str, Reader)] = &[("FilterByTileOption", tile_option)];

fn mask(value: &Value, names: &[(&str, i32)]) -> Option<i32> {
    if let Some(n) = value.as_i64() {
        return i32::try_from(n).ok();
    }
    value.as_str()?.split(',').try_fold(0, |bits, part| {
        let name = part.trim();
        let v = if name == "NONE" {
            0
        } else {
            names.iter().find(|r| r.0 == name)?.1
        };
        Some(bits | v)
    })
}
/// FilterByTileOption 2BF3160–31DC asks for every bit, unlike the ordinary type intersection.
fn tile_option(v: &Value) -> Option<TileCondition> {
    let read = |flag: &str, field: &str, names: &[(&str, i32)]| -> Option<Option<i32>> {
        if !v[flag].as_bool()? {
            return Some(None);
        }
        mask(&v[field], names).map(Some)
    };
    Some(TileCondition {
        buildable: read(
            "_checkBuildableType",
            "_buildableType",
            &[("MELEE", 1), ("RANGED", 2), ("ALL", 3)],
        )?,
        passable: read(
            "_checkPassableMask",
            "_passableMask",
            &[("WALK_ONLY", 1), ("FLY_ONLY", 2), ("ALL", 3)],
        )?,
        advanced: read(
            "_checkBuildableMask",
            "_advancedBuildableMask",
            &[
                ("DEFAULT", 1),
                ("DEEP_SEA", 2),
                ("TIDE_SEA", 4),
                ("NIGHT", 8),
                ("HIDE", 16),
                ("WOODRD_HOLE", 32),
                ("RIDGE_FIELD", 64),
                ("ENEMY_FTPRG", 128),
                ("RED_FOG", 256),
                ("ACT47SIDE_DURING_BALLOON_FLOAT", 512),
                ("ACT47SIDE_BANNED", 1024),
            ],
        )?,
        excluded: read(
            "_excludeTileTypes",
            "_excludeTileTypesMask",
            &[
                ("DEFAULT", 1),
                ("HOLE", 2),
                ("END", 4),
                ("START", 8),
                ("FAKE_HIGHLAND", 16),
                ("RESPAWN_ABNORMAL", 32),
            ],
        )?
        .unwrap_or(0),
    })
}
