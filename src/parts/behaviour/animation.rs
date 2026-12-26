//! ThreePartChannelingAnimation runs on the behaviour's own coroutine host (3113858).
use crate::engine::ability::BehaviourClass;
use crate::engine::{
    Arg, BattleController, Listener, Routine, Step, UnitEvent, wait_for_fixed_seconds,
    wait_while_for_fixed_seconds,
};
use crate::entity::{AbilityEvent, AbilityRef, FinishReason, PartState, SpeedTiming};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct NoPre {
    pub first: Arc<str>,
    pub next: Arc<str>,
    pub end: Arc<str>,
    pub cap: f32,
}
impl NoPre {
    fn key(&self, b: &BattleController, a: &AbilityRef) -> &str {
        if b.ability(a).cast.first {
            &self.first
        } else {
            &self.next
        }
    }
}
impl BehaviourClass for NoPre {
    fn speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        _: usize,
        _: SpeedTiming,
    ) -> Option<f32> {
        let (length, rate) = b.clip_time(b.ability_owner(a), self.key(b, a))?;
        let mut scale = b.cooldown(a).as_float() / length;
        if self.cap >= 0. {
            scale = scale.min(self.cap);
        }
        Some(rate / scale)
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let key = self.key(b, a);
        let speed = b.ability(a).speed;
        let Some((length, rate)) = b.clip_time(b.ability_owner(a), key) else {
            return;
        };
        b.play_ability_clip(a, key, speed);
        if self.end.is_empty() {
            return;
        }
        let (me, end) = (a.clone(), self.end.clone());
        let mut wait = Some(wait_for_fixed_seconds(length * rate / speed));
        let run = Routine::new(move |b| {
            if let Some(wait) = wait.take() {
                return Step::Child(wait);
            }
            b.play_ability_clip(&me, &end, b.ability(&me).speed);
            Step::Done
        });
        b.start_battle_coroutine(Some(b.ability(a).behaviours[i].host), run);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        b.stop_all_battle_coroutines(b.ability(a).behaviours[i].host);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            b.stop_all_battle_coroutines(b.ability(a).behaviours[i].host);
        }
    }
}

type Bundle = [Arc<str>; 3];
#[derive(Clone, Debug)]
pub(crate) struct Channeling {
    pub default: Bundle,
    pub down: Option<Bundle>,
    pub up: Option<Bundle>,
    pub front: bool,
    pub face_default: bool,
    pub wait_finish: bool,
    pub attack_finish: bool,
    pub finish_delay: Option<f32>,
    pub anim_end: bool,
    pub skip_on_recovery: bool,
    pub first_only: bool,
    pub end_delay: Option<f32>,
    pub idle: bool,
}
#[derive(Clone, Default)]
struct Sequence {
    begin: f32,
    middle: f32,
    end: f32,
    finished: bool,
    listeners: Vec<(UnitEvent, Listener)>,
}
impl Channeling {
    fn keys(&self, b: &BattleController, a: &AbilityRef) -> &Bundle {
        let direction = b.unit(b.ability_owner(a)).direction;
        if let Some(keys) = self.down.as_ref().filter(|_| direction == 2) {
            return keys;
        }
        if let Some(keys) = self.up.as_ref().filter(|_| direction == 0) {
            return keys;
        }
        &self.default
    }
    fn start(&self, b: &mut BattleController, a: &AbilityRef, i: usize, recover: bool) {
        let owner = b.ability_owner(a);
        let host = b.ability(a).behaviours[i].host;
        b.stop_all_battle_coroutines(host);
        let (me, class) = (a.clone(), self.clone());
        let keys = self.keys(b, a).clone();
        let skip = recover && self.skip_on_recovery || self.first_only && !b.ability(a).cast.first;
        b.behaviour_mut::<Sequence>(a, i).finished = false;
        let mut interrupted = recover;
        let mut phase = 0;
        let run = Routine::new(move |b| {
            loop {
                let state = b.behaviour::<Sequence>(&me, i);
                let (begin, middle, end) = (state.begin, state.middle, state.end);
                let speed = b.ability(&me).speed;
                let step = phase;
                phase += 1;
                match step {
                    0 if !skip && !keys[0].is_empty() => {
                        b.play_ability_clip(&me, &keys[0], speed);
                        return Step::Child(wait_for_fixed_seconds(begin));
                    }
                    1 => {
                        if !keys[1].is_empty() {
                            if std::mem::take(&mut interrupted) {
                                phase = 1;
                                return Step::Child(wait_for_fixed_seconds(b.delta_play_time()));
                            }
                            b.play_ability_clip(&me, &keys[1], 1.);
                        }
                        if class.wait_finish {
                            let me = me.clone();
                            return Step::Child(wait_while_for_fixed_seconds(
                                move |b| !b.behaviour::<Sequence>(&me, i).finished,
                                360.,
                            ));
                        }
                        if middle > 0. {
                            return Step::Child(wait_for_fixed_seconds(middle));
                        }
                    }
                    2 => {
                        if class.attack_finish && class.finish_delay.is_none() {
                            b.emit(UnitEvent::AttackFinished, owner, Arg::Ability(me.clone()));
                        }
                        if let Some(wait) = class.end_delay.filter(|_| !keys[2].is_empty()) {
                            return Step::Child(wait_for_fixed_seconds(wait));
                        }
                    }
                    3 if !keys[2].is_empty() => {
                        b.play_ability_clip(&me, &keys[2], speed);
                        if let Some(wait) = class.finish_delay.filter(|_| class.attack_finish) {
                            b.emit(UnitEvent::AttackCheckpoint, owner, Arg::Nothing);
                            return Step::Child(wait_for_fixed_seconds(wait));
                        }
                        phase = 5;
                        return Step::Child(wait_for_fixed_seconds(end));
                    }
                    4 if !keys[2].is_empty() => {
                        b.emit(UnitEvent::AttackFinished, owner, Arg::Ability(me.clone()));
                        return Step::Child(wait_for_fixed_seconds(
                            (end - class.finish_delay.expect("delayed finish")).max(0.),
                        ));
                    }
                    5 => {
                        if class.anim_end {
                            b.emit(UnitEvent::AnimationEnd, owner, Arg::Nothing);
                        }
                        if class.idle {
                            b.play_ability_clip(&me, "Idle", 1.);
                        }
                        return Step::Done;
                    }
                    _ => {}
                }
            }
        });
        b.start_battle_coroutine(Some(host), run);
    }
}
impl BehaviourClass for Channeling {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Sequence::default())
    }
    /// 3114314: the ends compress only if they cannot both fit. Recovery uses remaining time.
    fn speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        timing: SpeedTiming,
    ) -> Option<f32> {
        let total = if timing == SpeedTiming::Recover {
            b.ability(a).cooldown.remaining
        } else {
            b.cooldown(a)
        }
        .as_float();
        let keys = self.keys(b, a);
        let id = b.ability_owner(a);
        let (begin, x) = if self.first_only && !b.ability(a).cast.first {
            (0., 1.)
        } else {
            b.clip_time(id, &keys[0]).unwrap_or((0., 1.))
        };
        let (end, y) = b.clip_time(id, &keys[2]).unwrap_or((0., 1.));
        let scale = if begin + end < total || begin + end == 0. {
            1.
        } else {
            total / (begin + end)
        };
        let state = b.behaviour_mut::<Sequence>(a, i);
        (state.begin, state.middle, state.end) =
            (begin * scale, (total - begin - end).max(0.), end * scale);
        Some((1. / scale) * ((x + y) * 0.5))
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let id = b.ability_owner(a);
        if self.front {
            b.face_front(id, false);
        } else if self.face_default {
            b.face_direction(id, false);
        }
        if b.behaviour::<Sequence>(a, i).listeners.is_empty() {
            for on in [true, false] {
                for event in [
                    UnitEvent::Stunned(on),
                    UnitEvent::Frozen(on),
                    UnitEvent::Levitate(on),
                ] {
                    let (me, class) = (a.clone(), self.clone());
                    let listener: Listener = Arc::new(move |b, _| {
                        if on {
                            b.stop_all_battle_coroutines(b.ability(&me).behaviours[i].host);
                        } else {
                            class.start(b, &me, i, true);
                        }
                    });
                    b.unit_mut(id).events.listen(event, false, &listener);
                    b.behaviour_mut::<Sequence>(a, i)
                        .listeners
                        .push((event, listener));
                }
            }
            if self.wait_finish {
                let me = a.clone();
                let cb: Listener =
                    Arc::new(move |b, _| b.behaviour_mut::<Sequence>(&me, i).finished = true);
                b.unit_mut(id)
                    .events
                    .listen(UnitEvent::AttackFinished, false, &cb);
                b.behaviour_mut::<Sequence>(a, i)
                    .listeners
                    .push((UnitEvent::AttackFinished, cb));
            }
        }
        self.start(b, a, i, false);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        b.stop_all_battle_coroutines(b.ability(a).behaviours[i].host);
        let listeners = std::mem::take(&mut b.behaviour_mut::<Sequence>(a, i).listeners);
        if let Some(id) = b.ability(a).owner.lock(b) {
            for (event, cb) in listeners {
                b.unit_mut(id).events.forget(event, &cb);
            }
        }
    }
}
