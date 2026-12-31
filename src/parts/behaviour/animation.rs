//! ThreePartChannelingAnimation runs on the behaviour's own coroutine host (3113858).
use crate::engine::ability::BehaviourClass;
use crate::engine::{
    Arg, BattleController, By, CoroutineId, Fp, InstanceId, Listener, Routine, Step, UnitEvent,
    wait_for_fixed_seconds, wait_while_for_fixed_seconds,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Character, FinishReason, PartState, SpeedTiming, parse_direction,
};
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

/// UberAnimationEffectEmitter replaces a clip after the animated ability has started (3136A6C).
#[derive(Debug)]
pub(crate) struct UberAnimation {
    pub source: String,
    pub random: bool,
    pub clips: Vec<Arc<str>>,
}
impl BehaviourClass for UberAnimation {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(None::<usize>)
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        *b.behaviour_mut::<Option<usize>>(a, i) = None;
    }
    /// 313655C, 3137780: neither interruption nor a normal finish resets the loop.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Attached {
            self.set_data(b, a, i);
        }
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let count = self.clips.len();
        if self.source.is_empty() || b.anim_key(a).as_deref() != Some(&self.source) || count == 0 {
            return;
        }
        // 3136E14: one Range on the important stream, even if it repeats the previous clip.
        let index = if self.random {
            b.random_imp().range_int(0, count as i32) as usize
        } else {
            b.behaviour::<Option<usize>>(a, i)
                .map_or(0, |last| (last + 1) % count)
        };
        *b.behaviour_mut::<Option<usize>>(a, i) = Some(index);
        let key = &self.clips[index];
        // 3136C10–70, 26B8A3C: keep the original timing; the replacement supplies its own rate.
        if let Some((_, rate)) = b.clip_time(b.ability_owner(a), key) {
            b.play_ability_clip(a, key, b.ability(a).speed * rate);
        }
    }
}

/// AnimationEmitBehaviour
#[derive(Debug)]
pub(crate) struct Emit {
    pub shows: Vec<Shown>,
    pub hooks: Vec<Hook>,
    /// `_hookAbilityAnim`.
    pub ability: bool,
}
#[derive(Debug)]
pub(crate) struct Shown {
    pub event: AbilityEvent,
    pub clip: Arc<str>,
    pub restart: bool,
    /// `faceToIdleDirection`, `checkCanUseAbilityFlag` and `checkCannotUseWhenNotIdle`.
    pub turn: bool,
    pub able: bool,
    pub idle: bool,
}
/// While its owner has the buff, the clip `to` takes the place of `from`.
#[derive(Debug)]
pub(crate) struct Hook {
    pub buff: String,
    pub from: Arc<str>,
    pub to: Arc<str>,
}
impl Emit {
    fn hook(&self, b: &BattleController, id: InstanceId, clip: &str) -> Option<&Arc<str>> {
        let mut hooks = self.hooks.iter().filter(|hook| *hook.from == *clip);
        let hook = hooks.find(|hook| b.enabled_buffs(id, &hook.buff, By::Anyone).next().is_some());
        hook.map(|hook| &hook.to)
    }
}
impl BehaviourClass for Emit {
    /// 311090C, 3110AA8.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        let owner = b.ability(a).owner.lock(b);
        let Some(id) = owner.filter(|&id| b.alive(id)) else {
            return;
        };
        for show in self.shows.iter().filter(|show| show.event == event) {
            let unit = b.unit(id);
            if show.able && !unit.can_use_ability()
                || show.idle && unit.machine.current() != Character::IDLE
            {
                continue;
            }
            // 3110FBC
            if show.turn && b.is_enemy(id) {
                b.face_direction(id, false);
            } else if show.turn {
                b.try_face_idle(id);
            }
            let clip = self.hook(b, id, &show.clip).unwrap_or(&show.clip);
            b.play_animation(id, clip, show.restart);
        }
    }
    /// 3110D80, after the ability has started its own.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        let id = b.ability_owner(a);
        let clip = b.anim_key(a).filter(|_| self.ability);
        if let Some(clip) = clip.and_then(|clip| self.hook(b, id, &clip)) {
            let rate = b.clip_time(id, clip).map_or(1., |(_, rate)| rate);
            b.play_ability_clip(a, clip, b.anim_speed(a) * rate);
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
    multiplier: f32,
    begin: f32,
    middle: f32,
    end: f32,
    finished: bool,
    /// `_earlyFinishEndIdleAnimation`.
    early: bool,
    /// m_playTime: when the wait for the end of the cast began, then how long it took.
    waited: Fp,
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
                let speed = state.multiplier;
                let step = phase;
                phase += 1;
                match step {
                    0 if !skip && !keys[0].is_empty() => {
                        b.play_scaled_ability_clip(&me, &keys[0], speed);
                        return Step::Child(wait_for_fixed_seconds(begin));
                    }
                    1 => {
                        if !keys[1].is_empty() {
                            if std::mem::take(&mut interrupted) {
                                phase = 1;
                                return Step::Child(wait_for_fixed_seconds(b.delta_play_time()));
                            }
                            b.play_scaled_ability_clip(&me, &keys[1], 1.);
                        }
                        if class.wait_finish {
                            // 3114A1C
                            let now = b.fixed_play_time();
                            b.behaviour_mut::<Sequence>(&me, i).waited = now;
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
                        if class.wait_finish {
                            // 3114AC0
                            let now = b.fixed_play_time();
                            let state = b.behaviour_mut::<Sequence>(&me, i);
                            state.waited = now - state.waited;
                        }
                        if class.attack_finish && class.finish_delay.is_none() {
                            b.emit(UnitEvent::AttackFinished, owner, Arg::Ability(me.clone()));
                        }
                        if let Some(wait) = class.end_delay.filter(|_| !keys[2].is_empty()) {
                            return Step::Child(wait_for_fixed_seconds(wait));
                        }
                    }
                    3 if !keys[2].is_empty() => {
                        b.play_scaled_ability_clip(&me, &keys[2], speed);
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
                        // 3114BEC, 3114C20: a loop cut short ends in Idle even without class.idle.
                        let state = b.behaviour::<Sequence>(&me, i);
                        if state.early && state.waited < Fp::from_float(middle) || class.idle {
                            b.play_scaled_ability_clip(&me, "Idle", 1.);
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
        // 311492C / 3114CCC pass the inverse scale; only the ability gets the average.
        state.multiplier = 1. / scale;
        Some(state.multiplier * ((x + y) * 0.5))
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
    // 3113724–3113844: detach can discard the cast without calling OnCastFinish.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            b.stop_all_battle_coroutines(b.ability(a).behaviours[i].host);
        }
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

/// ThreePartChannelingAnimation with `_earlyFinishEndIdleAnimation`.
#[derive(Debug)]
pub(crate) struct EarlyIdle(pub Channeling);
impl BehaviourClass for EarlyIdle {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Sequence {
            early: true,
            ..Default::default()
        })
    }
    fn speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        timing: SpeedTiming,
    ) -> Option<f32> {
        self.0.speed(b, a, i, timing)
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        self.0.cast_start(b, a, i);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        self.0.event(b, a, i, event);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, why: FinishReason) {
        self.0.cast_finish(b, a, i, why);
    }
}

/// ThreePartOneshotAnimation (3115FA0): three clips that share one cooldown at one speed.
#[derive(Clone, Debug)]
pub(crate) struct Oneshot {
    pub default: Bundle,
    pub down: Option<Bundle>,
    pub face: bool,
    pub least: f32,
    pub most: f32,
    pub first_only: bool,
    pub slow_playing: bool,
}
#[derive(Clone)]
struct Parts {
    speed: f32,
    begin: bool,
    end: bool,
    run: CoroutineId,
    /// m_curAnimIndex of a CycleThreePartAnimation.
    group: usize,
}
impl Oneshot {
    pub(crate) fn keys_of(&self) -> Vec<Arc<str>> {
        let down = self.down.iter().flatten();
        self.default.iter().chain(down).cloned().collect()
    }
    /// 3116410, 31169E4
    fn keys(&self, b: &BattleController, a: &AbilityRef) -> &Bundle {
        let unit = b.unit(b.ability_owner(a));
        let direction = if self.face {
            parse_direction(unit.face_to, 0.)
        } else {
            unit.direction
        };
        let down = self.down.as_ref().filter(|_| direction == 2);
        down.unwrap_or(&self.default)
    }
    /// 311612C
    fn clear(b: &mut BattleController, a: &AbilityRef, i: usize) {
        let run = std::mem::replace(&mut b.behaviour_mut::<Parts>(a, i).run, CoroutineId::NULL);
        b.stop_battle_coroutine(run);
    }
    /// 3116238, 3116B50. `whole`: without asking which parts the last speed had.
    fn play(&self, b: &mut BattleController, a: &AbilityRef, i: usize, whole: bool) {
        let id = b.ability_owner(a);
        if self.face {
            let target = b.input_target(a).map(|id| b.ability_position(id));
            b.face_point(id, target.unwrap_or(b.ability(a).cast.point), false);
        }
        let (me, keys) = (a.clone(), self.keys(b, a).clone());
        let mut parts = 0..3;
        let run = Routine::new(move |b| {
            for part in parts.by_ref() {
                let state = b.behaviour::<Parts>(&me, i);
                let plays = whole || [state.begin, true, state.end][part];
                let speed = state.speed;
                let clip = b.clip_time(id, &keys[part]).filter(|_| plays);
                if let Some((seconds, rate)) = clip {
                    b.play_ability_clip(&me, &keys[part], speed * rate);
                    return Step::Child(wait_for_fixed_seconds(seconds / speed));
                }
            }
            Step::Done
        });
        let run = b.start_battle_coroutine(Some(b.ability(a).behaviours[i].host), run);
        b.behaviour_mut::<Parts>(a, i).run = run;
    }
}
impl BehaviourClass for Oneshot {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Parts {
            speed: 0.,
            begin: false,
            end: false,
            run: CoroutineId::NULL,
            group: 0,
        })
    }
    /// 3116640, 311675C: compare the bundle speeds before the ability clamps its result.
    fn speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        _: SpeedTiming,
    ) -> Option<f32> {
        let id = b.ability_owner(a);
        let [begin, oneshot, end] = self.keys(b, a);
        let begin = (!self.first_only || b.ability(a).cast.first)
            .then(|| b.clip_time(id, begin))
            .flatten();
        let end = b.clip_time(id, end);
        let (length, rate) = b.clip_time(id, oneshot).unwrap_or((0., 1.));
        let ends = begin.map_or(0., |clip| clip.0) + end.map_or(0., |clip| clip.0);
        let mut scale = b.cooldown(a).as_float() / (ends + length);
        if self.least >= 0. {
            scale = scale.max(self.least);
        }
        if self.most >= 0. {
            scale = scale.min(self.most);
        }
        let (begin, end, speed) = (begin.is_some(), end.is_some(), 1. / scale);
        let state = b.behaviour_mut::<Parts>(a, i);
        let slower = speed < state.speed;
        (state.begin, state.end, state.speed) = (begin, end, speed);
        let playback = rate * speed;
        if self.slow_playing && slower && b.ability(a).cast.active {
            // 26B8854–26B8940: retime the current track and its baked markers, not the coroutine wait.
            if let Some(play) = &mut b.unit_mut(id).playback {
                play.speed = play.clip.speed * playback;
            }
        }
        Some(playback)
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        self.play(b, a, i, false);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        Self::clear(b, a, i);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            Self::clear(b, a, i);
        }
    }
}

/// CycleThreePartAnimation (31115C0): each cast plays the next of its groups.
#[derive(Debug)]
pub(crate) struct Cycle(pub Vec<Oneshot>);
impl Cycle {
    fn group(&self, b: &BattleController, a: &AbilityRef, i: usize) -> &Oneshot {
        &self.0[b.behaviour::<Parts>(a, i).group]
    }
}
impl BehaviourClass for Cycle {
    fn state(&self) -> Box<dyn PartState> {
        self.0[0].state()
    }
    /// 3111A74, 3111B90: of the group that comes next, also while another one plays.
    fn speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        timing: SpeedTiming,
    ) -> Option<f32> {
        self.group(b, a, i).speed(b, a, i, timing)
    }
    /// 3111734 binds the clips before the first step of the coroutine counts on (3111FAC). Nothing resets the count.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let group = self.group(b, a, i);
        let own = b.behaviour_mut::<Parts>(a, i);
        own.group = (own.group + 1) % self.0.len();
        group.play(b, a, i, true);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        Oneshot::clear(b, a, i);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            Oneshot::clear(b, a, i);
        }
    }
}
