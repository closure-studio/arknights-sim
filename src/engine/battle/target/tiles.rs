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
    pub(in crate::engine::battle) fn remove(&mut self, tile: GridPosition, id: InstanceId) -> bool {
        let enemies = self.0.get_mut(&(tile.row, tile.col));
        enemies.is_some_and(|enemies| {
            let found = enemies.iter().position(|&other| other == id);
            found.map(|at| enemies.remove(at)).is_some()
        })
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
    /// IsInHitRange: whether `source`, if anybody, can hit `id` from the tile `from`.
    fn reaches(
        &self,
        battle: &BattleController,
        id: InstanceId,
        source: Option<InstanceId>,
        from: GridPosition,
    ) -> bool;
    /// IsTargetIn: whether it can choose the tile `at` itself. Those of units allow all (2BD3DA0, 2BB8AB4).
    fn chooses(&self, _: &BattleController, _: InstanceId, _at: GridPosition) -> bool {
        true
    }
}

/// Unit.RangeIdHitRangeProvider.RANGE_ID_HIT_RANGE_CHECKER_PROVIDER (2BD3A14).
const RANGE_ID_PROVIDER: &str = "RANGE_ID_HIT_RANGE_CHECKER_PROVIDER";

/// Unit.RangeIdHitRangeProvider 2BD3A90: only from the tiles of the unit's current `hitRangeId`.
#[derive(Debug)]
struct RangeIdHitRange;

impl HitRangeProvider for RangeIdHitRange {
    fn reaches(
        &self,
        battle: &BattleController,
        id: InstanceId,
        _: Option<InstanceId>,
        from: GridPosition,
    ) -> bool {
        let Some(range_id) = battle.hit_range_id(id).filter(|id| !id.is_empty()) else {
            return true;
        };
        let game = battle.game().expect("units exist only in a game");
        let Some(range) = game.run.ranges.get(&*range_id) else {
            return true;
        };
        let own = battle.grid(id);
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
        units.extend(self.bottom(tile));
        units
    }

    /// The tile at a place of the map.
    pub(crate) fn tile(&self, at: GridPosition) -> &Tile {
        self.map().tile(at)
    }

    /// Tile.isHighland/isLowland (2994A20/2994AA0) read data, not the live heightType.
    pub(crate) fn original_highland(&self, at: GridPosition) -> bool {
        self.game().is_some_and(|g| g.run.stage.map.highland(at))
    }

    /// Map.CheckGridValid.
    pub(crate) fn on_map(&self, tile: GridPosition) -> bool {
        let game = self.game().expect("units exist only in a game");
        game.stage().map.contains(tile)
    }

    /// Unit.OnInit 2BCA530, RangeIdHitRangeProvider 2BCB818 / 2BD3A14.
    pub(in crate::engine::battle) fn register_hit_range(&mut self, id: InstanceId) {
        self.limit_hits(id, RANGE_ID_PROVIDER.into(), Arc::new(RangeIdHitRange));
    }
    pub(crate) fn limit_hits(
        &mut self,
        id: InstanceId,
        name: Arc<str>,
        provider: Arc<dyn HitRangeProvider>,
    ) {
        let unit = self.unit_mut(id);
        if unit.hit_ranges.iter().all(|(own, _)| *own != name) {
            unit.hit_ranges.push((name, provider));
        }
    }

    /// HitRangeManager.IsInHitRange 27C9560: everyone who limits it must agree.
    pub(crate) fn in_hit_range(
        &self,
        id: InstanceId,
        source: Option<InstanceId>,
        from: GridPosition,
    ) -> bool {
        let limits = &self.unit(id).hit_ranges;
        limits
            .iter()
            .all(|(_, limit)| limit.reaches(self, id, source, from))
            && self.in_tile_hit_range(id, from)
    }
    /// HitRangeManager.IsTargetIn 27C909C: whether its limits let it choose that tile.
    pub(crate) fn chooses_tile(&self, id: InstanceId, at: GridPosition) -> bool {
        let limits = &self.unit(id).hit_ranges;
        limits.iter().all(|(_, limit)| limit.chooses(self, id, at))
    }
    pub(crate) fn in_tile_hit_range(&self, id: InstanceId, from: GridPosition) -> bool {
        self.is_enemy(id)
            || self.hit_range_id(id).is_none()
            || self.character(id).hit_tiles.contains(&from)
    }
}
