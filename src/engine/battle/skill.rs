use super::BattleController;
use super::attack::{Aim, End};
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{Flag, InstanceId, ObjectPtr};
use crate::entity::{AbilityId, Cancel, Casting, Character, Replacement, Skill};
use crate::stage::SpSource;
use crate::trace::Event;

impl BattleController {
    /// `None` for an enemy and for an operator without a skill.
    fn skill(&mut self, id: InstanceId) -> Option<&mut Skill> {
        if self.is_enemy(id) {
            return None;
        }
        self.character_mut(id).skill.as_mut()
    }

    /// Gives the operator `id` the SP for one event, if its skill gets any for that.
    pub(super) fn gain_sp(&mut self, id: InstanceId, source: SpSource) {
        // 27C6484.
        if self.unit(id).has(Flag::SpRecoverStopped) {
            return;
        }
        if let Some(skill) = self.skill(id) {
            skill.gain(source);
        }
    }

    /// The skill of `id` has had a cast without a target.
    pub(super) fn refund_skill(&mut self, id: InstanceId) {
        self.skill(id).expect("its cast has ended").refund();
    }

    /// BasicSkill.IsAvailable 2A50878, for an operator that is on the field.
    fn skill_available(&mut self, id: InstanceId) -> bool {
        !self.unit(id).stunned() && self.skill(id).is_some_and(|skill| skill.charged())
    }

    /// Pays for a cast, then puts the attack of a replacement in its place (ReplacementSkill.DoCast
    /// 2A70078, 2A70188), then stops the SP.
    fn commit_cast(&mut self, id: InstanceId) {
        // Of the modifier that takes the SP (27AA09C, 27AA114).
        self.raise_modifier(BuffEvent::BeforeApplyingModifier, id, Layer::default());
        self.raise_modifier(BuffEvent::OutputModifier, id, Layer::default());
        let c = self.character_mut(id);
        let skill = c.skill.as_mut().expect("only a skill is paid for");
        let sp = skill.pay().raw_value();
        if let Casting::Attack(by) = skill.cast {
            c.unit.replace_attack(by);
        }
        skill.stop();
        let uid = self.instance_uid(id);
        self.record(Event::Skill { uid, sp });
    }

    /// BasicSkill.Tick 2A56FA8, which ends the update of an operator, in BORN and in STUN too.
    pub(super) fn tick_skill(&mut self, id: InstanceId) {
        let c = self.character_mut(id);
        let Some(skill) = &mut c.skill else {
            return;
        };
        skill.update_recovery(&c.unit);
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
        let found = self.select(id, &self.unit(id).triggers[trigger.0].selector);
        // A replacement that waits for its attack is not paid for again (2A7014C).
        let waits = self.unit(id).replacement.is_some();
        if !found.is_empty() && !waits && self.skill_available(id) {
            self.commit_cast(id);
        }
    }

    /// ReplacementSkill.OnBeforeAttack 2A6FBF0: a charged skill replaces the attack that is about to
    /// start, `ability` on `targets`. Without a trigger it takes the first of them; with one it needs a
    /// target of its own, which that searches for now, due or not. Returns what starts.
    pub(super) fn before_attack(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        mut targets: Vec<InstanceId>,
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
        if let Some(trigger) = by.trigger {
            let frame = self.fixed_frame_cnt();
            // Search(true) 2B47030 asks the ticker for its next period, which that refuses while it
            // is not ready (29CD694).
            self.unit_mut(id).triggers[trigger.0].ticker.due(frame);
            let own = self.select(id, &self.unit(id).triggers[trigger.0].selector);
            if own.is_empty() {
                return (ability, targets);
            }
            targets = own;
        }
        targets.truncate(1);
        self.commit_cast(id);
        (by.ability, targets)
    }

    /// The end of a cast of `ability` for the skill of its operator, once its cooldown is settled.
    pub(super) fn after_attack(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        let c = self.character_mut(id);
        let Some(skill) = &mut c.skill else {
            return;
        };
        let Casting::Attack(by) = skill.cast else {
            return;
        };
        // CancelAfterAttack 2A70370.
        if ability == by.ability {
            // OnCastFinish 2A704C4: only a target that is gone before the spell gives the SP back.
            if reason == End::Lost {
                skill.refund();
            }
            c.unit.restore_attack();
            skill.update_recovery(&c.unit);
        }
        // So one that waits for the end of this attack follows it at once.
        c.unit.abilities[by.ability.0].cooldown.make_ready();
    }

    /// CastSkill.UseSkill 2A63028, by an operation (26DD0A0, 2B5FE18) or by itself. Returns whether that
    /// is done with; if not, nothing has changed. An aimed one that finds no target has still been in
    /// SKILL and ended the attack, but it casts and costs nothing.
    pub(super) fn use_skill(&mut self, id: InstanceId) -> bool {
        // 26DD1C8, 2A53308, 2A53820.
        if !self.valid_target(id) || !self.skill_available(id) {
            return false;
        }
        let c = self.character(id);
        let skill = c.skill.as_ref().expect("it is available");
        let ability = skill.ability(&c.unit);
        // 2688E94.
        if !c.unit.ready(ability) {
            return false;
        }
        let (enters, selector, aimed) = match &skill.cast {
            &Casting::Buff { enters, .. } => (enters, None, false),
            Casting::Strike { selector, aimed } => (selector.is_some(), selector.clone(), *aimed),
            Casting::Attack(_) => unreachable!("a replacement casts by itself"),
        };
        if enters {
            // As the exit of ATTACK does (2B73D54-5C).
            self.interrupt(id);
            let change = self.character_mut(id).enter_skill();
            self.change_state(id, change);
        }
        let mut input = None;
        if let Some(selector) = selector.as_ref().filter(|_| aimed) {
            // Its trigger searches now, due or not (2A62A7C, 2B47114).
            input = self.select(id, selector).first().copied();
            if input.is_none() {
                // DoCast fails (2A62CD4-D44), and SKILL goes back at once (2B747C8-F4, 2B7490C).
                self.leave_skill(id, End::Lost);
                return true;
            }
        }
        if let Some(selector) = selector {
            self.raise_ability(BuffEvent::AbilityStart, id, ability);
            if let Some(target) = input {
                self.face_target(id, target);
            }
            let input = input.map(|target| ObjectPtr::new(self, target));
            self.start_cast(id, ability, Aim::AtEvent(selector, input), false, None);
        } else if !self.cast_directly(id, ability, false, None) {
            // UseSkill returns what DoCast does (2A63104).
            return false;
        }
        self.commit_cast(id);
        true
    }

    /// Ends the cast, if one still runs. The effect goes on (`_stopAffectOnInterrupt` is 0).
    pub(super) fn stop_skill(&mut self, id: InstanceId) {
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

    /// Nodes.ClearCharacterSp 3330C8C, whose modifier has the events of that of [`Self::commit_cast`].
    pub(crate) fn clear_sp(&mut self, id: InstanceId) {
        self.raise_modifier(BuffEvent::BeforeApplyingModifier, id, Layer::default());
        self.raise_modifier(BuffEvent::OutputModifier, id, Layer::default());
        if !self.skill(id).is_some_and(Skill::clear) {
            // The modifier changes nothing (100-p57-k #87667).
            let uid = self.instance_uid(id);
            self.record(Event::Cancel {
                uid,
                source: uid,
                reason: Cancel::None as i32,
            });
        }
    }

    /// SKILL ends with its cast (2B74914).
    pub(super) fn leave_skill(&mut self, id: InstanceId, reason: End) {
        if reason != End::Owner && self.character(id).state() == Character::SKILL {
            let (c, mut tweens) = self.character_and_tweens(id);
            let change = c.leave_skill(&mut tweens);
            self.change_state(id, change);
        }
    }
}
