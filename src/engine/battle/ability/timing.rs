//! EasyToStartAbility and AbstractAnimatedAbility. Only the current cast freezes its duration.
use super::{AbilityClass, BuffList};
use crate::engine::{
    Arg, BattleController, Fp, InstanceId, PeriodicTimer, Routine, Step, UnitEvent,
    wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityRef, Clips, FinishReason, Marker, Playback, SPLASH, SpeedTiming, States, TargetSource,
    TargetTiming,
};
use crate::trace::Event;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ResetAt {
    Never,
    Half,
    Frame,
    Epsilon,
}
#[derive(Clone, Debug)]
pub(crate) struct EasyToStart {
    pub event: bool,
    pub break_on_death: bool,
    pub reset: ResetAt,
}
impl AbilityClass for EasyToStart {
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        b.standard_cast_start(a);
        b.ability_mut(a).cast.duration = b.duration(a);
    }
    fn wait_predelay(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        let stop = self.break_on_death;
        let me = a.clone();
        if self.event {
            return b.wait_ability_event(a, UnitEvent::Attack, b.ability(a).cast.duration, stop);
        }
        if !stop {
            return wait_for_fixed_seconds_fp(b.pre_delay(a));
        }
        wait_while_for_fixed_seconds_fp(
            move |b| b.input_target(&me).is_some_and(|id| b.alive(id)),
            b.pre_delay(a),
        )
    }
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        b.standard_cast_end(a, reason);
        let own = b.ability(a);
        if own.cast.duration.near(b.cooldown(a))
            && self
                .reset
                .due(own.cooldown.remaining, b.delta_play_time_fp())
        {
            b.ability_mut(a).cooldown.make_ready();
        }
    }
}
impl ResetAt {
    /// 306E2D8: the two comparisons do not use the same clock.
    pub(crate) fn due(self, remaining: Fp, step: Fp) -> bool {
        match self {
            Self::Never => false,
            Self::Half => remaining.below(super::super::HALF_FIXED_DELTA_TIME_FP),
            Self::Frame => remaining.below(step),
            Self::Epsilon => remaining.at_most(Fp::from(0)),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Clock {
    Attack,
    Animation,
    Specified,
    Board(Arc<str>),
}
#[derive(Clone, Debug)]
pub(crate) enum Face {
    Target,
    Default,
    Front,
    First,
    Keep,
}
#[derive(Clone, Debug)]
pub(crate) struct Animated {
    pub base: EasyToStart,
    pub clock: Clock,
    pub period: f32,
    pub delay: f32,
    pub escape: Fp,
    pub cap: f32,
    pub keys: [Arc<str>; 3],
    pub ends: [Arc<str>; 3],
    pub face: Face,
    pub force_face: bool,
    pub first_down: bool,
    pub only_last: bool,
    pub slow: bool,
    pub ignore_palsy: bool,
    pub source: TargetSource,
    pub timing: TargetTiming,
    pub include: bool,
    pub empty: bool,
    pub buffs: BuffList,
}
enum ClipRate {
    Multiplier(f32),
    Effective(f32),
}

#[derive(Clone, Copy, Default)]
struct Times {
    period: f32,
    duration: Fp,
    pre: Fp,
    speed: f32,
    scale: f32,
}

/// GetConvertedAnimSlowDown 2BF79B0. The coefficient on the missing fraction is exactly one.
pub(crate) fn anim_slow_down(b: &BattleController, id: InstanceId) -> f32 {
    b.unit(id)
        .get(crate::entity::Attribute::SlowDown)
        .clamp(Fp::from_float(0.03), Fp::from(4))
        .as_float()
}
impl Animated {
    /// 306C320-5BC. The scale belongs to the default key, not the directional key actually played.
    fn times(&self, b: &BattleController, a: &AbilityRef) -> Times {
        let mut out = *b.ability(a).own.get::<Times>();
        out.duration = b.cooldown(a);
        let mut scale = 1.;
        let mut speed = 1.;
        let id = b.ability_owner(a);
        let cap = self.cap;
        if let Some((mut length, rate)) = b.clip_time(id, &self.keys[0]) {
            speed = rate;
            let slow = b.slowed(a).then(|| anim_slow_down(b, id));
            if let (Clock::Animation, Some(factor)) = (&self.clock, slow) {
                length /= factor;
                speed *= factor;
            }
            let ratio = out.duration.as_float() / length;
            scale = ratio.max(0.1);
            if cap >= 0. {
                scale = scale.min(slow.map_or(cap, |factor| (cap / factor).min(2.5)));
            }
            out.duration = Fp::from_float(length * scale);
        }
        out.pre = if self.base.event {
            out.duration
        } else {
            out.duration.min(Fp::from_float(self.delay * scale))
        };
        out.scale = scale;
        out.speed = speed;
        out
    }
    fn key(&self, b: &BattleController, a: &AbilityRef, keys: &[Arc<str>; 3]) -> Option<Arc<str>> {
        let unit = b.unit(b.ability_owner(a));
        let facing = crate::entity::parse_direction(unit.face_to, 0.);
        let direction = if matches!(self.face, Face::Target) {
            facing
        } else {
            unit.direction
        };
        let down =
            direction == 2 || self.first_down && matches!(self.face, Face::First) && facing == 2;
        let index = if !keys[1].is_empty() && down {
            1
        } else if !keys[2].is_empty() && direction == 0 {
            2
        } else {
            0
        };
        (!keys[index].is_empty()).then(|| keys[index].clone())
    }
}
impl AbilityClass for Animated {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Times {
            period: self.period,
            ..Times::default()
        });
    }
    fn pre_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Times>().pre
    }
    fn duration(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Times>().duration
    }
    fn escape_time(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        self.escape
    }
    fn ignores_palsy(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.ignore_palsy
    }
    fn sees_camouflage(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.dynamic_type(a) || b.attack_type(a) == SPLASH
    }
    fn slowed(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.slow
            && b.unit(b.ability_owner(a))
                .get(crate::entity::Attribute::SlowDown)
                != Fp::from(1)
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        self.source
    }
    fn target_timing(&self, _: &BattleController, _: &AbilityRef) -> TargetTiming {
        self.timing
    }
    fn allows_no_target(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.empty || self.base.allows_no_target(b, a)
    }
    fn always_include(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.include
    }
    fn passives(&self, _: &BattleController, _: &AbilityRef) -> BuffList {
        Arc::default()
    }
    fn active_buffs(&self, _: &BattleController, _: &AbilityRef) -> BuffList {
        self.buffs.clone()
    }
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        let period = b.ability(a).own.get::<Times>().period;
        match self.clock {
            Clock::Attack => b.unit(b.ability_owner(a)).attack_time(),
            Clock::Animation if b.slowed(a) => {
                Fp::from_float(period / anim_slow_down(b, b.ability_owner(a)))
            }
            _ => Fp::from_float(period),
        }
    }
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        let value = match &self.clock {
            // 306B258 hands `_cooldown` itself to the animator, which writes 0 for a key that it does not play.
            Clock::Animation => Some(
                b.clip_time(id, &self.keys[0])
                    .map_or(0., |(length, _)| length),
            ),
            Clock::Board(key) => b.board(Some(&b.ability(a).board)).number(key),
            _ => None,
        };
        b.ability_mut(a).own.get_mut::<Times>().period = value.unwrap_or(self.period);
        self.base.attach(b, a, id, dummy);
        b.update_cooldown(a, b.cooldown(a), false, true);
    }
    fn update_speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        when: SpeedTiming,
    ) -> Option<f32> {
        if when != SpeedTiming::Force {
            return None;
        }
        let times = self.times(b, a);
        *b.ability_mut(a).own.get_mut() = times;
        Some(b.anim_speed(a))
    }
    fn attack_time_changed(&self, b: &mut BattleController, a: &AbilityRef, time: Fp) {
        if matches!(self.clock, Clock::Attack) {
            b.refresh_speed(a, SpeedTiming::Force);
            let period = b.cooldown(a);
            b.ability_mut(a).cooldown.retime(period);
        }
        b.behaviours(a, |b, c, i| c.attack_time_changed(b, a, i, time));
    }
    fn slow_down_changed(&self, b: &mut BattleController, a: &AbilityRef) {
        if !self.slow {
            return;
        }
        b.refresh_speed(a, SpeedTiming::Force);
        if matches!(self.clock, Clock::Animation) {
            let period = b.cooldown(a);
            b.ability_mut(a).cooldown.retime(period);
        }
    }
    fn anim_key(&self, b: &BattleController, a: &AbilityRef) -> Option<Arc<str>> {
        self.key(b, a, &self.keys)
    }
    fn face(&self, b: &mut BattleController, a: &AbilityRef) {
        let id = b.ability_owner(a);
        match self.face {
            Face::Target => {
                let point = b
                    .input_target(a)
                    .map_or(b.ability(a).cast.point, |id| b.ability_position(id));
                b.face_point(id, point, self.force_face);
            }
            Face::First => {
                if let Some(first) = b
                    .ability(a)
                    .cast
                    .targets
                    .first()
                    .and_then(|p| p.lock(b))
                    .filter(|&id| b.alive(id))
                {
                    b.face_point(id, b.ability_position(first), self.force_face);
                }
            }
            Face::Default => b.face_direction(id, self.force_face),
            Face::Front => b.face_front(id, self.force_face),
            Face::Keep => {}
        }
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.cast_start(b, a);
        let Some(id) = b.ability(a).owner.lock(b) else {
            return;
        };
        b.face(a);
        if let Some(key) = b.anim_key(a) {
            // 306B3DC–3F0: the default key supplies the multiplier, not the final rate.
            let rate = ClipRate::Multiplier(b.anim_speed(a));
            b.play_clip(id, Some(a.clone()), &key, rate, true);
        }
    }
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        let Some(id) = b.ability(a).owner.lock(b) else {
            return;
        };
        let owner = b.unit(id);
        if self.only_last && b.is_enemy(id) && b.last_attack_or_combat(id) != Some(a) {
            return;
        }
        if self.ends[0].is_empty() || !owner.can_use_ability() {
            return;
        }
        if matches!(self.clock, Clock::Attack)
            && !b.ability(a).cooldown.progress().below(Fp::from(1))
            && !b.duration(a).below(b.cooldown(a))
            && !self.escape.above(Fp::from(0))
        {
            return;
        }
        if let Some(key) = self.key(b, a, &self.ends) {
            b.play_clip(id, Some(a.clone()), &key, ClipRate::Multiplier(1.), true);
            if let Some(play) = &mut b.unit_mut(id).playback {
                play.by = None;
            }
        }
    }
}

impl BattleController {
    /// 3110F68–6C: the original animation's speed before behaviour overrides and clamping.
    pub(crate) fn anim_speed(&self, a: &AbilityRef) -> f32 {
        let times = self.ability(a).own.get::<Times>();
        (1. / times.scale) * times.speed
    }
    pub(crate) fn anim_scale(&self, a: &AbilityRef) -> f32 {
        self.ability(a).own.get::<Times>().scale
    }
    /// AbstractAnimatedAbility.ApplyAttackTime 306B000, before the virtual cooldown read at 306C320.
    pub(crate) fn apply_attack_time(&mut self, a: &AbilityRef, time: Fp) {
        let ability = self.ability_mut(a);
        let Some(times) = ability.own.find_mut::<Times>() else {
            return;
        };
        times.period = time.as_float();
        times.duration = time;
        ability.cooldown.retime(time);
        self.refresh_speed(a, SpeedTiming::Force);
    }
    pub(crate) fn change_cooldown(
        &mut self,
        a: &AbilityRef,
        period: Fp,
        wait: bool,
        keep_past: bool,
    ) {
        let timer = &mut self.ability_mut(a).cooldown;
        let elapsed = timer.period - timer.remaining;
        *timer = PeriodicTimer::new(period);
        if keep_past {
            timer.remaining = (period - elapsed).max(Fp::from(0));
        } else if wait {
            timer.restart();
        }
    }
    /// 2692AE8. Lower component indices get the last word.
    pub(crate) fn refresh_speed(&mut self, a: &AbilityRef, when: SpeedTiming) {
        let mut speed = self.update_speed(a, when);
        for i in (0..self.ability(a).behaviours.len()).rev() {
            let class = self.ability(a).behaviours[i].class.clone();
            speed = class.speed(self, a, i, when).or(speed);
        }
        if let Some(speed) = speed {
            self.ability_mut(a).speed = speed.clamp(0.01, 100.);
        }
    }
    /// WaitForNextEvent 306EB98: a stopped coroutine never reaches the unsubscribe step.
    pub(crate) fn wait_ability_event(
        &mut self,
        a: &AbilityRef,
        event: UnitEvent,
        limit: Fp,
        stop: bool,
    ) -> Routine {
        let owner = self.ability(a).owner;
        let Some(id) = owner.lock(self) else {
            return wait_for_fixed_seconds_fp(Fp::from(0));
        };
        let me = a.clone();
        let before = self.ability(a).cast.attack_events;
        // Registering the same delegate again after an interrupt does not add another listener.
        let cb = self
            .ability_mut(a)
            .cast
            .attack_listener
            .get_or_insert_with(|| {
                Arc::new(move |b, _| {
                    let own = b.ability(&me);
                    b.record(Event::AnimEvent {
                        uid: own.owner.cached_uid(),
                        class: own.name.into(),
                    });
                    b.ability_mut(&me).cast.attack_events += 1;
                })
            })
            .clone();
        self.unit_mut(id).events.listen(event, true, &cb);
        let me = a.clone();
        let mut start = true;
        Routine::new(move |b| {
            if std::mem::take(&mut start) {
                let me = me.clone();
                return Step::Child(wait_while_for_fixed_seconds_fp(
                    move |b| {
                        b.ability(&me).cast.attack_events == before
                            && (!stop || b.input_target(&me).is_some_and(|id| b.alive(id)))
                    },
                    limit,
                ));
            }
            if let Some(id) = owner.lock(b) {
                b.unit_mut(id).events.forget(event, &cb);
            }
            Step::Done
        })
    }
    pub(crate) fn modify_animation_excluded(
        &mut self,
        id: InstanceId,
        keys: &[String],
        overwrite: bool,
    ) -> bool {
        if !overwrite && keys.is_empty() {
            return false;
        }
        let unit = self.unit_mut(id);
        let Some((path, defaults)) = unit
            .modes
            .get(unit.mode)
            .and_then(|mode| mode.animations.first().filter(|h| h.when.is_none()))
            .map(|h| (h.path, h.excluded.clone()))
        else {
            return false;
        };
        if overwrite {
            unit.animation_excluded.insert(path, keys.to_vec());
        } else {
            let excluded = unit.animation_excluded.entry(path).or_insert(defaults);
            for key in keys {
                if !excluded.contains(key) {
                    excluded.push(key.clone());
                }
            }
        }
        true
    }

    pub(crate) fn remove_animation_excluded(&mut self, id: InstanceId, keys: &[String]) -> bool {
        let unit = self.unit_mut(id);
        let Some((path, defaults)) = unit
            .modes
            .get(unit.mode)
            .and_then(|mode| mode.animations.first().filter(|h| h.when.is_none()))
            .map(|h| (h.path, h.excluded.clone()))
        else {
            return false;
        };
        let excluded = unit.animation_excluded.entry(path).or_insert(defaults);
        excluded.retain(|key| !keys.iter().any(|other| other == key));
        true
    }

    /// SimpleUnitAnimatorHooker.ChangeReplaceAnimPairs 26B2B94.
    pub(crate) fn change_animation_pairs(
        &mut self,
        id: InstanceId,
        change: &crate::entity::AnimationChange,
    ) -> bool {
        if !change.overwrite && change.pairs.is_empty() {
            return false;
        }
        let unit = self.unit_mut(id);
        let Some(mode) = unit.modes.get(change.mode.unwrap_or(unit.mode)) else {
            return false;
        };
        let Some(hook) = mode.animations.first().filter(|h| h.when.is_none()) else {
            return false;
        };
        if change.overwrite {
            unit.animation_pairs.insert(hook.path, change.pairs.clone());
        } else {
            let pairs = unit
                .animation_pairs
                .entry(hook.path)
                .or_insert_with(|| hook.pairs.clone());
            for pair in &change.pairs {
                if let Some(old) = pairs.iter_mut().find(|p| p[0] == pair[0]) {
                    old.clone_from(pair);
                } else {
                    pairs.push(pair.clone());
                }
            }
        }
        true
    }
    fn clip_key<'a>(&'a self, id: InstanceId, key: &'a str, play: bool) -> Option<&'a str> {
        let unit = self.unit(id);
        let from = play.then(|| unit.playback.as_ref().map_or("", Playback::spine_name));
        Clips::resolve_key(key, unit, self, from)
    }
    pub(crate) fn has_clip(&self, id: InstanceId, key: &str) -> bool {
        if let Some(mesh) = self.unit(id).clips.mesh() {
            return self
                .clip_key(id, key, false)
                .is_some_and(|k| mesh.clips.contains_key(k));
        }
        self.clip_time(id, key).is_some()
    }
    pub(crate) fn clip_time(&self, id: InstanceId, key: &str) -> Option<(f32, f32)> {
        let key = self.clip_key(id, key, false)?;
        let unit = self.unit(id);
        if let Some(mesh) = unit.clips.mesh() {
            return mesh.timing(key);
        }
        let clip = unit.clips.0.get(key)?;
        let face = clip.faces[clip.face(unit.animation_face(), unit.clips.1)?].as_ref()?;
        Some((face.duration / clip.speed, clip.speed))
    }
    pub(crate) fn play_state_clip(
        &mut self,
        id: InstanceId,
        key: &str,
        normalize: bool,
    ) -> Option<f32> {
        let speed = if normalize {
            // 2B5E1B0, 26AB85C, 26AB5FC: the mesh clip's length cancels its playback speed.
            if self.unit(id).clips.mesh().is_some() && self.has_clip(id, key) {
                let played = self.play_clip(id, None, key, ClipRate::Multiplier(1.), false);
                return Some(if played { 1. } else { 0. });
            }
            self.clip_time(id, key).map_or(1., |t| t.0)
        } else {
            1.
        };
        self.play_at_speed(id, key, speed)
    }
    /// PlayAnimation(string, float) 2BC801C. Returns how long that takes, unless there is no such clip.
    pub(crate) fn play_at_speed(&mut self, id: InstanceId, key: &str, speed: f32) -> Option<f32> {
        let Some((seconds, _)) = self.clip_time(id, key) else {
            // A missing export does not prove that the Unity clip is absent.
            if self.unit(id).clips.mesh().is_some() {
                self.play_clip(id, None, key, ClipRate::Multiplier(speed), false);
            }
            return None;
        };
        let played = self.play_clip(id, None, key, ClipRate::Multiplier(speed), false);
        Some(if played { seconds / speed } else { 0. })
    }
    /// SpineAnimator.UpdateTimeScale 26B8798: the clip that has been asked for goes on at `speed`.
    pub(crate) fn update_time_scale(&mut self, id: InstanceId, speed: f32) {
        let unit = self.unit_mut(id);
        let Some((key, multiplier)) = &mut unit.animator_state else {
            return;
        };
        let Some(clip) = unit.clips.0.get(key) else {
            return;
        };
        *multiplier = speed;
        if let Some(play) = &mut unit.playback {
            play.speed = clip.speed * speed;
        }
    }
    /// Unit.PlayAnimation 2BC8374, at the clip's own speed.
    pub(crate) fn play_animation(&mut self, id: InstanceId, key: &str, force: bool) -> bool {
        self.play_clip(id, None, key, ClipRate::Multiplier(1.), force)
    }
    pub(crate) fn play_scaled_ability_clip(&mut self, a: &AbilityRef, key: &str, speed: f32) {
        let id = self.ability_owner(a);
        self.play_clip(id, Some(a.clone()), key, ClipRate::Multiplier(speed), true);
    }
    pub(crate) fn play_ability_clip(&mut self, a: &AbilityRef, key: &str, speed: f32) {
        let id = self.ability_owner(a);
        self.play_clip(id, Some(a.clone()), key, ClipRate::Effective(speed), true);
    }
    fn play_clip(
        &mut self,
        id: InstanceId,
        by: Option<AbilityRef>,
        key: &str,
        rate: ClipRate,
        force: bool,
    ) -> bool {
        self.guard_front_mix(id);
        let Some(resolved) = self.clip_key(id, key, true) else {
            return false;
        };
        let unit = self.unit(id);
        if let Some(mesh) = unit.clips.mesh().cloned() {
            let Some(clip) = mesh.clips.get(resolved) else {
                return false;
            };
            // 26AB5C0/5F4: Unity owns this clock, not the fixed-step Spine playback.
            let unit = self.unit_mut(id);
            let (ClipRate::Multiplier(speed) | ClipRate::Effective(speed)) = rate;
            unit.animator_state = Some((clip.name.clone(), speed));
            clip.start(&mut unit.moved);
            return true;
        }
        let Some((resolved, clip)) = unit.clips.0.get_key_value(resolved) else {
            return false;
        };
        let (resolved, clip) = (resolved.clone(), clip.clone());
        // 26B89FC–8A50: save the request, then apply the resolved clip's speed before any intro.
        let (multiplier, speed) = match rate {
            ClipRate::Multiplier(m) => (m, clip.speed * m),
            ClipRate::Effective(s) => (s / clip.speed, s),
        };
        let Some(index) = clip.face(unit.animation_face(), unit.clips.1) else {
            return false;
        };
        if unit.clips.three() {
            if index != unit.animation_face() {
                let sign = if unit.left { -1. } else { 1. };
                let to = [(sign, 0.), (0., 1.), (0., -1.)][index];
                self.face_to(id, to, true, false);
            }
        } else {
            self.show_animation_face(id, index == 1);
        }
        let unit = self.unit(id);
        let index = unit.animation_face();
        let transition = unit.playback.as_ref().and_then(|current| {
            let target = clip.faces[index].as_ref().or(clip.faces[0].as_ref())?;
            unit.clips
                .2
                .iter()
                .find(|edge| edge.from == current.spine_name() && edge.to == target.name.as_ref())
        });
        let mut front_only = None;
        let (clip, face, queued) = if let Some(edge) = transition {
            let Some(middle) = edge.intro.clone() else {
                // 26B89FC–8E58, 93FAE74: missing raw intro throws before mutating the track,
                // keeping playback, queue and bake while taking over request, loop and speed.
                let unit = self.unit_mut(id);
                unit.animator_state = Some((resolved, multiplier));
                if let Some(current) = unit.playback.as_mut() {
                    current.speed = speed;
                    current.spine.track().looping = clip.looping;
                }
                return true;
            };
            let index = if let Some(cause) = &edge.front {
                let matches = edge.attack.is_none_or(|(path, targeted)| {
                    let attack = unit.modes[unit.mode]
                        .attack
                        .as_ref()
                        .or(unit.modes[unit.mode].combat.as_ref());
                    key == edge.to
                        && by.as_ref().is_some_and(|a| {
                            self.ability(a).path == path
                                && if targeted {
                                    crate::entity::parse_direction(unit.face_to, 0.) == 2
                                        && attack.is_some_and(|group| {
                                            group == a
                                                || self
                                                    .ability(group)
                                                    .children
                                                    .iter()
                                                    .any(|(c, _)| c == a)
                                        })
                                } else {
                                    unit.direction == 2 && Some(a) == attack
                                }
                        })
                });
                if unit.pose().back || !matches {
                    self.refuse_mix(id, cause.clone());
                    return false;
                }
                // A missing intro resumes the other skeleton; a missing target after a hit is distinct.
                front_only = edge.attack.map(|_| cause.clone());
                0
            } else {
                index
            };
            let face = middle.faces[index]
                .clone()
                .expect("validated transition face");
            (middle, face, Some(clip))
        } else {
            let Some(face) = clip.faces[index].clone() else {
                return false;
            };
            (clip, face, None)
        };
        let unit = self.unit_mut(id);
        unit.animator_state = Some((resolved, multiplier));
        // 27025D8–2674: a non-forced, same-face one-shot does not call OnSetAnimation after Stop.
        if force
            || clip.looping
            || unit
                .stopped_bake
                .as_ref()
                .is_some_and(|old| !Arc::ptr_eq(old, &face))
        {
            unit.stopped_bake = None;
        }
        // 27025E0: only one-shots skip the bake's resync to the last applied pose.
        if let Some(current) = unit.playback.as_mut().filter(|p| {
            !force
                && !clip.looping
                && !p.clip.looping
                && queued.is_none()
                && p.spine_name() == face.name.as_ref()
        }) {
            current.speed = speed;
            return true;
        }
        let (spine, next, delta) = unit
            .playback
            .take()
            .map(|p| (p.spine, p.next, p.delta))
            .or_else(|| unit.stopped_spine.take().map(|spine| (*spine, 0, 0.)))
            .unwrap_or_default();
        let mut play = Playback {
            spine,
            by,
            queued,
            front_only,
            handoff_from: None,
            clip,
            face,
            speed,
            elapsed: 0.,
            loop_time: 0.,
            delta,
            next,
        };
        play.start(&unit.clips, index, None);
        if unit.stopped_bake.is_none() && unit.clips.refresh_on_set(&play.face.name) {
            unit.mount_sample = Some(play.mount_sample());
        }
        unit.playback = Some(play);
        true
    }
    #[cfg(test)]
    pub(crate) fn tick_animation(&mut self, id: InstanceId, dt: f32) {
        self.tick_animation_fp(id, Fp::from_float(dt));
    }
    pub(crate) fn tick_animation_fp(&mut self, id: InstanceId, dt: Fp) {
        let front = self.guard_front_mix(id);
        let unit = self.unit_mut(id);
        let index = if front { 0 } else { unit.animation_face() };
        let Some(play) = &mut unit.playback else {
            return;
        };
        if unit.stopped_bake.is_some() {
            play.spine
                .apply(index, &play.clip, dt.as_float() * play.speed);
            return;
        }
        play.advance(dt);
        // 27039E8–3A0C: sample, emit, then check the queue the listener left behind.
        unit.mount_sample = Some(play.mount_sample());
        self.check_animation_markers(id);
        let unit = self.unit_mut(id);
        let index = unit.animation_face();
        let Some(play) = &mut unit.playback else {
            return;
        };
        play.handoff_from = None;
        play.spine
            .apply(index, &play.clip, dt.as_float() * play.speed);
        if let Some(delay) = play.mix_delay(&unit.clips, index) {
            let delay = Fp::from_float(delay);
            if Fp::from_float(play.elapsed) >= delay {
                // 27046BC: carry the excess; target markers wait for its first update.
                play.start_queued(index, play.elapsed - delay.as_float());
            }
        }
    }
    pub(in crate::engine::battle) fn check_animation_markers(&mut self, id: InstanceId) {
        while let Some(play) = &mut self.unit_mut(id).playback {
            let Some(marker) = play.next_marker() else {
                break;
            };
            let arg = play.by.clone().map_or(Arg::Nothing, Arg::Ability);
            let event = match marker {
                Marker::Attack => UnitEvent::Attack,
                Marker::AttackFinished => UnitEvent::AttackFinished,
                Marker::Start => UnitEvent::AnimationStart,
                Marker::End => UnitEvent::AnimationEnd,
            };
            self.emit(event, id, arg);
        }
    }
}
