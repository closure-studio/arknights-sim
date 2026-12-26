use super::{BattleController, PlayerSide as Side};
use crate::engine::modifier::{Modifier, TargetType};
use crate::engine::{Arg, BattleEvent, Fp, InstanceId, ObjectPtr};
use crate::trace::Event;
use std::sync::Arc;

/// The modifiers of what belongs to no unit: the cost and its maximum, the places for operators and the life
/// points. `source` is the unit that is their source, and hears of them.
impl BattleController {
    /// get_isPlaying: the frame in which the battle ends goes on without any of them.
    fn is_playing(&self) -> bool {
        !self.loading() && self.game().is_some_and(|game| game.result.is_none())
    }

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
        let applied = self.modify_global(side, TargetType::Cost, source, change, flags);
        if self.is_playing() {
            let uid = source.map_or(0, |id| self.instance_uid(id));
            self.record(Event::CostMod { uid, delta: change });
        }
        applied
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
    pub(crate) fn modify_life_point(&mut self, source: Option<InstanceId>, by: i32) -> bool {
        self.life_on(Side::Default, source, by)
    }
    pub(crate) fn life_on(&mut self, side: Side, source: Option<InstanceId>, by: i32) -> bool {
        let mut modifier = self.global_modifier(TargetType::LifePoint, source, by, 0);
        let applied = self.is_playing() && self.apply_global_modifier(side, &mut modifier);
        if applied {
            // Whether or not the battle has ended of it. It tells what was to change (26D5534).
            self.emit(
                BattleEvent::LifePointChanged,
                source,
                Arg::Modifier(modifier),
            );
        }
        applied
    }

    /// AddTempLifePoint 26D5658, of which no one hears as a change of the life points.
    pub(crate) fn add_temp_life_point(&mut self, source: Option<InstanceId>, by: i32) -> bool {
        let flag = Modifier::ALLOW_ADD_TEMP_LIFE_POINT;
        by >= 1
            && self.modify_global(
                self.source_side(source),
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
        let mut modifier = self.global_modifier(target, source, change, flags);
        self.is_playing() && self.apply_global_modifier(side, &mut modifier)
    }

    /// _ApplyGlobalModifier 26CEF0C and _DoApplyGlobalModifier 26ED144. Returns whether nothing has cancelled it.
    fn apply_global_modifier(&mut self, side: Side, modifier: &mut Modifier) -> bool {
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
        match modifier.source(self) {
            Some(source) => self.applied_modifier(source, modifier),
            None => {
                let given = Arg::Modifier(modifier.clone());
                self.emit(BattleEvent::AppliedModifier, None::<InstanceId>, given);
            }
        }
        true
    }

    /// BattleCostManager.SetCost 2732A30. At the maximum the next point takes a whole period.
    pub(super) fn set_side_cost(&mut self, side: Side, cost: i32) -> i32 {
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
            let cost = player.cost;
            self.record(Event::Cost { cost });
        }
        self.running_game().player(side).cost
    }

    /// BattleCostManager.SetMaxCost 2732DE8: not above MAX_COST_CEIL, which is that of the level (26854B4).
    pub(super) fn set_max_cost(&mut self, side: Side, max: i32) -> i32 {
        if self.is_playing() {
            let game = self.running_game();
            game.player_mut(side).max_cost = max.min(game.players.cost_ceil);
        }
        self.running_game().player(side).max_cost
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
            let player = self.running_game().player_mut(side);
            if temporary && change > 0 {
                player.temp_life_point = player.temp_life_point.wrapping_add(change);
                change = 0;
            }
            if change < 0 && player.temp_life_point > 0 {
                let left = player.temp_life_point + change;
                player.temp_life_point = left.max(0);
                change = left.min(0);
            }
            // SetLifePoint 26CDB7C.
            player.life_point = player.life_point.wrapping_add(change);
            if player.life_point <= 0 {
                player.life_point = 0;
                let mode = Arc::clone(&self.mode);
                mode.on_player_life_to_zero(self);
            }
        }
        self.running_game().player(side).life_point
    }
}
