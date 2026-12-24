use super::BattleController;
use super::attack::{Aim, End};
use crate::engine::{Flag, Fp, InstanceId, ObjectPtr, Routine, Step, wait_for_fixed_seconds_fp};
use crate::entity::{AbilityId, BuffCasting, Casting, Character, Effect, Replacement, Skill};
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
            _ => unreachable!("only a skill with a buff is cast as one"),
        }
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
        // The modifier that takes the SP finishes the ended buffs first (27AA09C, 27AA114).
        self.finish_buffs(id);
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
            Casting::Buff(cast) if cast.config.automatic => {
                self.use_skill(id);
            }
            Casting::Buff(_) | Casting::Strike { .. } => {}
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
            self.unit_mut(id).triggers[trigger.0].search(frame);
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
        c.unit.abilities[by.ability.0].cooldown = crate::engine::Fp::from(0);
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
        // Whether its ability is ready (2688E94), whether it enters SKILL, and how a strike aims.
        let (ready, enters, strike) = match &c.skill.as_ref().expect("it is available").cast {
            Casting::Buff(cast) => (!cast.affects(), cast.config.enters_state, None),
            Casting::Strike { selector, aimed } => {
                let ability = c.unit.strike.expect("loaded with its skill");
                let ready = c.unit.abilities[ability.0].ready();
                let strike = (ability, selector.clone(), *aimed);
                (ready, selector.is_some(), Some(strike))
            }
            Casting::Attack(_) => unreachable!("a replacement casts by itself"),
        };
        if !ready {
            return false;
        }
        if enters {
            // As the exit of ATTACK does (2B73D54-5C).
            self.interrupt(id);
            let change = self.character_mut(id).enter_skill();
            self.change_state(id, change);
        }
        let mut input = None;
        if let Some((_, Some(selector), true)) = &strike {
            // Its trigger searches now, due or not (2A62A7C, 2B47114).
            input = self.select(id, selector).first().copied();
            if input.is_none() {
                // DoCast fails (2A62CD4-D44), and SKILL goes back at once (2B747C8-F4, 2B7490C).
                self.leave_skill(id, End::Lost);
                return true;
            }
        }
        // OnAbilityStart 27652D0.
        self.finish_buffs(id);
        match strike {
            Some((ability, selector, _)) => {
                if let Some(target) = input {
                    self.face_target(id, target);
                }
                let input = input.map(|target| ObjectPtr::new(self, target));
                let own = || Aim::Chosen(vec![ObjectPtr::new(self, id)]);
                let aim = selector.map_or_else(own, |by| Aim::AtEvent(by, input));
                self.start_cast(id, ability, aim, false);
            }
            None => self.start_buff_cast(id),
        }
        self.commit_cast(id);
        true
    }

    /// ActiveBuffAbility waits for one update before and one after (303C8E8, 303CB4C). With
    /// `_waitForCasting` a wait of no time comes before, which is as long, and what is left of the
    /// lifetime after (303C8C8, 306EF44, 303CB90, 306E1AC).
    fn start_buff_cast(&mut self, id: InstanceId) {
        #[derive(Clone, Copy)]
        enum Phase {
            Start,
            Spell,
            Finish,
        }
        let mut phase = Phase::Start;
        let routine = self.start_battle_coroutine(
            None,
            Routine::new(move |battle| match phase {
                Phase::Start => {
                    phase = Phase::Spell;
                    Step::Yield
                }
                Phase::Spell => {
                    phase = Phase::Finish;
                    let cast = battle.buff_cast(id);
                    let (buff, mode) = (cast.config.buff.clone(), cast.config.mode);
                    let lifetime = buff.lifetime.filter(|_| cast.lasts);
                    battle.start_buff(id, Some(id), buff, mode.map(Effect::Mode));
                    // The spell comes in the frame of the cast, so all of it is left.
                    lifetime.map_or(Step::Yield, |time| {
                        Step::Child(wait_for_fixed_seconds_fp(time))
                    })
                }
                Phase::Finish => {
                    battle.end_skill(id, End::Normal);
                    Step::Done
                }
            }),
        );
        self.buff_cast(id).start(routine);
    }

    /// Ends the cast, if one still runs. The effect goes on (`_stopAffectOnInterrupt` is 0).
    pub(super) fn stop_skill(&mut self, id: InstanceId) {
        let c = self.character(id);
        match c.skill.as_ref().map(|skill| &skill.cast) {
            Some(Casting::Buff(cast)) if cast.routine.is_some() => self.end_skill(id, End::Owner),
            Some(Casting::Strike { .. }) => {
                let ability = c.unit.strike.expect("loaded with its skill");
                self.interrupt_cast(id, ability);
            }
            _ => {}
        }
    }

    /// SKILL ends with its cast (2B74914).
    pub(super) fn leave_skill(&mut self, id: InstanceId, reason: End) {
        if reason != End::Owner && self.character(id).state() == Character::SKILL {
            let change = self.character_mut(id).leave_skill();
            self.change_state(id, change);
        }
    }

    /// FinishIfNot 268B8A8 for the ability of a skill with a buff.
    fn end_skill(&mut self, id: InstanceId, reason: End) {
        let routine = self.buff_cast(id).routine.take();
        assert!(
            self.stop_battle_coroutine(routine.expect("only a running cast ends")),
            "active cast must own a live routine"
        );
        // OnAbilityFinish 2768A28.
        self.finish_buffs(id);
        self.leave_skill(id, reason);
        let half_frame = Fp::from_raw(self.delta_play_time_fp().raw_value() / 2);
        let cast = self.buff_cast(id);
        let before = cast.effect;
        // Its duration and its cooldown are both the lifetime (306E2D8, HALF_FRAME).
        if before.below(half_frame) {
            cast.effect = Fp::from(0);
        }
        let after = cast.effect;
        self.record(Event::CastEnd {
            uid: self.instance_uid(id),
            reason: reason as i32,
            before: before.raw_value(),
            after: after.raw_value(),
        });
    }
}
