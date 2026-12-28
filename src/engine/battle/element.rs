//! What a unit has beside its HP: the shield, and the elements with their break (chapter 13 of
//! P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::modifier::{CancelReason, Modifier};
use crate::engine::{Arg, BuffEvent, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::entity::{
    AbilityBuff, Attribute, BattleSide, ELEMENTS, Element, ElementBreak, Flag, Provider,
};
use crate::trace::Event;
use std::sync::Arc;

impl BattleController {
    /// Character.UpdateMaxEs 2B6EF90: how much shield it can have, as a share of its maximum HP, which it can
    /// set for no other unit (3216E28). That of an EnemyGiantBoss is always all of them (2BA258C). What it has
    /// stays until the next write.
    pub(crate) fn set_max_es(&mut self, id: InstanceId, ratio: Fp) -> bool {
        let operator = !self.is_enemy(id);
        if operator {
            self.unit_mut(id).max_es_ratio = ratio;
        }
        operator
    }

    /// set_maxMinusHpRatio 27B3530: how much HP it can owe, in the same way.
    pub(crate) fn set_max_minus_hp(&mut self, id: InstanceId, ratio: Fp) {
        self.unit_mut(id).max_minus_hp_ratio = ratio;
    }

    /// SetEsInternal 27B2E28. Whatever it writes, less than before too, is told if any is there.
    pub(super) fn set_es(&mut self, id: InstanceId, es: Fp) {
        if !self.alive(id) {
            return;
        }
        let (uid, before) = (self.instance_uid(id), self.unit(id).es);
        let most = self.max_es(id);
        let unit = self.unit_mut(id);
        unit.es = es.min(most).max(Fp::from(0));
        if unit.es.above(Fp::from(0)) {
            self.raise(BuffEvent::EsOverZero, id, Layer::default());
        }
        let after = self.unit(id).es;
        if after != before {
            self.record(Event::Es {
                uid,
                before: before.raw_value(),
                after: after.raw_value(),
            });
        }
    }

    /// NewElementDamageModifierAfterCalculate 29D17B8: a neutral `target` takes none (2BF8F94).
    pub(crate) fn element_damage(
        &self,
        value: Fp,
        element: Element,
        source: Option<InstanceId>,
        target: InstanceId,
    ) -> Modifier {
        let source = source.map(|id| ObjectPtr::new(self, id));
        let own = ObjectPtr::new(self, target);
        let mut modifier = Modifier::element_damage(value, element, source, own);
        if self.unit(target).side == BattleSide::Neutral {
            modifier.cancel(CancelReason::Unhurtable);
        }
        modifier
    }

    /// OnTakeEPDamage 27C1978.
    pub(super) fn take_element_damage(
        &mut self,
        id: InstanceId,
        modifier: &mut Modifier,
        force: bool,
    ) {
        if !force {
            if self.unit(id).has(Flag::ElementFreeAll) {
                modifier.cancel(CancelReason::None);
            }
            if self.is_unhurtable(id, modifier) {
                modifier.cancel(CancelReason::Unhurtable);
            }
        }
        self.raise_modifier(BuffEvent::TakeEpDamage, id, modifier);
    }

    /// SetEpInternal 27BDFF4. The buffs only hear that nothing is to be left (27BE174), whether or not the unit
    /// recovers from a break.
    pub(super) fn set_ep(&mut self, id: InstanceId, element: Element, ep: Fp, force: bool) {
        if !force && !self.alive(id) {
            return;
        }
        let (uid, before) = (self.instance_uid(id), self.unit(id).ep.left(element));
        let zero = Fp::from(0);
        if ep.at_most(zero) {
            self.raise(BuffEvent::BeforeTrySetEpZero, id, Layer::default());
        }
        let ep = ep.min(self.max_ep(id)).max(zero);
        let unit = self.unit_mut(id);
        unit.ep.set(element, ep);
        if ep.at_most(zero) {
            unit.ep.set(element, zero);
            self.break_element(id, element);
        }
        let after = self.unit(id).ep.left(element);
        if after != before {
            self.record(Event::Ep {
                uid,
                element: element as u8,
                before: before.raw_value(),
                after: after.raw_value(),
            });
        }
    }

    /// SetAllEpInternal 27BDEA0 by force, as the recovery from a break does it.
    fn set_all_ep(&mut self, id: InstanceId, ep: Fp) {
        for element in ELEMENTS {
            self.set_ep(id, element, ep, true);
        }
    }

    /// Entity._UpdateEpRecovery 27BF4FC, without a modifier.
    pub(super) fn recover_ep(&mut self, id: InstanceId, dt: Fp) {
        self.unit_mut(id).ep.timer.update(dt);
        while self.unit_mut(id).ep.timer.next() {
            for element in ELEMENTS {
                let ep = self.unit(id).ep.left(element) + Fp::from(1);
                self.set_ep(id, element, ep, false);
            }
        }
    }

    /// EPController.OnElementBreak 27C7870. One that recovers does not break again.
    fn break_element(&mut self, id: InstanceId, element: Element) {
        let run = Arc::clone(&self.running_game().run);
        let Some(row) = run.stage.breaks.get(&element) else {
            return;
        };
        if self.unit(id).ep.recovering {
            return;
        }
        // Basic attacks can exhaust EP without a node that loaded the break's buff templates.
        if let Some(key) = row.buffs.iter().find(|k| !run.breaks.contains_key(*k)) {
            self.refuse_action(super::BattleError::ElementBreak {
                frame: self.fixed_frame_cnt(),
                key: key.clone(),
            });
            return;
        }
        // 27C7AA4.
        let ally = !self.is_enemy(id) && self.unit(id).side == BattleSide::Ally;
        let seconds = if ally { row.ally } else { row.other };
        self.unit_mut(id).ep.element = Some(element);
        self.raise(BuffEvent::BeforeEpBreakStart, id, Layer::default());
        // _CreateBrokenBuff 27C746C: nobody is the source.
        let board = Arc::new(ElementBreak::board(seconds));
        self.unit_mut(id).ep.buffs.clear();
        for key in &row.buffs {
            let given = AbilityBuff {
                data: Arc::clone(&run.breaks[key]),
                board: Arc::clone(&board),
            };
            let buff = self.new_buff(id, None, &given, None);
            self.unit_mut(id).ep.buffs.extend(buff);
        }
        // _StartEPRecovery 27C76D8.
        let ep = &mut self.unit_mut(id).ep;
        (ep.total, ep.elapsed) = (Fp::from_float(seconds), Fp::from(0));
        self.set_recovering(id, true);
        self.set_all_ep(id, Fp::from(0));
        if self.unit(id).ep.total <= Fp::from(0) {
            self.end_recovery(id);
        }
    }

    /// set_isInBreakRecovery 27C6A38: nothing hurts the elements meanwhile.
    fn set_recovering(&mut self, id: InstanceId, on: bool) {
        if self.unit(id).ep.recovering == on {
            return;
        }
        if !on {
            self.raise(BuffEvent::BeforeEpBreakFinish, id, Layer::default());
        }
        self.unit_mut(id).ep.recovering = on;
        self.give_flags(id, Provider::EpBreak, &[Flag::ElementFreeAll], on);
        let (all, own) = match on {
            true => (UnitEvent::EpBreakStart, BuffEvent::EpBreakStart),
            false => (UnitEvent::EpBreakFinish, BuffEvent::EpBreakFinish),
        };
        let element = self.unit(id).ep.element;
        self.emit(all, id, element.map_or(Arg::Nothing, Arg::Element));
        self.raise(own, id, Layer::default());
        if !on {
            // They end by themselves.
            self.unit_mut(id).ep.buffs.clear();
        }
    }

    /// EPController.OnTick 27C6E38.
    pub(super) fn tick_break(&mut self, id: InstanceId, dt: Fp) {
        let unit = self.unit(id);
        if unit.ep.recovering && unit.ep.total > Fp::from(0) {
            let passed = dt * unit.get(Attribute::EpBreakRecoverSpeed);
            let ep = &mut self.unit_mut(id).ep;
            ep.elapsed = ep.elapsed + passed;
            self.refresh_recovery(id);
        }
    }

    /// 27C6F9C-704C, and _RefreshEpRecoverAfterCooldownReduced 27C725C.
    fn refresh_recovery(&mut self, id: InstanceId) {
        let ep = &self.unit(id).ep;
        if ep.elapsed < ep.total {
            self.set_all_ep(id, self.max_ep(id) * (ep.elapsed / ep.total));
        } else {
            self.end_recovery(id);
        }
    }

    fn end_recovery(&mut self, id: InstanceId) {
        self.set_all_ep(id, self.max_ep(id));
        self.unit_mut(id).ep.clear_times();
        self.set_recovering(id, false);
    }

    /// EPController.OnFinish 27C6D48. Its times are still there for those that hear of the end (27C6DC0).
    pub(super) fn stop_recovery(&mut self, id: InstanceId) {
        self.set_recovering(id, false);
        self.unit_mut(id).ep.clear_times();
    }

    /// EPController.ReduceEpBreakCooldownDuration 27C7054: the buffs of the break lose the `seconds` too, the
    /// last one first. Returns whether the unit recovers.
    pub(crate) fn reduce_break(&mut self, id: InstanceId, seconds: Fp) -> bool {
        let zero = Fp::from(0);
        if !self.unit(id).ep.recovering || seconds <= zero {
            return false;
        }
        for at in (0..self.unit(id).ep.buffs.len()).rev() {
            let buff = self.unit(id).ep.buffs.get(at).copied();
            let Some(buff) = buff.filter(|&buff| self.has_buff(buff)) else {
                continue;
            };
            if self.unit_mut(id).buffs.shorten(buff.uid, seconds) {
                self.unstack_buff(buff, 1, true, true);
            }
        }
        // The end of one can have ended the recovery (27C72D0).
        let ep = &mut self.unit_mut(id).ep;
        if ep.recovering {
            ep.total = (ep.total - seconds).max(zero);
            self.refresh_recovery(id);
        }
        true
    }
}
