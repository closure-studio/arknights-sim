use super::BattleController;
use super::ability::{AttackHook, Channel};
use crate::engine::{Fp, InstanceId, Modifier, ObjectPtr};
use crate::entity::{
    AbilityRef, Casting, Character, FinishReason, Replaced, Replacement, Skill, StateMachine,
};
use crate::trace::Event;
use std::sync::Arc;

impl BattleController {
    /// `None` for an enemy and for an operator without a skill.
    fn skill(&mut self, id: InstanceId) -> Option<&mut Skill> {
        if self.is_enemy(id) {
            return None;
        }
        self.character_mut(id).skill.as_mut()
    }

    /// BasicSkill.ReduceSp 2A52138, of which the operator can hear and which it can refuse. Returns whether it
    /// has been paid for.
    fn pay(&mut self, id: InstanceId) -> bool {
        let sp = self.unit(id).sp.value().raw_value();
        let cost = self
            .skill(id)
            .expect("only a skill is paid for")
            .config
            .cost;
        let paid = self.change_own_sp(id, -Fp::from(cost), false);
        if paid {
            let uid = self.instance_uid(id);
            self.record(Event::Skill { uid, sp });
        }
        paid
    }

    /// ReplacementSkill._RecoverSp 2A705EC and CastSkill._RecoverSp 2A62E94: a cast that has lost its target
    /// gives back what the skill of `id` costs, which no flag stops.
    pub(super) fn refund_skill(&mut self, id: InstanceId) {
        let cost = self.skill(id).expect("its cast has ended").config.cost;
        self.change_own_sp(id, Fp::from(cost), true);
    }

    /// A modifier of its own SP.
    fn change_own_sp(&mut self, id: InstanceId, change: Fp, force: bool) -> bool {
        let own = ObjectPtr::new(self, id);
        self.apply_modifier(id, &mut Modifier::sp(change, Some(own), own), force)
    }

    /// BasicSkill.IsAvailable 2A50878, for an operator that is on the field.
    fn skill_available(&mut self, id: InstanceId) -> bool {
        let unit = self.unit(id);
        // ownerNotInAbnormalState 2A4DEF0.
        let (able, sp) = (unit.can_use_ability(), unit.sp.value());
        able && self.skill(id).is_some_and(|skill| skill.charged(sp))
    }

    /// ReplacementSkill.DoCast 2A70078 and ApplyModification 2A70188: the skill of `id`, if it can be paid for,
    /// puts its attack `by` in place of the one of the mode. Returns whether it does.
    pub(crate) fn replace_attack(&mut self, id: InstanceId, by: Replacement) -> bool {
        let paid = self.pay(id);
        if paid {
            let unit = self.unit(id);
            let ability = unit.parts[by.ability.0].clone();
            let trigger = by.trigger.map(|t| unit.triggers[t.0].clone());
            self.register_replacement(id, Replaced { ability, trigger });
            self.cast_succeeds(id);
        }
        paid
    }

    /// BasicSkill.OnCastSucceed 2A5271C, the last step of a cast: it has been paid for and, if it replaces an
    /// attack, is registered (2A4EECC-2A4EEF4).
    fn cast_succeeds(&mut self, id: InstanceId) {
        let skill = self.skill(id).expect("it has been cast");
        if !skill.config.recovers_during_effect {
            self.stop_sp(id, true);
        }
    }

    /// BasicSkill.UpdateSpRecovery 2A58F3C, at the end of each update of the operator, so after its SP have
    /// recovered (2A52CC4), and when its attack goes back (2A6F1B8).
    fn update_recovery(&mut self, id: InstanceId) {
        let c = self.character(id);
        let skill = c.skill.as_ref().expect("whoever asks has one");
        if !skill.config.recovers_during_effect {
            let affects = self.affecting(&skill.ability(&c.unit));
            self.stop_sp(id, affects);
        }
    }

    /// BasicSkill.Tick 2A56FA8, which ends the update of an operator, in BORN and in STUN too.
    pub(crate) fn tick_skill(&mut self, id: InstanceId) {
        if self.character(id).skill.is_none() {
            return;
        }
        self.update_recovery(id);
        let Some(skill) = &self.character(id).skill else {
            return;
        };
        match &skill.cast {
            // CastSkill.OnTick 2A53534.
            Casting::Buff {
                automatic: true, ..
            } => {
                self.use_skill(id);
            }
            Casting::Buff { .. } | Casting::Strike { .. } => {}
            &Casting::Attack(by) => self.tick_attack_skill(id, by),
        }
    }

    /// NextAttackOrCombatSkill.DoTick 2A6F26C: a skill with a trigger does not wait for an attack.
    /// The trigger searches in each update without a cast of the skill, whether it is charged or not.
    fn tick_attack_skill(&mut self, id: InstanceId, by: Replacement) {
        let Some(trigger) = by.trigger else {
            return;
        };
        if self.ability(&self.unit(id).parts[by.ability.0]).cast.active {
            return;
        }
        let trigger = self.unit(id).triggers[trigger.0].clone();
        let found = self.search_trigger(&trigger, false);
        // A replacement that waits for its attack is not paid for again (2A7014C).
        let waits = self.unit(id).replacement.is_some();
        if found && !waits && self.skill_available(id) {
            self.replace_attack(id, by);
        }
    }

    pub(crate) fn init_skill_ability(&mut self, id: InstanceId) {
        let Some(skill) = self.character(id).skill.clone() else {
            return;
        };
        let a = skill.ability(self.unit(id));
        let t = match skill.cast {
            Casting::Attack(by) => by.trigger,
            Casting::Strike { trigger, .. } => trigger,
            Casting::Buff { .. } => None,
        };
        if let Some(t) = t {
            let t = self.unit(id).triggers[t.0].clone();
            self.reset_trigger(&t, &self.targeting(&a));
        }
        if let Casting::Attack(by) = skill.cast {
            self.unit_mut(id).attack_hooks.skill = Some(Arc::new(by));
        } else {
            self.attach_ability(&a, id, self.unit(id).dummy);
        }
    }

    /// CastSkill.UseSkill 2A63028, by an operation (26DD0A0, 2B5FE18) or by itself. Returns whether that
    /// is done with; if not, nothing has changed. An aimed one that finds no target has still been in
    /// SKILL and ended the attack, but it casts and costs nothing.
    pub(super) fn use_skill(&mut self, id: InstanceId) -> bool {
        // 26DD1C8, 2A53308, 2A53820.
        if !self.alive(id) || !self.skill_available(id) {
            return false;
        }
        let c = self.character(id);
        let skill = c.skill.as_ref().expect("it is available");
        let ability = skill.ability(&c.unit);
        // 2688E94.
        if !self.ready(&ability) {
            return false;
        }
        let enters = match &skill.cast {
            &Casting::Buff { enters, .. } | &Casting::Strike { enters, .. } => enters,
            Casting::Attack(_) => unreachable!("a replacement casts by itself"),
        };
        if enters {
            self.request_state(id, Character::SKILL);
            return true;
        }
        self.cast_skill(id)
    }

    /// SkillState._DoStartSkill 2B74818, as the operator enters SKILL. A cast that fails ends the state.
    pub(crate) fn start_skill(&mut self, id: InstanceId) {
        if !self.cast_skill(id) {
            self.request_state(id, StateMachine::DEFAULT);
        }
    }

    /// CastSkill.DoCast 2A627E8, for a skill that is available. Returns whether it has been cast.
    fn cast_skill(&mut self, id: InstanceId) -> bool {
        let c = self.character(id);
        let skill = c.skill.as_ref().expect("it is available");
        let ability = skill.ability(&c.unit);
        let owner = ObjectPtr::new(self, id);
        let finish: crate::entity::Finished = Arc::new(move |b, _, reason, _| {
            let Some(id) = owner.lock(b) else { return };
            if reason == FinishReason::TargetDead {
                b.refund_skill(id);
            }
            if reason != FinishReason::Interrupted && b.character(id).state() == Character::SKILL {
                b.request_state(id, StateMachine::DEFAULT);
            }
        });
        let cast = if let Casting::Strike {
            enters: true,
            trigger,
            searches,
            needs,
        } = skill.cast
        {
            let input = trigger.and_then(|trigger| {
                if searches {
                    // Due or not (2A62A7C, 2B47114).
                    let t = self.unit(id).triggers[trigger.0].clone();
                    self.search_trigger(&t, true);
                    self.trigger_target(&t)
                } else {
                    self.trigger_target(&self.unit(id).triggers[trigger.0])
                }
            });
            if needs && input.is_none() {
                // 2A62CD4-D44.
                return false;
            }
            self.cast_on(&ability, input, Some(finish), false)
        } else {
            self.cast_direct(&ability, Some(finish), false)
        };
        if cast {
            // It has been cast, whether or not it can be paid for (2A62D64).
            self.pay(id);
            self.cast_succeeds(id);
        }
        cast
    }

    /// BasicSkill.OnOwnerFinish 2A511D4.
    pub(crate) fn finish_skill(&mut self, id: InstanceId) {
        self.stop_skill(id);
        self.stop_sp(id, false);
    }

    /// Ends the cast, if one still runs. The effect goes on (`_stopAffectOnInterrupt` is 0).
    pub(crate) fn stop_skill(&mut self, id: InstanceId) {
        if let Some(key) = self.unit(id).combat.strike {
            self.interrupt_ability(&self.unit(id).parts[key.0].clone());
        }
    }

    /// Nodes.InterruptCharacterSkill 31D7F24 without any of its flags: while the skill has an effect,
    /// its ability loses that at once.
    pub(crate) fn interrupt_skill(&mut self, id: InstanceId) {
        let c = self.character(id);
        let Some(skill) = &c.skill else {
            return;
        };
        let ability = skill.ability(&c.unit);
        if self.affecting(&ability) {
            self.stop_affect(&ability);
        }
    }

    /// Nodes.ClearCharacterSp 3330C8C: it loses the SP that it has, and the first point takes a whole period.
    pub(crate) fn clear_sp(&mut self, id: InstanceId, force: bool) {
        self.change_own_sp(id, -self.unit(id).sp.value(), force);
        self.unit_mut(id).sp.restart();
    }
}

impl AttackHook for Replacement {
    fn before(&self, b: &mut BattleController, id: InstanceId, _: Channel, a: &AbilityRef) -> bool {
        if a != &b.unit(id).parts[self.ability.0] && b.skill_available(id) {
            let ready = self.trigger.is_none_or(|t| {
                let t = b.unit(id).triggers[t.0].clone();
                b.search_trigger(&t, true)
                    && (!b.trigger(&t).class.aims() || b.trigger_target(&t).is_some())
            });
            if ready {
                b.replace_attack(id, *self);
            }
        }
        true
    }
    fn after(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        a: &AbilityRef,
        reason: FinishReason,
    ) {
        let own = b.unit(id).parts[self.ability.0].clone();
        if a == &own {
            if reason == FinishReason::TargetDead {
                b.refund_skill(id);
            }
            b.unregister_replacement(id, a);
            b.update_recovery(id);
        }
        b.ability_mut(&own).cooldown.make_ready();
    }
}
