//! Runtime links of deployed devices. None of these are keyed by hand position.
use super::{BattleController, InstanceId as Id};
use crate::engine::{Arg, BattleEvent, HpSwitches, ObjectPtr};
impl BattleController {
    /// Trap 2BC3170, 2BC3048. The provider also checks the live relative displacement.
    pub(crate) fn cache_hit_tiles(&mut self, id: Id) {
        if let Some(key) = self.hit_range_id(id) {
            let cells = self.footprint(&key, self.root_tile(id), self.unit(id).direction);
            self.character_mut(id).hit_tiles = cells;
        }
    }
    /// Trap.OnInit 2BBAC0C–AD84. A later bound cell can replace an earlier list.
    pub(crate) fn bind_sp(&mut self, id: Id) {
        let at = self.root_tile(id);
        let ptr = ObjectPtr::new(self, id);
        for tile in self.mode.bound_tiles(self, at) {
            if tile == at {
                continue;
            }
            let other = self.bottom(tile).filter(|&i| {
                self.character_data(i)
                    .token
                    .as_ref()
                    .is_some_and(|t| t.trap)
            });
            let group = if let Some(other) = other {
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
    fn restart_main_trigger(&mut self, id: Id) {
        let attack = self
            .channel(id, super::ability::Channel::Attack)
            .filter(|a| self.ability(a).attached);
        if let Some((t, a)) = self.attack_trigger(id).zip(attack) {
            self.reset_trigger(&t, &self.targeting(&a));
        }
    }
    pub(super) fn change_token_category(&mut self, id: Id, category: i32) {
        self.character_mut(id).category = category;
        self.restart_main_trigger(id);
        self.mode.clone().retry_global_buffs(self, id, true);
        self.mode.clone().tile_category_changed(self, id);
    }
    pub(crate) fn rally_dead(&mut self, id: Id) {
        self.emit(BattleEvent::RallypointDead, id, Arg::Nothing);
        self.mode.clone().tile_rally(self, id, false);
    }
    /// 2BB951C and 3341D30 enter the same service (2B6E854) with different outer work.
    pub(crate) fn rally_reborn(&mut self, id: Id, recover: bool) -> bool {
        if !self.is_character(id) || recover && !self.is_rally(id) {
            return false;
        }
        if recover {
            self.set_hp(
                id,
                self.unit(id).max_hp(),
                HpSwitches::default(),
                &mut |_, _| {},
            );
        } else {
            self.mode.clone().tile_rally(self, id, false);
        }
        self.mode.clone().tile_rally(self, id, true);
        self.mode.clone().retry_global_buffs(self, id, false);
        self.emit(BattleEvent::RallypointReborn, id, Arg::Nothing);
        self.restart_main_trigger(id);
        self.grant_deck_buffs(id, true);
        if !recover {
            self.emit(BattleEvent::RallypointlikeSwitch, id, Arg::Nothing);
        }
        true
    }
}
