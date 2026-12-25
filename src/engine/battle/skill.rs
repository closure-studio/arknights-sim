use super::BattleController;
use super::attack::{Aim, End};
use crate::engine::{Fp, InstanceId, Modifier, ObjectPtr};
use crate::entity::{AbilityId, Casting, Character, Replacement, Skill, StateMachine};
use crate::trace::Event;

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
    fn replace_attack(&mut self, id: InstanceId, by: Replacement) -> bool {
        let paid = self.pay(id);
        if paid {
            self.unit_mut(id).replace_attack(by);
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
            let affects = c.unit.affects(skill.ability(&c.unit));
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
        let frame = self.fixed_frame_cnt();
        let unit = self.unit_mut(id);
        let Some(trigger) = by.trigger else {
            return;
        };
        if unit.abilities[by.ability.0].cast.is_some()
            || !unit.triggers[trigger.0].ticker.due(frame)
        {
            return;
        }
        let selector = self.unit(id).triggers[trigger.0].selector.clone();
        let found = self.select(id, &selector);
        // A replacement that waits for its attack is not paid for again (2A7014C).
        let waits = self.unit(id).replacement.is_some();
        if !found.is_empty() && !waits && self.skill_available(id) {
            self.replace_attack(id, by);
        }
    }

    /// ReplacementSkill.OnBeforeAttack 2A6FBF0: a charged skill replaces the attack that is about to
    /// start, `ability` on `targets`. Without a trigger it takes the first of them; with one it needs a
    /// target of its own, which that searches for now, due or not. Returns what starts.
    pub(super) fn before_attack(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        targets: Vec<InstanceId>,
    ) -> (AbilityId, Vec<InstanceId>) {
        let Some(&mut Skill {
            cast: Casting::Attack(by),
            ..
        }) = self.skill(id)
        else {
            return (ability, targets);
        };
        if ability == by.ability || !self.skill_available(id) {
            return (ability, targets);
        }
        let mut own = None;
        if let Some(trigger) = by.trigger {
            let frame = self.fixed_frame_cnt();
            // Search(true) 2B47030 asks the ticker for its next period, which that refuses while it
            // is not ready (29CD694).
            self.unit_mut(id).triggers[trigger.0].ticker.due(frame);
            let selector = self.unit(id).triggers[trigger.0].selector.clone();
            let found = self.select(id, &selector);
            if found.is_empty() {
                return (ability, targets);
            }
            own = Some(found);
        }
        // The attack goes on if the skill can not be paid for (2A6FDA0-FE00).
        if !self.replace_attack(id, by) {
            return (ability, targets);
        }
        let mut targets = own.unwrap_or(targets);
        targets.truncate(1);
        (by.ability, targets)
    }

    /// The end of a cast of `ability` for the skill of its operator, once its cooldown is settled.
    pub(super) fn after_attack(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        let Some(&mut Skill {
            cast: Casting::Attack(by),
            ..
        }) = self.skill(id)
        else {
            return;
        };
        // CancelAfterAttack 2A70370.
        if ability == by.ability {
            // OnCastFinish 2A704C4: only a target that is gone before the spell gives the SP back.
            if reason == End::Lost {
                self.refund_skill(id);
            }
            self.unit_mut(id).restore_attack();
            self.update_recovery(id);
        }
        // So one that waits for the end of this attack follows it at once.
        self.unit_mut(id).abilities[by.ability.0]
            .cooldown
            .make_ready();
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
        if !c.unit.ready(ability) {
            return false;
        }
        let enters = match &skill.cast {
            &Casting::Buff { enters, .. } => enters,
            Casting::Strike { selector, .. } => selector.is_some(),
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
        let (selector, aimed) = match &skill.cast {
            Casting::Strike { selector, aimed } => (selector.clone(), *aimed),
            _ => (None, false),
        };
        let mut input = None;
        if let Some(selector) = selector.as_ref().filter(|_| aimed) {
            // Its trigger searches now, due or not (2A62A7C, 2B47114).
            input = self.select(id, selector).first().copied();
            if input.is_none() {
                // 2A62CD4-D44.
                return false;
            }
        }
        let cast = if let Some(selector) = selector {
            let input = input.map(|target| ObjectPtr::new(self, target));
            self.start_cast(id, ability, Aim::AtEvent(selector, input), false, None)
        } else {
            self.cast_directly(id, ability, false, None)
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
        if let Some(ability) = self.unit(id).strike {
            self.interrupt_cast(id, ability);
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
        if c.unit.affects(ability) {
            self.stop_affect(id, ability);
        }
    }

    /// Nodes.ClearCharacterSp 3330C8C: it loses the SP that it has, and the first point takes a whole period.
    pub(crate) fn clear_sp(&mut self, id: InstanceId, force: bool) {
        self.change_own_sp(id, -self.unit(id).sp.value(), force);
        self.unit_mut(id).sp.restart();
    }
}
