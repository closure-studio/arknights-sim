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
    pub(in crate::engine::battle) fn add(&mut self, tile: GridPosition, id: InstanceId) {
        let enemies = self.0.entry((tile.row, tile.col)).or_default();
        if !enemies.contains(&id) {
            enemies.push(id);
        }
    }
    pub(in crate::engine::battle) fn remove(&mut self, tile: GridPosition, id: InstanceId) {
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
    /// Tile.enemies, as they came.
    pub(crate) fn enemies_on(&self, tile: GridPosition) -> &[InstanceId] {
        let game = self.game().expect("units exist only in a game");
        let enemies = game.on_tiles.0.get(&(tile.row, tile.col));
        enemies.map_or(&[], Vec::as_slice)
    }

    /// The enemies on a tile, and then the operator on it (2AA25B4).
    pub(crate) fn units_on(&self, tile: GridPosition) -> Vec<InstanceId> {
        let mut units = self.enemies_on(tile).to_vec();
        let mut operators = self
            .units()
            .map(|(id, _)| id)
            .filter(|&id| !self.is_enemy(id));
        units.extend(operators.find(|&id| self.character(id).tile == tile));
        units
    }

    /// The tile at a place of the map.
    pub(crate) fn tile(&self, at: GridPosition) -> &Tile {
        let game = self.game().expect("units exist only in a game");
        game.stage().map.tile(at)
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
    }
}
