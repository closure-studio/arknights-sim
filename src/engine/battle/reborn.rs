//! 2BCE4C4: the first attached grant that answers owns this revival. It is not a departure.
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffEvent, Flag, Fp, HpSwitches, InstanceId, ObjectPtr,
    Tween, UnitEvent, context::Layer,
};
use crate::entity::{AbilityBuff, AbilityPtr, Provider, RebornData};

impl BattleController {
    pub(crate) fn inherit_reborn_hp(&mut self, id: InstanceId, ratio: Fp) {
        for i in 0..self.unit(id).talents.len() {
            if self.unit(id).talents[i].spec.class.attached(self, id, i) {
                self.unit_mut(id).talents[i].inherited = Some(ratio);
            }
        }
    }
    pub(crate) fn try_reborn(&mut self, id: InstanceId, manual: bool) -> bool {
        for i in 0..self.unit(id).talents.len() {
            let class = self.unit(id).talents[i].spec.class.clone();
            if !class.attached(self, id, i) {
                continue;
            }
            let Some(data) = class.grant(self, id, i, manual) else {
                continue;
            };
            let unit = self.unit_mut(id);
            unit.talents[i].inherited = None;
            unit.talents[i].uses += 1;
            unit.rebirth.count += 1;
            self.on_reborn(id, data);
            return true;
        }
        false
    }
    pub(crate) fn common_reborn(&mut self, id: InstanceId, data: RebornData) {
        let state = self.reborn_state(id);
        self.unit_mut(id).rebirth.request = Some(data.clone());
        if state > 0 {
            if self.is_enemy(id) {
                // 2B879B8 resets the totals, not the ticker or its last sampled position.
                self.enemy_mut(id).travel = Default::default();
                self.release_block(id);
            } else {
                self.clear_blockees(id);
            }
        }
        self.clear_buffs_but(id, &data.retained, false);
        if let Some(g) = self.root_tile(id) {
            self.tile_reborn(g, id);
        }
        self.emit(BattleEvent::UnitReborn, id, Arg::Nothing);
        self.raise(BuffEvent::OwnerReborn, id, Layer::default());
        if state > 0 {
            self.request_state(id, state);
        } else {
            self.complete_reborn(id, &data);
        }
    }
    fn reborn_hp(&mut self, id: InstanceId, hp: Fp) {
        self.set_hp(
            id,
            hp,
            HpSwitches {
                force: true,
                ..Default::default()
            },
            &mut |_, _| {},
        );
    }
    /// Manual Play synchronously writes the previous start ratio before either mask is installed.
    pub(crate) fn enter_reborn(&mut self, id: InstanceId) {
        let wave = self.game().unwrap().counts().spawned_waves_cnt as i32;
        let u = &mut self.unit_mut(id).rebirth;
        u.entered_wave = wave;
        let data = u.request.clone().expect("reborn request before state");
        u.current = Some(data.clone());
        u.remaining = data.duration;
        let start = u.start;
        let time = data.duration * data.recharge.clamp(Fp::from(0), Fp::from(1));
        let owner = ObjectPtr::new(self, id);
        let tween = Tween::new(start, data.ratio, time, move |b, v| {
            if let Some(id) = owner.lock(b) {
                b.reborn_hp(id, b.unit(id).max_hp() * v);
            }
        })
        .delay(data.duration - time);
        let token = self.start_tween(tween);
        self.unit_mut(id).rebirth.tween = Some(token);
        self.give_flags(id, Provider::State, self.reborn_flags(id), true);
        if self.is_enemy(id) {
            let hp = Fp::from(i32::from(data.keep_alive));
            self.unit_mut(id).rebirth.start = hp / self.unit(id).max_hp();
            if data.keep_alive {
                self.reborn_hp(id, hp);
            }
        }
        self.emit(UnitEvent::RebornBegin, id, Arg::Nothing);
        if let Some(a) = data.handle.as_ref().and_then(|n| self.named_ability(id, n)) {
            self.unit_mut(id).rebirth.handler = Some(AbilityPtr::new(self, &a));
            self.cast_direct(&a, None, false);
        }
        if let Some(i) = data.grant.filter(|_| data.detach) {
            self.equip_talent(id, i, false);
        }
    }
    fn reborn_flags(&self, id: InstanceId) -> &'static [Flag] {
        if self.is_enemy(id) {
            &[Flag::BlockFree, Flag::Invincible, Flag::UnbalanceImmune]
        } else {
            &[Flag::BlockFree, Flag::Invincible]
        }
    }
    pub(crate) fn tick_reborn(&mut self, id: InstanceId, dt: Fp) {
        // 2B9C7D0: only the state countdown waits; the HP tween has its own clock.
        let wave = self.game().unwrap().counts().spawned_waves_cnt as i32;
        let state = &mut self.unit_mut(id).rebirth;
        if state
            .current
            .as_ref()
            .and_then(|d| d.after_waves)
            .is_some_and(|n| wave <= state.entered_wave.wrapping_add(n))
        {
            return;
        }
        if state.remaining >= dt {
            state.remaining = state.remaining - dt;
            return;
        }
        let data = state.current.clone().expect("entered state");
        self.complete_reborn(id, &data);
        if self.is_enemy(id) {
            self.reset_enemy_skills(id);
        }
        self.start_state(id, 0);
        if self.is_enemy(id) {
            self.retry_globals(id, false);
        }
    }
    fn complete_reborn(&mut self, id: InstanceId, data: &RebornData) {
        self.emit(UnitEvent::RebornEnd, id, Arg::Nothing);
        let handler = self.unit(id).rebirth.handler.clone();
        if let Some(a) = handler
            .as_ref()
            .filter(|_| data.finish_handle)
            .and_then(|p| p.lock(self))
            .filter(|a| self.affecting(a))
        {
            self.interrupt_ability(a);
        }
        self.reborn_hp(id, self.unit(id).max_hp() * data.ratio);
        self.switch_ability_mode(id, data.mode as usize, true, false, false);
        for buff in &data.buffs {
            self.new_buff(
                id,
                Some(id),
                &AbilityBuff {
                    data: buff.clone(),
                    board: data.board.clone(),
                },
                None,
            );
        }
    }
    pub(crate) fn exit_reborn(&mut self, id: InstanceId) {
        let state = &mut self.unit_mut(id).rebirth;
        state.current = None;
        state.handler = None;
        if let Some(tween) = state.tween.take() {
            self.stop_tween(tween);
        }
        self.give_flags(id, Provider::State, self.reborn_flags(id), false);
        self.rejoin_auras(id);
    }
}
