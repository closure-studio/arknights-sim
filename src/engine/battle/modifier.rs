use super::{BattleController, Reason};
use crate::engine::context::{AttackInfo, Layer};
use crate::engine::modifier::{CancelReason, Modifier, TargetType};
use crate::engine::{BattleEvent, BuffEvent, Flag, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::entity::{Base, Content, DamageType, HitBuff};
use crate::stage::SpSource;
use crate::trace::Event;
use std::sync::Arc;

/// What a write of the HP (27BD378) leaves out.
#[derive(Clone, Copy, Default)]
pub(super) struct HpSwitches {
    /// Nothing can keep the unit alive, neither a buff nor a flag.
    pub force: bool,
    /// Its end tells of no killer (27C0110).
    pub no_source: bool,
}

impl BattleController {
    /// A hit on `target`. `source` is `None` for a unit that is no object any more, and `atk` the
    /// attack that it had when it struck or launched.
    pub(crate) fn deal(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        content: &Content,
    ) {
        // The list of the attachments of a source that has left is empty (93-p56b battle 0, F1699).
        let left = source.is_none_or(|id| !self.alive_or_reborn(id));
        for HitBuff { buff, attached } in content.buffs.iter() {
            if !(*attached && left) {
                self.new_buff(target, source, buff);
            }
        }
        let mut modifier = self.hit(source, target, atk, content);
        self.apply_modifier(target, &mut modifier, false);
    }

    /// The modifier that a hit makes, by the services of BattleUtil.
    pub(crate) fn hit(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        content: &Content,
    ) -> Modifier {
        let atk = match content.base {
            Base::Current => source.map_or(atk, |id| self.unit(id).atk()),
            Base::Launch { .. } => atk,
            Base::TargetMaxHp => self.unit(target).max_hp(),
        };
        let mut info = AttackInfo::new(atk, content.damage, content.scale);
        let own = ObjectPtr::new(self, target);
        if content.damage == DamageType::Heal {
            // CalculateHeal 2735C0C, of which no buff hears (2735CB0-CC).
            let value = self.unit(target).calculate(&info, None);
            return Modifier::heal(value, source.map(|id| ObjectPtr::new(self, id)), own);
        }
        let by = match content.base {
            Base::Launch { sourced } => {
                // CalculateCachedAtkDamageFromProjectile 2BF8A2C forgets the source only after its event.
                if let Some(source) = source {
                    let event = BuffEvent::CalculateCachedProjectileDamage;
                    self.raise_attack(event, source, target, &mut info);
                }
                source.filter(|_| sourced)
            }
            Base::Current | Base::TargetMaxHp => source,
        };
        let hears = !matches!(content.base, Base::Launch { .. });
        let value = self.calculate_damage(by, target, &mut info, hears);
        if hears && by.is_some() {
            // CalculateDamageBySource 2BF8654 does it again for the bare attack (2BF87F8). Only the user
            // interface reads the result, originValue.
            let mut bare = AttackInfo::new(atk, content.damage, Fp::from(1));
            self.raise_attack(BuffEvent::BeingCalculateDamage, target, target, &mut bare);
        }
        Modifier::damage(value, &info, by.map(|id| ObjectPtr::new(self, id)), own)
    }

    /// BattleFormula.CalculateDamage 2734A9C, of which the `target` hears, and the `source` if it `hears`.
    pub(super) fn calculate_damage(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        info: &mut AttackInfo,
        hears: bool,
    ) -> Fp {
        let hearer = source.filter(|_| hears);
        if let Some(source) = hearer {
            self.raise_attack(BuffEvent::CalculateDamage, source, target, info);
        }
        self.raise_attack(BuffEvent::BeingCalculateDamage, target, target, info);
        let by = source.map(|id| self.unit(id));
        let value = self.unit(target).calculate(info, by);
        if let Some(source) = hearer {
            self.raise_attack(BuffEvent::AfterCalculateDamage, source, target, info);
        }
        value
    }

    /// The buffs of `owner` hear of `event` of an attack on `target`, which can change `info`.
    fn raise_attack(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        target: InstanceId,
        info: &mut AttackInfo,
    ) {
        let given = Layer {
            target: Some(ObjectPtr::new(self, target)),
            atk_info: *info,
            ..Layer::default()
        };
        *info = self.raise(event, owner, given).atk_info;
    }

    /// Entity.ApplyModifier 27A9F3C, the only way in for a change of the unit `id`. To `force` it only
    /// passes over what of the unit would cancel it. Returns whether it has been written, which can still
    /// have changed nothing.
    pub(crate) fn apply_modifier(
        &mut self,
        id: InstanceId,
        modifier: &mut Modifier,
        force: bool,
    ) -> bool {
        let (before, amount) = (self.unit(id).hp, modifier.value());
        let applied =
            self.admit_modifier(id, modifier, force) && self.write_modifier(id, modifier, force);
        // Read again (27AA23C).
        if applied && !modifier.has(Modifier::SKIP_MODIFIER_EVENT) {
            self.applied_modifier(id, modifier);
        }
        self.record_modifier(id, before, amount, modifier, applied);
        applied
    }

    /// What it does before the write. Returns whether it comes to that.
    fn admit_modifier(&mut self, id: InstanceId, modifier: &mut Modifier, force: bool) -> bool {
        if !self.alive(id) || modifier.is_cancelled() {
            return false;
        }
        // Whoever takes its place meanwhile hears of nothing before the write (27AA068).
        let source = modifier.source;
        if modifier.has(Modifier::SKIP_MODIFIER_EVENT) {
            // OnApplyingSkippedModifer 27C12F8.
            if modifier.has(Modifier::SKIP_MODIFIER_CONSIDER_UNHURTABLE)
                && self.is_unhurtable(id, modifier)
            {
                modifier.cancel(CancelReason::None);
            }
            self.raise_modifier(BuffEvent::ApplyingSkippedModifier, id, modifier);
        } else {
            self.raise_modifier(BuffEvent::BeforeApplyingModifier, id, modifier);
            if modifier.is_cancelled() && modifier.cancel_reason() == CancelReason::Interrupt {
                return false;
            }
            if let Some(source) = source.and_then(|source| source.lock(self)) {
                self.output_modifier(source, modifier);
            }
            // _OnApplyingModifier 27C10CC. What it is now counts, each time.
            self.raise_modifier(BuffEvent::ApplyingModifier, id, modifier);
            if modifier.is_damage() {
                self.take_damage(id, modifier, force);
            }
            if modifier.is_heal() {
                // OnTakeHeal 27C186C, of which no buff hears.
                if !force && self.unit(id).has(Flag::HealFree) {
                    modifier.cancel(CancelReason::None);
                }
                self.emit_modifier(UnitEvent::TakeHeal, id, modifier);
            }
            if modifier.is_element_damage() {
                self.take_element_damage(id, modifier, force);
            }
        }
        if modifier.is_cancelled() {
            return false;
        }
        if let Some(source) = source.and_then(|source| source.lock(self)) {
            self.raise_modifier(BuffEvent::BeforeTargetApplyModifier, source, modifier);
        }
        let mode = Arc::clone(&self.mode);
        mode.on_entity_apply_modifier(self, id, modifier)
    }

    /// OnTakeDamage 27C4568. It goes on for one that something has cancelled, but not for a target that has
    /// disappeared (27C461C).
    fn take_damage(&mut self, id: InstanceId, modifier: &mut Modifier, force: bool) {
        if self.unit(id).disappeared {
            modifier.cancel(CancelReason::None);
            return;
        }
        if !force && self.is_unhurtable(id, modifier) {
            modifier.cancel(CancelReason::Unhurtable);
        }
        // SpController.OnTakeDamage 27C6298.
        if !modifier.is_cancelled() && !modifier.ignore_for_sp {
            self.gain_sp(id, SpSource::Hit);
        }
        self.raise_modifier(BuffEvent::TakeDamage, id, modifier);
        let mode = Arc::clone(&self.mode);
        mode.on_finalize_entity_damage(self, id, modifier);
        self.emit_modifier(UnitEvent::TakeDamage, id, modifier);
    }

    /// IsUnhurtableWithModifier 27C0D44: only one that is invincible can be, but not by its sleep alone if
    /// the modifier hurts a sleeper. One that has disappeared always is.
    pub(super) fn is_unhurtable(&self, id: InstanceId, modifier: &Modifier) -> bool {
        let unit = self.unit(id);
        // IsStillTargetFreeWithImmuneFlag 27B5530.
        let hidden = || !self.located(id) || unit.disappeared || unit.is_target_free_awake();
        let hurts = modifier.has(Modifier::DAMAGE_CAN_HURT_SLEEPING_ENTITY);
        unit.invincible() && (!hurts || hidden())
    }

    /// DoApplyModifier 27C2260. Returns whether it is one for a unit that takes it.
    fn write_modifier(&mut self, id: InstanceId, modifier: &mut Modifier, force: bool) -> bool {
        match modifier.target_type() {
            TargetType::Hp => {
                let zero = Fp::from(0);
                let unit = self.unit(id);
                let (before, es, mut change) = (unit.hp, unit.es, modifier.final_delta());
                let over = before + change - unit.max_hp();
                if change < zero && es > zero {
                    // 27C2554-F4.
                    let left = es + change;
                    self.set_es(id, left);
                    change = left.min(zero);
                } else if change >= zero
                    && over > zero
                    && modifier.has(Modifier::HEAL_CAN_GENERAL_SHIELD)
                {
                    // All of it still goes on to the HP (27C24C0).
                    self.set_es(id, es + over);
                }
                // Whoever hears of the shield can have changed them (27C2720).
                let mut hp = self.unit(id).hp + change;
                if modifier.has(Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME) {
                    hp = hp.max(Fp::from(1));
                }
                self.set_hp(id, hp, HpSwitches::default(), |_, _| {});
                // With what a buff that has kept it alive has done since (94-p56c #1597980).
                let unit = self.unit(id);
                modifier.real_delta = unit.hp - before + unit.es - es;
                true
            }
            // 27C267C-2704, 27C28B8-930. To force it does not help.
            TargetType::Ep => {
                let elements = modifier.elements();
                if self.unit(id).has(Flag::ElementFreeAll) || elements.is_empty() {
                    return false;
                }
                for element in elements {
                    // _DoApplyEPModifierInternal 27C2950.
                    let before = self.unit(id).ep.left(element);
                    self.set_ep(id, element, before + modifier.final_delta(), force);
                    let change = self.unit(id).ep.left(element) - before;
                    modifier.real_delta = modifier.real_delta + change;
                }
                true
            }
            // 27C2708-289C.
            TargetType::Sp => {
                let unit = self.unit(id);
                if !force && unit.has(Flag::SpModifyStopped) {
                    return false;
                }
                let (before, change) = (unit.sp.value(), modifier.final_delta());
                if force || change < Fp::from(0) || !unit.has(Flag::SpRecoverStopped) {
                    self.set_sp(id, before + change);
                }
                modifier.real_delta = self.unit(id).sp.value() - before;
                true
            }
            TargetType::Cost
            | TargetType::CharacterLimit
            | TargetType::LifePoint
            | TargetType::MaxCost
            | TargetType::TrySetHpZero => false,
        }
    }

    /// OnOutputModifier 27C0FB0, of the `source`.
    pub(super) fn output_modifier(&mut self, source: InstanceId, modifier: &mut Modifier) {
        self.raise_modifier(BuffEvent::OutputModifier, source, modifier);
        if modifier.is_damage() {
            self.raise_modifier(BuffEvent::OutputDamage, source, modifier);
        }
    }

    /// The rows of a modifier as its call ends: one for each of the HP, with those that it began with and
    /// those that it leaves, and one more for any that has not been applied.
    fn record_modifier(
        &mut self,
        id: InstanceId,
        before: Fp,
        amount: Fp,
        modifier: &Modifier,
        applied: bool,
    ) {
        let uid = self.instance_uid(id);
        let source = modifier
            .source
            .map_or(0, |source| source.instance_uid(self));
        if modifier.target_type() == TargetType::Hp {
            self.record(Event::Damage {
                uid,
                source,
                before: before.raw_value(),
                amount: amount.raw_value(),
                delta: modifier.real_delta.raw_value(),
                after: self.unit(id).hp.raw_value(),
            });
        }
        if !applied {
            self.record(Event::Cancel {
                uid,
                source,
                reason: modifier.cancel_reason() as i32,
            });
        }
    }

    /// OnAppliedModifier 27C14C8 of the unit `id`: its target, or the source of one that has no unit. Whoever is
    /// the source now hears of it.
    pub(super) fn applied_modifier(&mut self, id: InstanceId, modifier: &mut Modifier) {
        self.raise_modifier(BuffEvent::AppliedModifier, id, modifier);
        let Some(source) = modifier.source(self) else {
            return;
        };
        if modifier.is_damage() {
            self.raise_modifier(BuffEvent::AfterOutputDamage, source, modifier);
        }
        if modifier.is_heal() {
            self.raise_modifier(BuffEvent::AfterOutputHeal, source, modifier);
        }
        if modifier.is_element_damage() {
            self.raise_modifier(BuffEvent::AfterOutputElementDamage, source, modifier);
        }
    }

    /// The buffs of `owner` hear of `event`, which can change the `modifier` in some, then its pool, and
    /// for some events that of the battle (27C0E4C, 27C0FB0, 27C10CC, 27C14C8, 27C1C94, 27C1F7C).
    pub(crate) fn raise_modifier(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        modifier: &mut Modifier,
    ) {
        let given = Layer {
            modifier: modifier.clone(),
            ..Layer::default()
        };
        *modifier = self.raise(event, owner, given).modifier;
        let (unit, all) = match event {
            BuffEvent::BeforeApplyingModifier => (
                UnitEvent::BeforeApplyingModifier,
                Some(BattleEvent::BeforeApplyingModifier),
            ),
            BuffEvent::ApplyingModifier => (
                UnitEvent::ApplyingModifier,
                Some(BattleEvent::ApplyingModifier),
            ),
            BuffEvent::AppliedModifier => (
                UnitEvent::AppliedModifier,
                Some(BattleEvent::AppliedModifier),
            ),
            BuffEvent::OutputModifier => (UnitEvent::OutputModifier, None),
            BuffEvent::OutputDamage => (UnitEvent::OutputDamage, None),
            BuffEvent::EvadeDamage => (UnitEvent::EvadeDamage, None),
            _ => return,
        };
        self.emit_modifier(unit, owner, modifier);
        if let Some(event) = all {
            let given = Layer {
                modifier: modifier.clone(),
                ..Layer::default()
            };
            self.emit(event, owner, given);
        }
    }

    /// The pool of `owner` hears of `event` with a copy of the `modifier`.
    fn emit_modifier(&mut self, event: UnitEvent, owner: InstanceId, modifier: &Modifier) {
        let given = Layer {
            modifier: modifier.clone(),
            ..Layer::default()
        };
        self.emit(event, owner, given);
    }

    /// SetHpInternal 27BD378: nothing for a unit that is not alive, unless `force`. An `hp` that
    /// leaves nothing is an attempt, of which its buffs hear first. One that is cancelled changes the HP of
    /// that moment by its real delta alone and leaves 1 at least (27BD5E8-610, 27BD974). Then a unit without
    /// HP dies. `written` finds the HP before the write.
    pub(super) fn set_hp(
        &mut self,
        id: InstanceId,
        mut hp: Fp,
        HpSwitches { force, no_source }: HpSwitches,
        written: impl FnOnce(&mut Self, Fp),
    ) {
        if !force && !self.alive(id) {
            return;
        }
        let (zero, one) = (Fp::from(0), Fp::from(1));
        // 27BD4F4: whether it can owe HP instead, which holds for the whole write.
        let owes = !self.unit(id).max_minus_hp().near(zero);
        let (mut cancelled, mut consumer) = (false, None);
        if hp.at_most(zero) {
            let attempt = Modifier::zero_hp(hp - self.unit(id).hp, ObjectPtr::new(self, id));
            let unit = self.unit_mut(id);
            if owes {
                // 27BD630-734.
                let owed = match unit.hp.above(one) {
                    true => -unit.hp,
                    false => unit.minus_hp,
                };
                unit.minus_hp = owed + attempt.value();
            }
            if !owes || unit.minus_hp >= unit.max_minus_hp() {
                let given = Layer {
                    modifier: attempt,
                    ..Layer::default()
                };
                let raised = self.raise(BuffEvent::BeforeTrySetHpZero, id, given);
                consumer = raised.consumer;
                // It saves nobody who owes too much (27BD790), or whom `force` kills (27BD5E4).
                cancelled = !force && !owes && raised.modifier.is_cancelled();
                if cancelled {
                    hp = self.unit(id).hp + raised.modifier.real_delta;
                }
            }
        }
        let unit = self.unit_mut(id);
        // 27BD8C0, 27BD964.
        let undying = !force && unit.has(Flag::Undeadable);
        if owes {
            // 27BD794-950: what it gets pays the debt first.
            if hp.above(unit.hp) {
                let gain = hp - unit.hp;
                hp = unit.hp + (gain - unit.minus_hp).max(zero);
                unit.minus_hp = (unit.minus_hp - gain).max(zero);
            }
            let most = unit.max_minus_hp() - Fp::from(i32::from(undying));
            unit.minus_hp = unit.minus_hp.min(most).max(zero);
        }
        let before = unit.hp;
        let least = Fp::from(i32::from(!force && (cancelled || undying || owes)));
        let max = unit.max_hp();
        unit.hp = hp.min(max).max(least);
        // 27BDA20. It is a comparison of the ratio, for every write.
        if (unit.hp / max).near(one) {
            self.raise(BuffEvent::OwnerHpFull, id, Layer::default());
        }
        let unit = self.unit(id);
        let dies = unit.hp.at_most(zero) || owes && unit.minus_hp >= unit.max_minus_hp();
        if dies {
            self.unit_mut(id).hp = zero;
        }
        written(self, before);
        if dies {
            let uid = self.instance_uid(id);
            self.record(Event::HpZero { uid });
            // Entity.OnHpZero 27C00E8.
            self.raise(BuffEvent::OwnerBeforeDead, id, Layer::default());
            // 27C00F8.
            let reason = match no_source {
                true => Reason::HpZeroWithNoSource,
                false => Reason::HpZero,
            };
            self.finish_me(id, reason);
        }
        // 27BDB24.
        if consumer.is_some() && self.unfinished(id) {
            let given = Layer {
                main_buff: consumer,
                ..Layer::default()
            };
            self.raise(BuffEvent::PostTrySetHpZero, id, given);
        }
    }

    /// Entity._UpdateHpRecovery 27BF374: a write for each point that is due, at full HP too.
    pub(super) fn recover_hp(&mut self, id: InstanceId, dt: Fp) {
        let before = self.unit(id).hp;
        self.unit_mut(id).recovery.update(dt);
        while self.unit_mut(id).recovery.next() {
            let hp = self.unit(id).hp + Fp::from(1);
            self.set_hp(id, hp, HpSwitches::default(), |_, _| {});
        }
        self.record_recovery(id, before);
    }

    /// SetSpInternal 27BDC7C without its switch: nothing for a unit that is not alive.
    fn set_sp(&mut self, id: InstanceId, sp: Fp) {
        if self.alive(id) {
            self.unit_mut(id).sp.set(sp);
        }
    }

    /// SpController.OnTick 27C67AC. SP that are stopped leave the timer alone.
    pub(super) fn recover_sp(&mut self, id: InstanceId, dt: Fp) {
        if self.unit(id).has(Flag::SpRecoverStopped) {
            return;
        }
        let points = self.unit_mut(id).sp.due(dt);
        if points > 0 {
            self.set_sp(id, self.unit(id).sp.value() + Fp::from(points));
        }
    }

    /// The SP for one event of `source`, if the unit gets any for that (27C6298, 27C6500). They are written
    /// without a modifier (27C63F8).
    pub(super) fn gain_sp(&mut self, id: InstanceId, source: SpSource) {
        let unit = self.unit(id);
        let increment = unit.sp.increment(source);
        if let Some(increment) = increment.filter(|_| !unit.has(Flag::SpRecoverStopped)) {
            self.set_sp(id, unit.sp.value() + increment);
        }
    }

    pub(super) fn record_recovery(&mut self, id: InstanceId, before: Fp) {
        let after = self.unit(id).hp;
        if after != before {
            self.record(Event::Recover {
                uid: self.instance_uid(id),
                before: before.raw_value(),
                after: after.raw_value(),
            });
        }
    }
}
