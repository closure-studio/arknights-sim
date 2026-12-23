use super::BattleController;
use super::attack::End;
use crate::engine::{InstanceId, Routine, Step};
use crate::entity::{Character, Skill};
use crate::trace::Event;

impl BattleController {
    fn skill_mut(&mut self, id: InstanceId) -> &mut Skill {
        let skill = self.character_mut(id).skill.as_mut();
        skill.expect("only an operator with a skill casts one")
    }

    /// CastSkill.UseSkill 2A63028, asked for by an operation (26DD0A0, 2B5FE18). Returns whether it
    /// casts; if not, nothing has changed.
    pub(super) fn use_skill(&mut self, id: InstanceId) -> bool {
        let able = self.valid_target(id) && !self.unit(id).stunned();
        let skill = self.skill_mut(id);
        // 26DD1C8, 2A53308, 2A53820.
        if !able || !skill.ready() {
            return false;
        }
        if skill.config.enters_state {
            // As the exit of ATTACK does (2B73D54-5C).
            self.interrupt(id);
            let change = self.character_mut(id).enter_skill();
            self.change_state(id, change);
        }
        // OnAbilityStart 27652D0, then the modifier that takes the SP (27AA09C, 27AA114).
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
                    let config = &battle.skill_mut(id).config;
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
        let sp = self.skill_mut(id).start(routine).raw_value();
        let uid = self.instance_uid(id);
        self.record(Event::Skill { uid, sp });
        true
    }

    /// Ends the cast, if one still runs. The effect goes on (`_stopAffectOnInterrupt` is 0).
    pub(super) fn stop_skill(&mut self, id: InstanceId) {
        let skill = self.character(id).skill.as_ref();
        if skill.is_some_and(|skill| skill.cast.is_some()) {
            self.end_skill(id, End::Owner);
        }
    }

    /// FinishIfNot 268B8A8 for the ability of the skill. SKILL ends with its cast (2B74914).
    fn end_skill(&mut self, id: InstanceId, reason: End) {
        let routine = self.skill_mut(id).cast.take();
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
        let effect = self.skill_mut(id).effect().raw_value();
        self.record(Event::CastEnd {
            uid: self.instance_uid(id),
            reason: reason as i32,
            before: effect,
            after: effect,
        });
    }
}
