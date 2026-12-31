use super::*;
use crate::engine::{
    ObjectPtr, Routine, Step,
    projectile::{Launch, Origin},
    wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds,
};
use crate::entity::{Aim, MountKind};
#[derive(Debug)]
pub(crate) struct ChantShot {
    pub key: Option<String>,
    mount: MountKind,
    gate: bool,
    after: Option<String>,
    interrupt: bool,
}
#[derive(Debug)]
pub(crate) struct Chant {
    pub shot: Option<ChantShot>,
    clips: [Option<String>; 3],
    pub suspend: [bool; 2],
    finish: bool,
    ends: [usize; 3],
}

type Stage = (usize, Option<String>, f32, Fp);
#[derive(Default, Clone)]
struct Flight {
    shot: Option<ObjectPtr>,
    reached: bool,
    after: Vec<crate::engine::BuffId>,
}
fn flight(b: &mut Battle, id: Id, i: usize) -> &mut Flight {
    b.skill_mut(id).behaviours[i].1.own.get_mut()
}
fn stop(b: &mut Battle, id: Id, i: usize) {
    if let Some(p) = flight(b, id, i).shot.take().and_then(|p| p.lock(b)) {
        b.stop_shot(p);
    }
}
fn remove_after(b: &mut Battle, id: Id, i: usize) {
    for buff in std::mem::take(&mut flight(b, id, i).after) {
        b.remove_buff(buff);
    }
}
fn emit(b: &mut Battle, id: Id, i: usize, shot: &ChantShot) {
    let (Some(key), Some(s)) = (&shot.key, b.skill(id).behaviours[i].1.tiles) else {
        return;
    };
    let s = b.unit(id).selectors[s.0].clone();
    let a = b.main_skill(id);
    let mut target = b.targeting(&a);
    target.board = b.skill(id).board.clone();
    b.bind_selector(&s, &target, None);
    b.read_selector_board(&s, &target.board);
    let Some(tile) = b
        .find_tiles(&s)
        .first()
        .copied()
        .or_else(|| b.root_tile(id))
    else {
        return;
    };
    let data = b.projectile_data(key).expect("validated chant projectile");
    let p = b.launch(Launch {
        data: &data,
        from: Origin::Unit(id, a),
        start: b.aim_at(id, shot.mount),
        target: Aim::Fixed(b.tile_point(tile)),
    });
    flight(b, id, i).shot = p.map(|p| ObjectPtr::new(b, p));
}

pub(in crate::parts) fn projectile_chant(
    d: &mut dyn Fields,
    ends: [usize; 3],
) -> Result<Behaviour> {
    let mount = d.whole("_mountPointType")?;
    let shot = ChantShot {
        key: d.word("_projectileKey")?,
        mount: crate::parts::ability::read::mount(d, "_mountPointType", mount)?,
        gate: d.truth("_finishWhenProjectileInvalid")?,
        after: d.word("_afterEndAnim")?,
        interrupt: d.truth("_interruptProjectileOnEndAnim")?,
    };
    read(d, ends, Some(shot))
}
pub(in crate::parts) fn chant(d: &mut dyn Fields, ends: [usize; 3]) -> Result<Behaviour> {
    read(d, ends, None)
}
fn read(d: &mut dyn Fields, ends: [usize; 3], shot: Option<ChantShot>) -> Result<Behaviour> {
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
        shot,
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
    pub(crate) fn sequence(&self, b: &Battle, id: Id) -> Vec<Stage> {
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
                steps.push((i, self.clips[i].clone(), speed, Fp::from_float(time)));
            }
        }
        steps
    }
    pub(crate) fn wait_stage(
        &self,
        b: &mut Battle,
        id: Id,
        i: usize,
        (stage, key, speed, time): Stage,
    ) -> Routine {
        let play = |b: &mut Battle| {
            if let Some(k) = key.as_deref() {
                b.play_ability_clip(&b.main_skill(id), k, speed);
            }
        };
        let Some(shot) = &self.shot else {
            play(b);
            return wait_for_fixed_seconds_fp(time);
        };
        if stage == 0 {
            b.face_direction(id, false);
        }
        let part = b.skill(id).behaviours[i].0.clone();
        if let Some(ptr) = flight(b, id, i).shot.filter(|_| shot.gate) {
            // 2E2EF48: arrival can precede the loop; a recycled projectile is not arrival.
            let reached = move |b: &Battle| {
                ptr.lock(b)
                    .is_some_and(|p| !b.shot(p).only_graphic && b.shot(p).reached)
            };
            let before = move |b: &mut Battle| {
                ptr.lock(b)
                    .is_some_and(|p| !b.shot(p).only_graphic && !b.shot(p).reached)
            };
            if ptr.lock(b).is_none() {
                return Routine::new(|_| Step::Done);
            }
            if stage == 1 {
                let mut waiting = !reached(b);
                if waiting {
                    play(b);
                }
                return Routine::new(move |b| {
                    if std::mem::take(&mut waiting) {
                        return Step::Child(wait_while_for_fixed_seconds(before, 3600.));
                    }
                    flight(b, id, i).reached = reached(b);
                    Step::Done
                });
            }
            if stage != 2 || !(flight(b, id, i).reached || reached(b)) {
                return Routine::new(|_| Step::Done);
            }
            play(b);
        } else {
            play(b);
            let mut first = true;
            return Routine::new(move |b| {
                if std::mem::take(&mut first) {
                    return Step::Child(wait_for_fixed_seconds_fp(time));
                }
                if stage == 0 {
                    emit(b, id, i, part.chant().unwrap().shot.as_ref().unwrap());
                }
                Step::Done
            });
        };
        let mut phase = 0;
        Routine::new(move |b| {
            phase += 1;
            if phase == 1 {
                return Step::Child(wait_for_fixed_seconds_fp(time));
            }
            if phase == 2 {
                let chant = part.chant().unwrap();
                let shot = chant.shot.as_ref().unwrap();
                if shot.interrupt {
                    stop(b, id, i);
                }
                if let Some(t) = shot
                    .after
                    .as_ref()
                    .filter(|_| b.alive(id))
                    .and_then(|k| b.play_at_speed(id, k, 1.))
                {
                    let entry = &b.skill(id).behaviours[i].1;
                    let (n, len) = (entry.given.len(), entry.buffs.len());
                    give(b, id, i, chant.ends[2]..len, true);
                    flight(b, id, i).after = b.skill_mut(id).behaviours[i].1.given.split_off(n);
                    if t > 0. {
                        return Step::Child(crate::engine::wait_for_fixed_seconds(t));
                    }
                }
            }
            remove_after(b, id, i);
            Step::Done
        })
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
        if self.shot.is_some() {
            match event {
                SkillEvent::Assign => {
                    if let Some(s) = b.skill(id).behaviours[i].1.tiles {
                        let s = b.unit(id).selectors[s.0].clone();
                        b.read_selector_board(&s, &b.skill(id).board.clone());
                    }
                }
                SkillEvent::ChantStart => {
                    b.skill_mut(id).state.chant_flow = true;
                    let own = &mut b.skill_mut(id).behaviours[i].1.own;
                    *own = Default::default();
                    own.add(Flight::default());
                }
                SkillEvent::ChantFinish
                | SkillEvent::ChantInterrupt
                | SkillEvent::End
                | SkillEvent::Leave
                    if b.skill(id).behaviours[i].1.own.find::<Flight>().is_some() =>
                {
                    stop(b, id, i);
                    remove_after(b, id, i);
                    b.skill_mut(id).state.chant_flow = false;
                }
                _ => {}
            }
        }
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
            SkillEvent::Tick(dt) if b.skill(id).state.chant.iter().any(Option::is_some) => {
                if !b.skill_owner_ready(id) {
                    if b.character(id).state() == Character::SKILL {
                        b.request_state(id, crate::entity::StateMachine::DEFAULT);
                    }
                    return;
                }
                let timers = &mut b.skill_mut(id).state.chant;
                let stage = usize::from(timers[0].is_none());
                // 2E2B3B0, 2E2B4AC: what Update says, without the tolerance of `ready`.
                if timers[stage].as_mut().unwrap().update(dt) {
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
