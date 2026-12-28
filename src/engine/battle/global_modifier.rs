use super::{BattleController, PlayerSide as Side};
use crate::engine::modifier::{Modifier, TargetType};
use crate::engine::{Arg, BattleEvent, Fp, InstanceId, ObjectPtr};
use crate::trace::Event;
use std::sync::Arc;

/// The modifiers of what belongs to no unit: the cost and its maximum, the places for operators and the life
/// points. `source` is the unit that is their source, and hears of them.
impl BattleController {
    /// ModifyCost 26D45A8. A change of zero still comes to the source, and leaves its row.
    pub(crate) fn modify_cost(&mut self, source: Option<InstanceId>, change: i32) {
        self.modify_cost_with(source, change, 0);
    }
    pub(crate) fn modify_cost_with(
        &mut self,
        source: Option<InstanceId>,
        change: i32,
        flags: u32,
    ) -> bool {
        self.modify_cost_on(self.source_side(source), source, change, flags)
    }
    pub(crate) fn modify_cost_on(
        &mut self,
        side: Side,
        source: Option<InstanceId>,
        change: i32,
        flags: u32,
    ) -> bool {
        let uid = source.map_or(0, |id| self.instance_uid(id));
        self.record(Event::CostMod { uid, delta: change });
        self.modify_global(side, TargetType::Cost, source, change, flags)
    }

    /// ModifyMaxCost 26D4DF8. `ensure` writes the cost again, once it is all over.
    pub(crate) fn modify_max_cost(&mut self, source: Option<InstanceId>, by: i32, ensure: bool) {
        let side = self.source_side(source);
        if self.modify_global(side, TargetType::MaxCost, source, by, 0) && ensure {
            let balance = self.running_game().player(side).cost;
            self.set_side_cost(side, balance);
        }
    }

    /// ModifyCharacterLimit 26D5218.
    pub(crate) fn modify_character_limit(
        &mut self,
        source: Option<InstanceId>,
        by: i32,
        from_source: bool,
    ) -> bool {
        let side = self.source_side(source);
        if from_source && side != Side::Default {
            return self.modify_global(side, TargetType::CharacterLimit, source, by, 0);
        }
        // 31D5F34: every active side is notified, even if an earlier modifier was cancelled.
        let mut applied = true;
        for side in self.active_sides() {
            applied &= self.modify_global(side, TargetType::CharacterLimit, source, by, 0);
        }
        applied
    }

    /// ModifyLifePoint 26D536C.
    pub(crate) fn modify_life_point(
        &mut self,
        source: Option<InstanceId>,
        by: i32,
        side: Side,
        reach_exit: bool,
    ) -> bool {
        if !self.is_playing() {
            return false;
        }
        let flags = if reach_exit { Modifier::REACH_EXIT } else { 0 };
        let mut modifier = self.global_modifier(TargetType::LifePoint, source, by, flags);
        if !self.apply_global_modifier(side, &mut modifier) {
            return false;
        }
        self.mode.clone().on_modify_life_point(self, &mut modifier);
        // 26D5534: what was requested, even if settlement ran during the write.
        self.emit(
            BattleEvent::LifePointChanged,
            source,
            Arg::LifeDelta(modifier.final_delta()),
        );
        true
    }

    /// AddTempLifePoint 26D5658, of which no one hears as a change of the life points.
    pub(crate) fn add_temp_life_point(&mut self, source: Option<InstanceId>, by: i32) -> bool {
        let flag = Modifier::ALLOW_ADD_TEMP_LIFE_POINT;
        by >= 1
            && self.modify_global(
                source.map_or_else(
                    || self.game().unwrap().players.current,
                    |id| self.unit(id).player_side,
                ),
                TargetType::LifePoint,
                source,
                by,
                flag,
            )
    }

    fn global_modifier(
        &self,
        target: TargetType,
        source: Option<InstanceId>,
        change: i32,
        flags: u32,
    ) -> Modifier {
        let source = source.map(|id| ObjectPtr::new(self, id));
        let mut modifier = Modifier::global(target, change, source);
        modifier.flags = flags;
        modifier
    }

    fn modify_global(
        &mut self,
        side: Side,
        target: TargetType,
        source: Option<InstanceId>,
        change: i32,
        flags: u32,
    ) -> bool {
        if !self.is_playing() {
            return false;
        }
        let mut modifier = self.global_modifier(target, source, change, flags);
        self.apply_global_modifier(side, &mut modifier)
    }

    /// _ApplyGlobalModifier 26CEF0C and _DoApplyGlobalModifier 26ED144. Returns whether nothing has cancelled it.
    fn apply_global_modifier(&mut self, side: Side, modifier: &mut Modifier) -> bool {
        modifier.player_side = side;
        let mode = Arc::clone(&self.mode);
        mode.on_applying_global_modifier(self, modifier);
        if !self.is_playing() {
            return false;
        }
        // It hears of one that is cancelled too (26ED2F4).
        if let Some(source) = modifier.source(self) {
            self.output_modifier(source, modifier);
        }
        if modifier.is_cancelled() {
            return false;
        }
        let change = modifier.final_delta().round().as_int();
        let side = modifier.player_side;
        let player = self.game().unwrap().player(side);
        let (before, after) = match modifier.target_type() {
            TargetType::Cost => (
                player.cost,
                self.set_side_cost(side, player.cost.wrapping_add(change)),
            ),
            TargetType::MaxCost => (
                player.max_cost,
                self.set_max_cost(side, player.max_cost.wrapping_add(change)),
            ),
            TargetType::CharacterLimit => (
                player.limit,
                self.set_limit(side, player.limit.wrapping_add(change)),
            ),
            TargetType::LifePoint => {
                let temporary = modifier.has(Modifier::ALLOW_ADD_TEMP_LIFE_POINT);
                (
                    player.life_point,
                    self.change_life_point(side, change, temporary),
                )
            }
            // 26ED594.
            TargetType::Hp | TargetType::Sp | TargetType::Ep | TargetType::TrySetHpZero => {
                return false;
            }
        };
        modifier.real_delta = Fp::from(after.wrapping_sub(before));
        if modifier.target_type() == TargetType::LifePoint && modifier.real_delta < Fp::from(0) {
            let index = usize::from(modifier.has(Modifier::REACH_EXIT));
            let loss = &mut self.running_game().players.losses.entry(side).or_default()[index];
            *loss = loss.wrapping_sub(modifier.real_delta.as_int());
        }
        match modifier.source(self) {
            Some(source) => self.applied_modifier(source, modifier),
            None => {
                self.log_modifier(modifier);
                let given = Arg::Modifier(modifier.clone());
                self.emit(BattleEvent::AppliedModifier, None::<InstanceId>, given);
            }
        }
        true
    }

    /// BattleCostManager.SetCost 2732A30. At the maximum the next point takes a whole period.
    pub(crate) fn set_side_cost(&mut self, side: Side, cost: i32) -> i32 {
        if self.is_playing() {
            let game = self.running_game();
            let blocked = game.players.no_increase;
            let player = game.player_mut(side);
            if blocked && cost >= player.cost {
                return player.cost;
            }
            player.cost = cost.min(player.max_cost).max(player.min_cost);
            if player.cost >= player.max_cost {
                player.timer.restart();
            }
        }
        self.running_game().player(side).cost
    }

    /// BattleCostManager.SetMaxCost 2732DE8: not above MAX_COST_CEIL, which is that of the level (26854B4).
    pub(super) fn set_max_cost(&mut self, side: Side, max: i32) -> i32 {
        let before = self.running_game().player(side).max_cost;
        if self.is_playing() {
            let game = self.running_game();
            game.player_mut(side).max_cost = max.min(game.players.cost_ceil);
        }
        let value = self.running_game().player(side).max_cost;
        if value != before {
            self.record(Event::CostMax {
                side: side as u8,
                value,
            });
        }
        value
    }

    /// _SetNumCharacterLimit 26CC0F8.
    fn set_limit(&mut self, side: Side, limit: i32) -> i32 {
        if self.is_playing() {
            self.running_game().player_mut(side).limit = limit.clamp(0, 99);
        }
        self.running_game().player(side).limit
    }

    /// 26ED41C-9B8: one that may be `temporary` adds nothing else, and what is lost takes the temporary points
    /// first. Returns the others that are left.
    fn change_life_point(&mut self, side: Side, mut change: i32, temporary: bool) -> i32 {
        if self.is_playing() {
            let player = self.running_game().player(side);
            let (normal, temp) = (player.life_point, player.temp_life_point);
            if temporary && change > 0 {
                self.set_temp_life_point(side, temp.wrapping_add(change));
                change = 0;
            } else if change < 0 && temp > 0 {
                let left = temp + change;
                self.set_temp_life_point(side, left.max(0));
                change = left.min(0);
            }
            let value = normal.wrapping_add(change);
            self.set_life_point(side, value, false);
        }
        self.running_game().player(side).life_point
    }

    /// SetLifePoint 26CDB7C. This is a write, not a crossing of zero.
    pub(crate) fn set_life_point(&mut self, side: Side, value: i32, force: bool) {
        if self.is_playing() || force {
            let game = self.running_game();
            let actual = game.players.resolve(side);
            game.player_mut(actual).life_point = value.max(0);
            if value <= 0 {
                self.mode.clone().on_player_life_to_zero(self, actual);
            }
        }
    }

    /// SetTempLifePoint 26CDFF4.
    pub(crate) fn set_temp_life_point(&mut self, side: Side, value: i32) {
        if self.is_playing() {
            let game = self.running_game();
            let side = game.players.resolve(side);
            let own = &mut game.player_mut(side).temp_life_point;
            if std::mem::replace(own, value) != value {
                self.record(Event::LifeTemp {
                    side: side as u8,
                    value,
                });
            }
        }
    }
}
