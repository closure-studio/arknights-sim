//! Who stands on a tile, and from where a unit can be hit (chapters 20 and 21 of P5_BATTLE_FRAMEWORK.md).
use super::super::BattleController;
use super::{SelectorRef, turned_up};
use crate::engine::InstanceId;
use crate::stage::{GridPosition, Tile};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// Tile.m_enemies of each tile, in the order in which they came (2998D5C).
#[derive(Clone, Default)]
pub(crate) struct OnTiles(BTreeMap<(i32, i32), Vec<InstanceId>>);

impl OnTiles {
    /// AddEnemy 2998D5C and RemoveEnemy 2998E68.
    fn add(&mut self, tile: GridPosition, id: InstanceId) {
        let enemies = self.0.entry((tile.row, tile.col)).or_default();
        if !enemies.contains(&id) {
            enemies.push(id);
        }
    }
    fn remove(&mut self, tile: GridPosition, id: InstanceId) {
        if let Some(enemies) = self.0.get_mut(&(tile.row, tile.col)) {
            enemies.retain(|&other| other != id);
        }
    }
}

/// A kind of filter for tiles, by its number in TileSelector.FilterType.
pub(crate) struct TileFilter {
    pub number: i32,
    /// _DoFilter 2B2E59C.
    pub shorten: fn(&mut BattleController, &SelectorRef, &mut Vec<GridPosition>),
}
impl Debug for TileFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TileFilter {}", self.number)
    }
}

/// Who limits from where a unit can be hit (IHitRangeProvider). It is registered on that unit by its name.
pub(crate) trait HitRangeProvider: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// IsInHitRange for one who hits `id` from the tile `from`.
    fn reaches(&self, battle: &BattleController, id: InstanceId, from: GridPosition) -> bool;
}

/// Unit.RangeIdHitRangeProvider 2BD3A90: only from the tiles of this range of the unit.
#[derive(Debug)]
struct RangeIdHitRange(Arc<str>);

impl HitRangeProvider for RangeIdHitRange {
    fn reaches(&self, battle: &BattleController, id: InstanceId, from: GridPosition) -> bool {
        let game = battle.game().expect("units exist only in a game");
        let Some(range) = game.run.ranges.get(&*self.0) else {
            return true;
        };
        let own = battle.root_tile(id);
        let (col, row) = ((from.col - own.col) as f32, (from.row - own.row) as f32);
        let (col, row) = turned_up((col, row), battle.unit(id).direction);
        let tile = GridPosition {
            row: row as i32,
            col: col as i32,
        };
        range.tiles.contains(&tile)
    }
}

impl BattleController {
    /// Enemy._UpdateCurrentTile 2B7ECF0. The tile that it is on already is left alone unless by `force`, which
    /// puts it behind the others there.
    pub(crate) fn update_current_tile(&mut self, id: InstanceId, force: bool) {
        let tile = self.root_tile(id);
        let enemy = self.enemy_mut(id);
        let old = enemy.registered.replace(tile);
        if old == Some(tile) && !force {
            return;
        }
        let tiles = &mut self.running_game().on_tiles;
        if let Some(old) = old {
            tiles.remove(old, id);
        }
        tiles.add(tile, id);
    }

    /// The part of Enemy.OnFinish that takes it off its tile (2B8D084, 2B8D134).
    pub(crate) fn leave_tile(&mut self, id: InstanceId) {
        if let Some(old) = self.enemy_mut(id).registered.take() {
            self.running_game().on_tiles.remove(old, id);
        }
    }

    /// The enemies on a tile as they came, and then the operator on it (2AA25B4).
    pub(crate) fn units_on(&self, tile: GridPosition) -> Vec<InstanceId> {
        let game = self.game().expect("units exist only in a game");
        let enemies = game.on_tiles.0.get(&(tile.row, tile.col));
        let mut units = enemies.cloned().unwrap_or_default();
        units.extend(self.bottom(tile));
        units
    }

    /// The tile at a place of the map.
    pub(crate) fn tile(&self, at: GridPosition) -> &Tile {
        let game = self.game().expect("units exist only in a game");
        game.tile_edits
            .get(&(at.row, at.col))
            .unwrap_or_else(|| game.stage().map.tile(at))
    }

    /// Map.CheckGridValid.
    pub(crate) fn on_map(&self, tile: GridPosition) -> bool {
        let game = self.game().expect("units exist only in a game");
        game.stage().map.contains(tile)
    }

    /// HitRangeManager.Register 27C4DA8. One of a name that is there already is refused.
    pub(in crate::engine::battle) fn register_hit_range(
        &mut self,
        id: InstanceId,
        range: Arc<str>,
    ) {
        let provider = Arc::new(RangeIdHitRange(range.clone()));
        let unit = self.unit_mut(id);
        if unit.hit_ranges.iter().all(|(name, _)| *name != range) {
            unit.hit_ranges.push((range, provider));
        }
    }

    /// HitRangeManager.IsInHitRange 27C9560: everyone who limits it must agree.
    pub(crate) fn in_hit_range(&self, id: InstanceId, from: GridPosition) -> bool {
        let limits = &self.unit(id).hit_ranges;
        limits
            .iter()
            .all(|(_, limit)| limit.reaches(self, id, from))
            && self.in_tile_hit_range(id, from)
    }
    pub(crate) fn in_tile_hit_range(&self, id: InstanceId, from: GridPosition) -> bool {
        self.is_enemy(id)
            || self.hit_range_id(id).is_none()
            || self.character(id).hit_tiles.contains(&from)
    }
}
