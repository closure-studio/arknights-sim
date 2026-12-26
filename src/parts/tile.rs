//! The classes of tiles, and the extra build conditions, which are serialized on the character and not on the map.
use crate::engine::{BattleController, InstanceId};
use crate::entity::card::TileCondition;
use crate::stage::GridPosition;
use crate::stage::map::{MotionMode, TileMap};
use serde_json::Value;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// What a class of tiles does otherwise than Tile.
pub(crate) trait TileClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// moveCost 2991114, with overrideObstacleLikeMoveCost of its options.
    fn move_cost(&self, obstacle: bool) -> i32 {
        if obstacle { TileMap::OBSTACLE } else { 1 }
    }
    /// additionalFriction: what it adds to the friction factor of an enemy that has come onto it.
    fn friction(&self) -> f32 {
        0.
    }
    /// OnEnemyLeave of the one at `at`, which does not have the enemy any more.
    fn left(&self, _: &mut BattleController, _at: GridPosition, _enemy: InstanceId) {}
    /// OnEnemyEnter 2988020 of the one at `at`, which has the enemy already.
    fn entered(&self, _: &mut BattleController, _at: GridPosition, _enemy: InstanceId) {}
    /// OnEnemyMotionModeChanged 2991010 of an enemy on it.
    fn motion_changed(&self, _: &mut BattleController, _at: GridPosition, _enemy: InstanceId) {}
}

#[derive(Debug)]
pub(crate) struct Plain;
impl TileClass for Plain {}

/// HoleTile (cs 578733): whoever walks falls.
#[derive(Debug)]
struct Hole;
impl TileClass for Hole {
    /// 2990C48.
    fn move_cost(&self, _: bool) -> i32 {
        1_000_000
    }
    /// 2990D84.
    fn entered(&self, battle: &mut BattleController, at: GridPosition, enemy: InstanceId) {
        battle.fall_down(enemy, at, MotionMode::Walk);
    }
    /// 2990E88.
    fn motion_changed(&self, battle: &mut BattleController, at: GridPosition, enemy: InstanceId) {
        if battle.enemies_on(at).contains(&enemy) {
            battle.fall_down(enemy, at, MotionMode::Walk);
        }
    }
}

type New = fn() -> Arc<dyn TileClass>;
/// One line for each class. A tile of any other cannot be loaded.
pub(crate) const TILES: &[(&str, New)] = &[
    ("Torappu.Battle.Tile", || Arc::new(Plain)),
    ("Torappu.Battle.HoleTile", || Arc::new(Hole)),
];

type Reader = fn(&Value) -> Option<TileCondition>;
pub(crate) const BUILD_CONDITIONS: &[(&str, Reader)] = &[
    ("FilterByTileOption", tile_option),
    ("FilterByTileEnemy", |v| {
        Some(TileCondition::NoEnemies(strings(
            v,
            "_checkNotContainsId",
            "_enemyIds",
        )?))
    }),
    ("FilterByTileBlackboard", |v| {
        Some(TileCondition::Blackboard(
            v["_blackboardKey"].as_str()?.into(),
            v["_value"].as_str()?.into(),
        ))
    }),
    ("OverlapCharacterCondition", |v| {
        Some(TileCondition::Overlap {
            exclude_host: v["_checkOverlapHost"].as_bool()?,
            excluded: strings(v, "_checkExcludeBuffKey", "_excludeBuffKeys")?,
        })
    }),
    ("CloseToAdvancedMaskTile", |v| {
        Some(TileCondition::Adjacent(
            v["_rangeId"].as_str()?.into(),
            mask(&v["_mask"], ADVANCED)?,
        ))
    }),
    ("MlyssWtrmanCondition", |_| Some(TileCondition::Water)),
    ("Kalts2TokenBuildCondition", |_| {
        Some(TileCondition::LinkedToken)
    }),
];
fn strings(v: &Value, check: &str, key: &str) -> Option<Vec<String>> {
    if !v[check].as_bool()? {
        return Some(Vec::new());
    }
    v[key]
        .as_array()?
        .iter()
        .map(|s| Some(s.as_str()?.to_owned()))
        .collect()
}
const ADVANCED: &[(&str, i32)] = &[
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
];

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
    Some(TileCondition::Options {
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
        advanced: read("_checkBuildableMask", "_advancedBuildableMask", ADVANCED)?,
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
