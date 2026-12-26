use super::*;
use crate::entity::Chant;

pub(in crate::parts) fn chant(d: &mut dyn Fields, ends: [usize; 3]) -> Result<Behaviour> {
    let mut clips = [None, None, None];
    d.below("_animation", &mut |v| {
        clips = [
            v.word("beginAnim")?,
            v.word("loopAnim")?,
            v.word("endAnim")?,
        ];
        Ok(())
    })?;
    d.ignore(
        Unused::Battle,
        &[
            "_mainChantEffects",
            "_extraChantEffects",
            "_chantSuccessEffects",
            "_beforeEndEffects",
        ],
    );
    Ok(Arc::new(Chant {
        clips,
        ends,
        suspend: [
            d.truth("_suspendableWhenMainChant")?,
            d.truth("_suspendableWhenExtraChant")?,
        ],
        finish: d.truth("_finishBuffWhenSkillEnd")?,
    }))
}

fn duration(board: &Blackboard, stage: usize) -> f32 {
    board
        .number(["chant_duration", "extra_chant_duration"][stage])
        .unwrap_or_default()
}
fn timer(board: &Blackboard, stage: usize) -> Option<PeriodicTimer> {
    let mut timer = PeriodicTimer::new(Fp::from_float(duration(board, stage)));
    timer.restart();
    (timer.period > Fp::from(0)).then_some(timer)
}
impl Chant {
    // 2E2CE48: playback waits for three clips; the two buff timers advance independently in OnTick.
    pub(crate) fn sequence(&self, b: &Battle, id: Id) -> Vec<(Option<String>, f32, Fp)> {
        let board = &b.skill(id).board;
        let total = duration(board, 0) + duration(board, 1);
        if Fp::from_float(total).at_most(Fp::from(0)) {
            return vec![];
        }
        let clip = |i: usize| {
            self.clips[i]
                .as_deref()
                .and_then(|k| b.clip_time(id, k))
                .map_or(0., |v| v.0)
        };
        let (begin, end) = (clip(0), clip(2));
        let speed = ((begin + end) / total).max(1.);
        let mut steps = Vec::new();
        for (i, time) in [begin / speed, total - begin - end, end / speed]
            .into_iter()
            .enumerate()
        {
            if time > 0. {
                steps.push((self.clips[i].clone(), speed, Fp::from_float(time)));
            }
        }
        steps
    }
    fn complete(&self, b: &mut Battle, id: Id, i: usize, stage: usize) {
        give(b, id, i, self.ends[stage]..self.ends[stage + 1], true);
    }
}
impl SkillBehaviour for Chant {
    fn chant(&self) -> Option<&Self> {
        Some(self)
    }
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        match event {
            SkillEvent::ChantStart => {
                give(b, id, i, 0..self.ends[0], true);
                let board = &b.skill(id).board;
                let main = timer(board, 0);
                let extra = if main.is_none() {
                    timer(board, 1)
                } else {
                    None
                };
                b.skill_mut(id).state.chant = [main, extra];
            }
            SkillEvent::Tick(dt) if b.skill(id).state.chanting() => {
                if !b.skill_owner_ready(id) {
                    if b.character(id).state() == Character::SKILL {
                        b.request_state(id, crate::entity::StateMachine::DEFAULT);
                    }
                    return;
                }
                let timers = &mut b.skill_mut(id).state.chant;
                let stage = usize::from(timers[0].is_none());
                let active = timers[stage].as_mut().unwrap();
                active.update(dt);
                if active.ready() {
                    timers[stage] = None;
                    self.complete(b, id, i, stage);
                    if stage == 0 {
                        b.skill_mut(id).state.chant[1] = timer(&b.skill(id).board, 1);
                    }
                }
            }
            SkillEvent::ChantFinish => {
                for stage in 0..2 {
                    if b.skill_mut(id).state.chant[stage].take().is_some() {
                        self.complete(b, id, i, stage);
                    }
                }
            }
            SkillEvent::ChantInterrupt => {
                b.skill_mut(id).state.chant = [None; 2];
                clear(b, id, i);
            }
            SkillEvent::End if self.finish => clear(b, id, i),
            _ => {}
        }
    }
}
