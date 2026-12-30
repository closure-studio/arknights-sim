//! ActiveBuffAbility uses the cooldown timer for the interval in which the buffs affect the owner.
use crate::engine::ability::{AbilityClass, BuffList, EasyToStart};
use crate::engine::{
    BattleController, BuffId, Fp, InstanceId, Routine, wait_for_fixed_seconds_fp,
    wait_while_for_fixed_seconds_fp,
};
use crate::entity::{AbilityEvent, AbilityRef, Assignment, FinishReason, States, TargetSource};

#[derive(Clone, Debug)]
pub(crate) struct ActiveBuff {
    pub base: EasyToStart,
    pub buffs: BuffList,
    pub casting: bool,
    pub update_on_spell: bool,
    pub early: bool,
    pub ignore_infinite: bool,
    pub duration: bool,
    pub pre: Fp,
    pub escape: Fp,
}
#[derive(Clone, Default)]
pub(crate) struct Granted {
    lifetime: Fp,
    spells: usize,
    pub(crate) instances: Vec<BuffId>,
}
fn any(b: &BattleController, a: &AbilityRef) -> bool {
    b.ability(a)
        .own
        .get::<Granted>()
        .instances
        .iter()
        .any(|&buff| b.has_buff(buff))
}
impl ActiveBuff {
    /// 303BCF4: Buff.INFINITY_TIME (-1) and Consts.INFINITY_TIME (268611C) differ.
    fn lifetime(&self, b: &mut BattleController, a: &AbilityRef, buffs: &BuffList) {
        let board = b.board(Some(&b.ability(a).board));
        let mut period = if self.duration {
            Fp::from_float(board.number("duration").unwrap_or(0.))
        } else {
            Fp::from(0)
        };
        for data in buffs.iter() {
            let time = data.lifetime(&data.join(board));
            if !self.ignore_infinite && time.near(Fp::from(-1)) {
                period = Fp::from(0x2bf20);
                break;
            }
            period = period.max(time);
        }
        b.ability_mut(a).own.get_mut::<Granted>().lifetime = period;
    }
    /// 303C144: this does not enter ExecuteSpell or produce output SP.
    fn grant(b: &mut BattleController, a: &AbilityRef, buffs: &BuffList) -> bool {
        let Some(id) = b.ability(a).owner.lock(b) else {
            b.finish_cast(a, FinishReason::OwnerDead, false);
            return false;
        };
        b.ability_mut(a).own.get_mut::<Granted>().instances.clear();
        for data in buffs.iter() {
            if let Some(buff) = b.give_ability_buff(a, id, data) {
                b.ability_mut(a)
                    .own
                    .get_mut::<Granted>()
                    .instances
                    .push(buff);
            }
        }
        b.change_cooldown(a, b.cooldown(a), true, false);
        b.ability_event(a, AbilityEvent::SpellOn);
        true
    }
}

#[derive(Debug)]
pub(super) struct OneOf {
    pub base: ActiveBuff,
    pub extra: Vec<BuffList>,
}
impl AbilityClass for OneOf {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    /// 303CCA8: clamp to the last group. An empty group delegates without advancing.
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let count = b.ability(a).own.get::<Granted>().spells;
        let extra = count
            .checked_sub(1)
            .map(|i| &self.extra[i.min(self.extra.len() - 1)]);
        let success = match extra {
            None => self.base.spell_start(b, a),
            Some(buffs) if buffs.is_empty() => return self.base.spell_start(b, a),
            Some(buffs) => ActiveBuff::grant(b, a, buffs),
        };
        if success {
            b.ability_mut(a).own.get_mut::<Granted>().spells += 1;
            // 303CDCC–DE8: SpellOn still sees the previous period.
            if let Some(buffs) = extra {
                self.base.lifetime(b, a, buffs);
                b.change_cooldown(a, b.cooldown(a), true, false);
            }
        }
        success
    }
}

impl AbilityClass for ActiveBuff {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Granted::default());
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    /// GetActiveBuffs 303BA34: a projectile that a behaviour beside it emits takes them to whom it hits.
    fn active_buffs(&self, _: &BattleController, _: &AbilityRef) -> BuffList {
        self.buffs.clone()
    }
    fn allows_no_target(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    fn pre_delay(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        self.pre
    }
    fn escape_time(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        self.escape
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, id, data);
        self.lifetime(b, a, &self.buffs);
        b.ability_mut(a).own.get_mut::<Granted>().spells = 0; // 303CC90
    }
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        let state = b.ability_mut(a).own.get_mut::<Granted>();
        state.instances.clear(); // 303C008
        state.spells = 0; // 303CE68
    }
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Granted>().lifetime
    }
    // 303B8CC: _enableUpdateCooldown also changes the lifetime read by the next reset.
    fn update_cooldown(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        period: Fp,
        wait: bool,
        keep: bool,
    ) {
        self.base.update_cooldown(b, a, period, wait, keep);
        if self.duration {
            b.ability_mut(a).own.get_mut::<Granted>().lifetime = period;
        }
    }
    fn affecting(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.base.affecting(b, a) || !b.ability(a).cooldown.ready()
    }
    fn wait_predelay(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        if self.casting {
            self.base.wait_predelay(b, a)
        } else {
            wait_for_fixed_seconds_fp(Fp::from(0))
        }
    }
    fn wait_postdelay(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        if !self.casting {
            return wait_for_fixed_seconds_fp(Fp::from(0));
        }
        if !self.early {
            return self.base.wait_postdelay(b, a);
        }
        let me = a.clone();
        wait_while_for_fixed_seconds_fp(move |b| any(b, &me), b.post_delay(a))
    }
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        if self.update_on_spell {
            self.lifetime(b, a, &self.buffs);
        }
        Self::grant(b, a, &self.buffs)
    }
    /// 303B6A8: its buffs are only marked (274E864). What their finish does waits for the next look at the list.
    fn stop_affect(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.stop_affect(b, a);
        let granted = std::mem::take(&mut b.ability_mut(a).own.get_mut::<Granted>().instances);
        for buff in granted {
            b.remove_buff(buff);
        }
        b.finish_cast(a, FinishReason::Normal, true);
        b.reset_cooldown(a, false);
    }
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        if self.early && !b.ability(a).cast.active && b.affecting(a) && !any(b, a) {
            b.reset_cooldown(a, false);
        }
    }
}
