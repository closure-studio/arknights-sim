//! Runtime links of deployed devices. None of these are keyed by hand position.
use super::{BattleController, InstanceId as Id};
use crate::engine::{Arg, BattleEvent, HpSwitches, ObjectPtr};
use crate::stage::{GridPosition as Grid, Tile};

impl BattleController {
    pub(crate) fn tile_mut(&mut self, at: Grid) -> &mut Tile {
        self.running_game().stage.map.tile_mut(at)
    }
    pub(crate) fn advanced_mask(&mut self, at: Grid, mask: i32, add: bool, check_default: bool) {
        let bits = &mut self.tile_mut(at).conditions;
        let hidden = *bits == 16;
        *bits = if add { *bits | mask } else { *bits & !mask };
        if check_default {
            *bits = if *bits == 0 || *bits == 1 {
                1
            } else {
                *bits & !1
            };
        }
        self.refresh_shared(at, hidden);
    }
    /// 299A400–464: reapply placement before comparing the final visibility.
    pub(crate) fn refresh_options_only(&mut self, at: Grid, conditions: i32, token: Option<Id>) {
        let tile = self.tile_mut(at);
        let hidden = tile.conditions == 16;
        tile.conditions = conditions;
        if let Some(id) = token {
            self.apply_token_tile(id, at);
        }
        self.refresh_shared(at, hidden);
    }
    pub(crate) fn overwrite_buildable(&mut self, at: Grid, build: i32) {
        // 2986188: unlike an options rewrite this changes the restore point too.
        std::sync::Arc::make_mut(&mut self.running_game().run)
            .stage
            .map
            .tile_mut(at)
            .buildable = build;
        self.tile_mut(at).buildable = build;
    }
    fn rewrite_tile(&mut self, at: Grid, tile: Tile, rollback: Option<u8>) -> u8 {
        let hidden = self.tile(at).conditions == 16;
        let stage = &mut self.running_game().stage;
        let own = stage.map.tile_mut(at);
        let changed = rollback.unwrap_or_else(|| {
            (own.passable ^ tile.passable) & 3 | u8::from(own.move_cost(0) != tile.move_cost(0))
        });
        own.passable = tile.passable;
        own.buildable = tile.buildable;
        own.conditions = tile.conditions;
        own.highland = tile.highland;
        own.cost = tile.cost;
        self.refresh_shared(at, hidden);
        let stage = &mut self.running_game().stage;
        stage.routes.dirty(changed);
        if !stage.routes.batching {
            stage.routes.update_dirty(&stage.map);
        }
        changed
    }
    pub(crate) fn try_tile(&mut self, at: Grid, tile: Tile, allow: bool) -> bool {
        let changed = self.rewrite_tile(at, tile, None);
        let stage = self.stage();
        if changed == 0
            || stage.routes.batching
            || allow
            || stage
                .routes
                .all_reachable(&stage.map, true, stage.ignore_start)
        {
            return true;
        }
        // 299A0B4 rechecks the rejected edit's modes, not a second diff against the origin.
        let origin = self.game().unwrap().run.stage.map.tile(at).clone();
        self.rewrite_tile(at, origin, Some(changed));
        false
    }
    pub(crate) fn restore_tile(&mut self, at: Grid) {
        let origin = self.game().unwrap().run.stage.map.tile(at);
        let live = self.tile(at);
        if live.passable == origin.passable
            && live.buildable == origin.buildable
            && live.conditions == origin.conditions
            && live.highland == origin.highland
            && live.cost == origin.cost
        {
            return;
        }
        self.rewrite_tile(at, origin.clone(), None);
        // GetTopToken (29970B0) walks the sorted slots forward, before the alive check.
        let token = self
            .occupants(at)
            .find(|&id| self.unit(id).class.token_data().is_some());
        if let Some(id) = token.filter(|&id| self.alive(id)) {
            self.apply_token_tile(id, at);
        }
    }
    pub(super) fn restore_token_tile(&mut self, id: Id, at: Grid) {
        let mut tile = self.game().unwrap().run.stage.map.tile(at).clone();
        let u = self.unit(id);
        if let Some(change) = u.combat.modes[u.mode].tile {
            // 299B568 restores only the fields that the departing token took over.
            let current = self.tile(at);
            if !change.rewrite_advanced {
                tile.conditions = current.conditions;
            }
            if change.passable.is_none() {
                tile.passable = current.passable;
            }
            if change.buildable.is_none() {
                tile.buildable = current.buildable;
            }
            if change.rewrite_height {
                self.tile_mut(at).overlap_height = None;
            }
        }
        self.rewrite_tile(at, tile, None);
    }
    // 2998888: the token reports a blocked route even if the caller ignores the result.
    pub(super) fn apply_token_tile(&mut self, id: Id, at: Grid) -> bool {
        let ok = self.write_token_tile(id, at, false);
        if !ok {
            self.emit(BattleEvent::BlockAnyRoutes, id, Arg::Nothing);
        }
        ok
    }
    /// 29986D4 / 2999F40: on rejection restore the map's original, not the preceding edit.
    fn write_token_tile(&mut self, id: Id, at: Grid, switching: bool) -> bool {
        let Some(t) = self.character_data(id).token.as_ref() else {
            return true;
        };
        if !t.rewrite {
            return true;
        }
        // 2BAD9DC / 2BAD2B0: even a secondary cell takes the token from the root.
        if switching && t.height_only {
            let token = if t.height_by_self {
                Some(id)
            } else {
                self.bottom(self.character(id).tile)
                    .filter(|&owner| self.unit(owner).class.token_data().is_some())
            };
            self.refresh_options_only(at, self.tile(at).conditions, token);
            return true;
        }
        let allow = t.allow_block;
        let u = self.unit(id);
        let Some(change) = u.combat.modes[u.mode].tile else {
            return false;
        };
        let mut tile = self.tile(at).clone();
        tile.buildable = change.buildable.unwrap_or(tile.buildable);
        tile.passable = change.passable.unwrap_or(tile.passable);
        tile.cost = tile.class.move_cost(change.obstacle);
        // 2BAD8CC–924: direct mode writes skip the placement override at 29987A0.
        if switching || change.rewrite_advanced {
            tile.conditions = change.advanced;
        }
        tile.highland = change.highland.unwrap_or(tile.highland);
        if let Some(h) = change.height {
            self.tile_mut(at).overlap_height = Some(h);
        }
        self.try_tile(at, tile, allow)
    }
    // 2BAD6DC and 2BACED0: notify the root before rewriting any other cells.
    pub(crate) fn refresh_token_tiles(&mut self, id: Id) {
        let root = self.character(id).tile;
        self.write_token_tile(id, root, true);
        let u = self.unit(id);
        if u.combat.modes[u.mode]
            .tile
            .is_some_and(|t| t.category_changed)
        {
            self.token_category_changed(id);
        }
        if self
            .character_data(id)
            .token
            .as_ref()
            .is_some_and(|t| t.rewrite_all)
        {
            for at in self.character(id).occupied.clone() {
                if at != root {
                    self.write_token_tile(id, at, true);
                }
            }
        }
    }
    /// Trap 2BC3170, 2BC3048. The provider also checks the live relative displacement.
    pub(crate) fn cache_hit_tiles(&mut self, id: Id) {
        if let Some(key) = self.hit_range_id(id) {
            let cells = self.footprint(&key, self.character(id).tile, self.unit(id).direction);
            self.character_mut(id).hit_tiles = cells;
        }
    }
    pub(crate) fn bottom_trap(&self, at: Grid) -> Option<Id> {
        self.bottom(at)
            .filter(|&id| self.unit(id).class.token_data().is_some_and(|t| t.trap))
    }
    /// Trap.OnInit 2BBAC0C–AD84. A later bound cell can replace an earlier list.
    pub(crate) fn bind_sp(&mut self, id: Id) {
        let at = self.character(id).tile;
        let ptr = ObjectPtr::new(self, id);
        for tile in self.mode.bound_tiles(self, at) {
            if tile == at {
                continue;
            }
            let group = if let Some(other) = self.bottom_trap(tile) {
                let Some(group) = self.character(other).sp_group else {
                    continue;
                };
                group
            } else {
                let groups = &mut self.running_game().sp_groups;
                groups.push(Vec::new());
                groups.len() - 1
            };
            self.running_game().sp_groups[group].push(ptr);
            self.character_mut(id).sp_group = Some(group);
        }
    }
    pub(crate) fn bound_characters(&self, group: usize) -> Vec<Id> {
        self.game().unwrap().sp_groups[group]
            .iter()
            .filter_map(|p| p.lock(self))
            .collect()
    }
    pub(crate) fn initialize_stock(&mut self, id: Id) {
        let key = &self.character_data(id).member.character;
        let stock = self
            .mode
            .resource_stock(self, key)
            .expect("resource mode verified at assembly");
        self.character_mut(id).stock = self
            .unit(id)
            .trait_board
            .as_ref()
            .and_then(|b| b.int("stock_cnt"))
            .unwrap_or(stock);
    }
    pub(crate) fn drop_stock(&mut self, id: Id) {
        self.character_mut(id).stock -= 1;
        self.mode.clone().drop_item(self, id);
    }
    pub(crate) fn is_rally(&self, id: Id) -> bool {
        self.is_character(id)
            && self
                .character_data(id)
                .token
                .as_ref()
                .is_some_and(|t| t.rally)
    }
    pub(super) fn change_token_category(&mut self, id: Id, category: i32) {
        self.character_mut(id).category = category;
    }
    /// 2BAD6DC invokes this on a flagged mode change, not on Token.SwitchCategory 2BB9388.
    fn token_category_changed(&mut self, id: Id) {
        self.rejoin_auras(id);
        self.retry_globals(id, true);
        self.mode.clone().tile_category_changed(self, id);
    }
    pub(crate) fn rally_dead(&mut self, id: Id) {
        self.emit(BattleEvent::RallypointDead, id, Arg::Nothing);
        self.tile_rally(id, false);
    }
    /// 2BB951C and 3341D30 enter the same service (2B6E854) with different outer work.
    pub(crate) fn rally_reborn(&mut self, id: Id, recover: bool) -> bool {
        if !self.is_character(id) || recover && !self.is_rally(id) {
            return false;
        }
        if recover {
            self.set_hp(id, self.unit(id).max_hp(), HpSwitches::default());
        } else {
            self.tile_rally(id, false);
        }
        self.tile_rally(id, true);
        self.retry_globals(id, false);
        self.emit(BattleEvent::RallypointReborn, id, Arg::Nothing);
        self.rejoin_auras(id);
        self.grant_deck_buffs(id, true);
        if !recover {
            self.emit(BattleEvent::RallypointlikeSwitch, id, Arg::Nothing);
        }
        true
    }
}
