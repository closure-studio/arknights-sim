use super::BattleController;
use super::attack::End;
use crate::engine::{InstanceId, Routine, Step};
use crate::entity::{AbilityId, BuffCasting, Casting, Character, Replacement, Skill};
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

    fn buff_cast(&mut self, id: InstanceId) -> &mut BuffCasting {
        match self.skill(id).map(|skill| &mut skill.cast) {
            Some(Casting::Buff(cast)) => cast,
            _ => unreachable!("only the cast of a buff has a routine"),
        }
    }

    /// The attack that the skill of `id` casts, if it casts one.
    fn skill_attack(&mut self, id: InstanceId) -> Option<Replacement> {
        match self.skill(id)?.cast {
            Casting::Attack(by) => Some(by),
            Casting::Buff(_) => None,
        }
    }

    /// Gives the operator `id` the SP for one event, if its skill gets any for that.
    pub(super) fn gain_sp(&mut self, id: InstanceId, source: SpSource) {
        if let Some(skill) = self.skill(id) {
            skill.gain(source);
        }
    }

    /// BasicSkill.IsAvailable 2A50878, for an operator that is on the field.
    fn skill_available(&mut self, id: InstanceId) -> bool {
        !self.unit(id).stunned() && self.skill(id).is_some_and(|skill| skill.charged())
    }

    /// The modifier that takes the SP finishes the ended buffs first (27AA09C, 27AA114).
    fn pay(&mut self, id: InstanceId) {
        self.finish_buffs(id);
        let skill = self.skill(id).expect("only a skill is paid for");
        let sp = skill.pay().raw_value();
        let uid = self.instance_uid(id);
        self.record(Event::Skill { uid, sp });
    }

    fn stop_sp(&mut self, id: InstanceId) {
        self.skill(id).expect("only a skill is cast").stop();
    }

    /// BasicSkill.Tick 2A56FA8, which ends the update of an operator, in BORN and in STUN too.
    pub(super) fn tick_skill(&mut self, id: InstanceId) {
        let c = self.character_mut(id);
        let Some(skill) = &mut c.skill else {
            return;
        };
        skill.update_recovery(&c.unit.abilities);
        match &skill.cast {
            // CastSkill.OnTick 2A53534.
            Casting::Buff(cast) if cast.config.automatic => {
                self.use_skill(id);
            }
            Casting::Buff(_) => {}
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
        if unit.abilities[by.ability.0].cast.is_some() || !unit.triggers[trigger.0].due(frame) {
            return;
        }
        let found = self.select(id, &self.unit(id).triggers[trigger.0].selector);
        // A replacement that waits for its attack is not paid for again (2A7014C).
        let waits = self.unit(id).replacement.is_some();
        if found.is_some() && !waits && self.skill_available(id) {
            self.replace_attack(id, by);
        }
    }

    /// ReplacementSkill.OnBeforeAttack 2A6FBF0: a charged skill replaces the attack that is about to
    /// start, `ability` on `target`. With a trigger it needs a target of its own, which that searches
    /// for now, due or not. Returns what starts.
    pub(super) fn before_attack(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        target: InstanceId,
    ) -> (AbilityId, InstanceId) {
        let kept = (ability, target);
        let Some(by) = self.skill_attack(id) else {
            return kept;
        };
        if ability == by.ability || !self.skill_available(id) {
            return kept;
        }
        let target = match by.trigger {
            None => target,
            Some(trigger) => {
                let frame = self.fixed_frame_cnt();
                self.unit_mut(id).triggers[trigger.0].search(frame);
                match self.select(id, &self.unit(id).triggers[trigger.0].selector) {
                    Some(target) => target,
                    None => return kept,
                }
            }
        };
        self.replace_attack(id, by);
        (by.ability, target)
    }

    /// ReplacementSkill.DoCast 2A70078: pays, then puts `by` in the place of the attack (2A70188).
    fn replace_attack(&mut self, id: InstanceId, by: Replacement) {
        self.pay(id);
        self.unit_mut(id).replace_attack(by);
        self.stop_sp(id);
    }

    /// The end of a cast of `ability` for the skill of its operator, once its cooldown is settled.
    pub(super) fn after_attack(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        let Some(by) = self.skill_attack(id) else {
            return;
        };
        let c = self.character_mut(id);
        let skill = c.skill.as_mut().expect("it casts an attack");
        // CancelAfterAttack 2A70370.
        if ability == by.ability {
            // OnCastFinish 2A704C4: only a target that is gone before the spell gives the SP back.
            if reason == End::Lost {
                skill.refund();
            }
            c.unit.restore_attack();
            skill.update_recovery(&c.unit.abilities);
        }
        // So one that waits for the end of this attack follows it at once.
        c.unit.abilities[by.ability.0].cooldown = crate::engine::Fp::from(0);
    }

    /// CastSkill.UseSkill 2A63028, by an operation (26DD0A0, 2B5FE18) or by itself. Returns whether it
    /// casts; if not, nothing has changed.
    pub(super) fn use_skill(&mut self, id: InstanceId) -> bool {
        // 26DD1C8, 2A53308, 2A53820.
        let able = self.valid_target(id) && self.skill_available(id);
        if !able || self.buff_cast(id).affects() {
            return false;
        }
        if self.buff_cast(id).config.enters_state {
            // As the exit of ATTACK does (2B73D54-5C).
            self.interrupt(id);
            let change = self.character_mut(id).enter_skill();
            self.change_state(id, change);
        }
        // OnAbilityStart 27652D0.
        self.finish_buffs(id);
        #[derive(Clone, Copy)]
        enum Phase {
            Start,
            Spell,
            Finish,
        }
        let mut phase = Phase::Start;
        // ActiveBuffAbility waits for one update before and one after (303C8E8, 303CB4C).
        let routine = self.start_battle_coroutine(
            None,
            Routine::new(move |battle| match phase {
                Phase::Start => {
                    phase = Phase::Spell;
                    Step::Yield
                }
                Phase::Spell => {
                    phase = Phase::Finish;
                    let config = &battle.buff_cast(id).config;
                    let (buff, mode) = (config.buff.clone(), config.mode);
                    battle.start_buff(id, Some(id), buff, mode);
                    Step::Yield
                }
                Phase::Finish => {
                    battle.end_skill(id, End::Normal);
                    Step::Done
                }
            }),
        );
        self.buff_cast(id).start(routine);
        self.pay(id);
        self.stop_sp(id);
        true
    }

    /// Ends the cast, if one still runs. The effect goes on (`_stopAffectOnInterrupt` is 0).
    pub(super) fn stop_skill(&mut self, id: InstanceId) {
        let cast = self.skill(id).map(|skill| &skill.cast);
        if matches!(cast, Some(Casting::Buff(cast)) if cast.routine.is_some()) {
            self.end_skill(id, End::Owner);
        }
    }

    /// FinishIfNot 268B8A8 for the ability of the skill. SKILL ends with its cast (2B74914).
    fn end_skill(&mut self, id: InstanceId, reason: End) {
        let routine = self.buff_cast(id).routine.take();
        assert!(
            self.stop_battle_coroutine(routine.expect("only a running cast ends")),
            "active cast must own a live routine"
        );
        // OnAbilityFinish 2768A28.
        self.finish_buffs(id);
        if reason == End::Normal && self.character(id).state() == Character::SKILL {
            let change = self.character_mut(id).leave_skill();
            self.change_state(id, change);
        }
        let effect = self.buff_cast(id).effect.raw_value();
        self.record(Event::CastEnd {
            uid: self.instance_uid(id),
            reason: reason as i32,
            before: effect,
            after: effect,
        });
    }
}
