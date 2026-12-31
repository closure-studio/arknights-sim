//! The classes of tiles, and the extra build conditions, which are serialized on the character and not on the map.
use crate::engine::{BattleController, InstanceId};
use crate::stage::GridPosition;
use crate::stage::map::{MotionMode, TileMap};
use crate::stage::squad::CharacterData;
use serde_json::Value;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// Tile.AddListener / AddBuildableChecker (29963BC, 29968F0). Identity is per registration owner.
pub(crate) trait TileHandler: Send + Sync + UnwindSafe + RefUnwindSafe {
    fn changed(&self, _: &mut BattleController, _: GridPosition, _: InstanceId, _: bool) {}
    fn crossing(&self, _: &mut BattleController, _: GridPosition, _: InstanceId, _: bool) {}
    fn carry(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: GridPosition,
        _: &mut crate::math::Vec2,
    ) {
    }
    fn allows(
        &self,
        _: &BattleController,
        _: GridPosition,
        _: Option<(crate::engine::PlayerSide, usize)>,
    ) -> bool {
        true
    }
}
pub(crate) type Handler = Arc<dyn TileHandler>;

/// What a class of tiles does otherwise than Tile.
pub(crate) trait TileClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn is_hole(&self) -> bool {
        false
    }
    // Slot 21 (298EC14, 2990CB4), unlike the HoleTile type check at 335AF80.
    fn hole_like(&self, _: &BattleController, _: GridPosition) -> bool {
        self.is_hole()
    }
    fn is_fixed_dynamic(&self) -> bool {
        false
    }
    fn init(&self, _: &mut BattleController, _: GridPosition) {}
    fn preprocess(&self, _: &mut crate::stage::Tile) {}
    fn before_locate(&self, _: &mut BattleController, _: GridPosition, _: InstanceId, _: bool) {}
    fn exclude_from_reset(
        &self,
        _: &mut BattleController,
        _: GridPosition,
        _: InstanceId,
        _: bool,
    ) {
    }
    fn crossing(&self, _: &mut BattleController, _: GridPosition, _: InstanceId, _: bool) {}
    fn triggerable(&self, _: &BattleController, _: GridPosition, _: i32) -> bool {
        false
    }
    fn trigger(&self, _: &mut BattleController, _: GridPosition, _: i32) {}
    /// GravityButtonTile also releases a vacant button when the scheduled poll fails.
    fn idle_trigger(&self, _: &mut BattleController, _: GridPosition) {}
    fn start(&self, _: &mut BattleController, _: GridPosition) {}
    fn end(&self, _: &mut BattleController, _: GridPosition) {}
    fn initial_mode(&self, t: &crate::stage::Tile, _: usize) -> usize {
        // DynamicBuffTile.Init 298ADD4 overwrites the prefab index even without a level blackboard.
        t.board.int("dynamic").unwrap_or(0) as usize
    }
    fn ticking(&self) -> bool {
        false
    }
    fn tick(&self, _: &mut BattleController, _: GridPosition, _: crate::engine::Fp) {}
    fn accepts_switch(&self, _: &BattleController, _: GridPosition, _: InstanceId) -> bool {
        true
    }
    fn switched(&self, _: &mut BattleController, _: GridPosition, _: usize) {}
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

/// NightMapController.Init 27EC304: only the live mask changes, not RestoreOptions.
#[derive(Debug)]
pub(crate) struct Night;
#[derive(Clone)]
struct Marks(i32);
impl TileClass for Night {
    fn init(&self, b: &mut BattleController, g: GridPosition) {
        let mut tile = b.tile(g).clone();
        tile.conditions = 8;
        b.try_tile(g, tile, false);
        b.cell_state(g).add(Marks(1));
    }
}
impl Night {
    /// 27EC4AC–648: only crossing zero changes the mask and starts the opposite count.
    pub(crate) fn rewrite(b: &mut BattleController, g: GridPosition, mask: i32) {
        let overlap = b.tile(g).conditions & mask > 0;
        let Some(Marks(count)) = b.cell_state(g).find_mut() else {
            return;
        };
        *count += if overlap { 1 } else { -1 };
        if *count <= 0 {
            let mut tile = b.tile(g).clone();
            tile.conditions = mask;
            b.try_tile(g, tile, false);
            b.cell_state(g).get_mut::<Marks>().0 = 1;
        }
    }
}

#[derive(Debug)]
pub(crate) struct Plain;
impl TileClass for Plain {}

/// HoleTile (cs 578733): whoever walks falls.
#[derive(Debug)]
struct Hole;
impl TileClass for Hole {
    fn is_hole(&self) -> bool {
        true
    }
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

pub(crate) use live::Fire;
pub(crate) mod ice;
pub(crate) mod live;
pub(crate) mod trigger;
#[cfg(test)]
mod w2_r3;
pub(crate) use live::{BEHAVIOURS, EXTRA, New, TILES};

pub(crate) type Condition = Arc<dyn BuildCondition>;
pub(crate) trait BuildCondition:
    std::any::Any + Debug + Send + Sync + UnwindSafe + RefUnwindSafe
{
    fn allows(
        &self,
        b: &BattleController,
        d: &CharacterData,
        at: GridPosition,
        direction: u8,
        manual: bool,
    ) -> bool;
}
#[derive(Debug)]
pub(crate) struct Options {
    buildable: Option<i32>,
    pub passable: Option<i32>,
    advanced: Option<i32>,
    excluded: i32,
}
impl BuildCondition for Options {
    fn allows(
        &self,
        b: &BattleController,
        _: &CharacterData,
        at: GridPosition,
        _: u8,
        _: bool,
    ) -> bool {
        let t = b.tile(at);
        t.kinds & self.excluded <= 0
            && self.buildable.is_none_or(|v| v & !t.buildable == 0)
            && self
                .passable
                .is_none_or(|v| v & !i32::from(t.passable) == 0)
            && self.advanced.is_none_or(|v| v & !t.conditions == 0)
    }
}
#[derive(Debug)]
struct NoEnemies(Vec<String>);
impl BuildCondition for NoEnemies {
    fn allows(
        &self,
        b: &BattleController,
        _: &CharacterData,
        at: GridPosition,
        _: u8,
        _: bool,
    ) -> bool {
        !b.enemies_on(at)
            .iter()
            .any(|&id| self.0.iter().any(|key| key == b.enemy(id).prefab_key()))
    }
}
#[derive(Debug)]
struct Board(String, String);
impl BuildCondition for Board {
    fn allows(
        &self,
        b: &BattleController,
        _: &CharacterData,
        at: GridPosition,
        _: u8,
        _: bool,
    ) -> bool {
        b.tile_board(at)
            .and_then(|v| v.text(&self.0))
            .is_some_and(|s| !s.is_empty() && s == self.1)
    }
}
#[derive(Debug)]
struct Overlap {
    exclude_host: bool,
    excluded: Vec<String>,
}
fn buff(b: &BattleController, id: InstanceId, key: &str) -> bool {
    b.enabled_buffs(id, key, crate::engine::By::Anyone)
        .next()
        .is_some()
}
impl BuildCondition for Overlap {
    fn allows(
        &self,
        b: &BattleController,
        d: &CharacterData,
        at: GridPosition,
        _: u8,
        _: bool,
    ) -> bool {
        b.bottom(at).is_some_and(|id| {
            !b.character_data(id).is_token()
                && (!self.exclude_host || b.character(id).card_uid != d.linked)
                && !self.excluded.iter().any(|k| buff(b, id, k))
        })
    }
}
#[derive(Debug)]
struct Adjacent(String, i32);
impl BuildCondition for Adjacent {
    fn allows(
        &self,
        b: &BattleController,
        _: &CharacterData,
        at: GridPosition,
        direction: u8,
        _: bool,
    ) -> bool {
        b.game().unwrap().run.ranges.contains_key(&self.0)
            && b.footprint(&self.0, at, direction)
                .into_iter()
                .any(|g| b.on_map(g) && self.1 & !b.tile(g).conditions == 0)
    }
}
#[derive(Debug)]
pub(super) struct Water;
impl BuildCondition for Water {
    fn allows(
        &self,
        b: &BattleController,
        _: &CharacterData,
        at: GridPosition,
        _: u8,
        manual: bool,
    ) -> bool {
        b.bottom(at)
            .is_some_and(|id| buff(b, id, "mlyss_wtrman_s_begin"))
            == manual
    }
}
#[derive(Debug)]
pub(super) struct LinkedToken;
impl BuildCondition for LinkedToken {
    fn allows(
        &self,
        b: &BattleController,
        d: &CharacterData,
        at: GridPosition,
        _: u8,
        _: bool,
    ) -> bool {
        b.bottom(at).is_none_or(|id| {
            b.character(id).card_uid == d.linked
                && !b.occupants(at).any(|x| b.character_data(x).is_token())
        })
    }
}
pub(super) type Reader = fn(&Value) -> Option<Condition>;
pub(crate) use super::registry::BUILD_CONDITIONS;
pub(super) fn no_enemies(v: &Value) -> Option<Condition> {
    Some(Arc::new(NoEnemies(strings(
        v,
        "_checkNotContainsId",
        "_enemyIds",
    )?)))
}
pub(super) fn board(v: &Value) -> Option<Condition> {
    Some(Arc::new(Board(
        v["_blackboardKey"].as_str()?.into(),
        v["_value"].as_str()?.into(),
    )))
}
pub(super) fn overlap(v: &Value) -> Option<Condition> {
    Some(Arc::new(Overlap {
        exclude_host: v["_checkOverlapHost"].as_bool()?,
        excluded: strings(v, "_checkExcludeBuffKey", "_excludeBuffKeys")?,
    }))
}
pub(super) fn adjacent(v: &Value) -> Option<Condition> {
    Some(Arc::new(Adjacent(
        v["_rangeId"].as_str()?.into(),
        mask(&v["_mask"], ADVANCED)?,
    )))
}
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
pub(crate) const ADVANCED: &[(&str, i32)] = &[
    ("NONE", 0),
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
pub(super) fn tile_option(v: &Value) -> Option<Condition> {
    let read = |flag: &str, field: &str, names: &[(&str, i32)]| -> Option<Option<i32>> {
        if !v[flag].as_bool()? {
            return Some(None);
        }
        mask(&v[field], names).map(Some)
    };
    Some(Arc::new(Options {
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
    }))
}
