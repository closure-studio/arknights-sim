//! SharedBlackboardGridRangeBehaviour: a range that lies where the shared board of the owner says.
use crate::engine::{
    BattleController as B, BattleEvent::AttackTilesUpdated, Listener, RangeOptions, UnitEvent,
    ability::BehaviourClass, turned_up,
};
use crate::entity::{AbilityEvent, AbilityRef, PartState, RangeId};
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct GridRange {
    pub ranges: Vec<RangeId>,
    pub enable: String,
    pub row: String,
    pub col: String,
    pub direction: String,
    /// The key of the range that the ability gets instead of its own, and the range without that key.
    pub replaced: (String, Arc<str>),
    pub refresh: bool,
    pub attack: bool,
}
#[derive(Clone, Default)]
struct State {
    /// m_rangeId.
    id: Option<Arc<str>>,
    update: Option<Listener>,
    born: Option<Listener>,
}

fn rotated(tile: GridPosition, from: u8, to: u8) -> GridPosition {
    let (x, y) = turned_up((tile.col as f32, tile.row as f32), (4 + from - to) % 4);
    GridPosition {
        row: y as i32,
        col: x as i32,
    }
}

impl GridRange {
    fn clear(&self, b: &mut B, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        for own in &self.ranges {
            let range = b.unit(owner).ranges[own.0].clone();
            b.destroy_pending(&range, true);
        }
    }
    /// 314B920: `None` clears the range, and a place that the board does not name is the owner's own.
    fn offset(&self, b: &mut B, id: crate::engine::InstanceId) -> Option<GridPosition> {
        let own = b.grid(id);
        let board = b.shared_data(id);
        let enabled = self.enable.is_empty() || board.truth(&self.enable).unwrap_or(false);
        let place = [&self.col, &self.row].map(|key| board.int(key).filter(|_| !key.is_empty()));
        if let ([Some(col), Some(row)], true) = (place, enabled) {
            let tile = GridPosition { row, col };
            if b.on_map(tile) {
                return Some(GridPosition {
                    row: row - own.row,
                    col: col - own.col,
                });
            }
        }
        // 314BB9C.
        b.root_tile(id).map(|_| GridPosition { row: 0, col: 0 })
    }
    /// _DoRefreshRange 314B5D4.
    fn refresh(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let owner = b.ability_owner(a);
        let place = b.is_character(owner).then(|| self.offset(b, owner));
        let Some(offset) = place.flatten() else {
            return self.clear(b, a);
        };
        let facing = b.unit(owner).direction;
        // 314C500: -1 is no direction.
        let located = b.shared_data(owner).int(&self.direction);
        let to = located
            .and_then(|d| u8::try_from(d).ok())
            .filter(|&d| d < 4 && !self.direction.is_empty())
            .unwrap_or(facing);
        let at = b.grid(owner);
        let tiles: Vec<_> = if self.attack {
            // 314C008–314C1DC: turned about the owner, without the offset.
            let rows = b.attack_ranges().iter();
            let Some(row) = rows.clone().find(|row| row.id == owner) else {
                return;
            };
            let relative = row.current.iter().map(|tile| GridPosition {
                row: tile.row - at.row,
                col: tile.col - at.col,
            });
            relative.map(|tile| rotated(tile, facing, to)).collect()
        } else {
            // 314BE54.
            let id = b.behaviour_mut::<State>(a, i).id.clone();
            let ranges = &b.game().unwrap().run.ranges;
            let Some(range) = id.and_then(|id| ranges.get(&*id)) else {
                return;
            };
            // The range table lies for one that faces right (314BF30), RangeRow for one that faces up.
            let tiles = range.tiles.iter().map(|&tile| rotated(tile, 0, to));
            tiles
                .map(|tile| GridPosition {
                    row: tile.row + offset.row,
                    col: tile.col + offset.col,
                })
                .collect()
        };
        for own in &self.ranges {
            let range = b.unit(owner).ranges[own.0].clone();
            let tiles = tiles.iter().map(|tile| GridPosition {
                row: tile.row + at.row,
                col: tile.col + at.col,
            });
            // It also tells of the change (314C2FC), which counts only for the attack range.
            b.replace_range_tiles(&range, owner, tiles.collect());
        }
    }
    fn unbind(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let state = b.behaviour_mut::<State>(a, i);
        let (update, born) = (state.update.take(), state.born.take());
        if let Some(update) = update {
            b.events.forget(AttackTilesUpdated, &update);
        }
        if let Some(born) = born {
            let owner = b.ability_owner(a);
            b.unit_mut(owner).events.forget(UnitEvent::Born, &born);
        }
    }
}
impl BehaviourClass for GridRange {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(State::default())
    }
    /// 314AF8C: the ability searches in the other range from now on, and these ranges lose the one that they loaded.
    fn set_data(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let board = b.ability(a).board.clone();
        let board = b.board(Some(&board)).clone();
        b.behaviour_mut::<State>(a, i).id = b.ability(a).range.id.clone();
        let (key, default) = &self.replaced;
        let id = board.text(key).filter(|_| !key.is_empty());
        b.ability_mut(a).range.id = Some(id.map_or_else(|| default.clone(), Arc::from));
        let owner = b.ability_owner(a);
        let options = RangeOptions {
            id: None,
            radius: 0.,
        };
        for own in &self.ranges {
            let range = b.unit(owner).ranges[own.0].clone();
            b.reset_range(&range, &options, &board);
        }
    }
    /// 314B2E8.
    fn event(&self, b: &mut B, a: &AbilityRef, i: usize, event: AbilityEvent) {
        let owner = b.ability_owner(a);
        match event {
            AbilityEvent::Attached if !(b.is_character(owner) && b.unit(owner).dummy) => {
                let (this, ability) = (self.clone(), a.clone());
                // 314C8A0.
                let update: Listener = Arc::new(move |b, (id, _)| {
                    if this.attack && id == b.ability(&ability).owner.lock(b) {
                        this.refresh(b, &ability, i);
                    }
                });
                b.events.listen(AttackTilesUpdated, false, &update);
                let (this, ability) = (self.clone(), a.clone());
                let born: Listener = Arc::new(move |b, _| this.refresh(b, &ability, i));
                b.unit_mut(owner)
                    .events
                    .listen(UnitEvent::Born, true, &born);
                let state = b.behaviour_mut::<State>(a, i);
                (state.update, state.born) = (Some(update), Some(born));
                if self.refresh {
                    self.refresh(b, a, i);
                }
            }
            AbilityEvent::Detached => {
                self.unbind(b, a, i);
                self.clear(b, a);
            }
            _ => {}
        }
    }
}
