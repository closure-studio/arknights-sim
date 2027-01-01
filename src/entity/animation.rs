//! Runtime animation rows. Logical keys and animation names are different (26B041C).
use crate::engine::Fp;
use crate::entity::{AbilityRef, MountKind, MountTrack, Refusal};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Marker {
    Attack,
    AttackFinished,
    Start,
    End,
}

#[derive(Clone)]
pub(crate) struct Timeline {
    pub name: Arc<str>,
    pub duration: f32,
    pub markers: Arc<[(f32, Marker)]>,
}

impl Timeline {
    /// TrackEntry.AnimationTime 93F9340 wraps loops but clamps one-shots.
    fn time(&self, looping: bool, time: f32) -> f32 {
        if looping && self.duration > 0. {
            time % self.duration
        } else {
            time.min(self.duration)
        }
    }
}

#[derive(Clone)]
pub(crate) struct Animation {
    pub faces: [Option<Arc<Timeline>>; 3],
    /// Baked mount tracks, present only on the faces that supply them.
    pub mounts: BTreeMap<MountKind, Arc<MountTrack>>,
    pub speed: f32,
    pub looping: bool,
}

type Check = dyn Fn(&crate::engine::BattleController) -> bool
    + Send
    + Sync
    + std::panic::UnwindSafe
    + std::panic::RefUnwindSafe;
/// 33530C0: no index means the mode current at execution, not at load.
#[derive(Clone, Debug)]
pub(crate) struct AnimationChange {
    pub mode: Option<usize>,
    pub pairs: Vec<[String; 2]>,
    pub overwrite: bool,
}

#[derive(Clone, Default)]
pub(crate) struct AnimationHook {
    pub path: i64,
    pub when: Option<Arc<Check>>,
    pub pairs: Vec<[String; 2]>,
    pub excluded: Vec<String>,
    pub disabled: Vec<[String; 2]>,
}
impl AnimationHook {
    pub fn key<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        self.replace(key, &self.pairs)
    }
    fn replace<'a>(&'a self, key: &'a str, pairs: &'a [[String; 2]]) -> Option<&'a str> {
        if self.excluded.iter().any(|k| k == key) {
            return None;
        }
        Some(
            pairs
                .iter()
                .find(|p| p[0] == key)
                .map_or(key, |p| p[1].as_str()),
        )
    }
}
#[derive(Clone, Copy, Default)]
pub(crate) enum Faces {
    #[default]
    Standard,
    Three {
        fallback: bool,
    },
}
/// 93FB480: an explicit zero wins over the default. Names belong to this skeleton.
#[derive(Default)]
pub(crate) struct SpineMix {
    pub default: f32,
    pub pairs: BTreeMap<String, BTreeMap<String, f32>>,
}
impl SpineMix {
    pub fn duration(&self, from: &str, to: &str) -> f32 {
        self.pairs
            .get(from)
            .and_then(|row| row.get(to))
            .copied()
            .unwrap_or(self.default)
    }
}

/// 26BBA48: the intro is a raw one-shot, not another request through the unit's animation keys.
/// `None` marks a custom edge whose raw intro is absent from every skeleton (93FAE74 / 26B8E58).
#[derive(Clone)]
pub(crate) struct Transition {
    pub from: String,
    pub to: String,
    pub intro: Option<Arc<Animation>>,
    pub attack: Option<(i64, bool)>,
    pub front: Option<Refusal>,
}
/// 26BBE80 names a combined skin after its key, not after any of its paths.
#[derive(Default)]
pub(crate) struct SpineSkins {
    pub initial: Vec<Arc<str>>,
    pub keys: Vec<Arc<str>>,
    pub reset: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Clips(
    pub BTreeMap<Arc<str>, Arc<Animation>>,
    pub Faces,
    pub Vec<Transition>,
    /// BakedAnimData.skipZeroFrameUpdate by face key (270501C).
    pub BTreeMap<Arc<str>, bool>,
    pub [Option<Arc<SpineMix>>; 3],
    pub Option<Arc<super::Mesh>>,
    pub Option<Arc<SpineSkins>>,
);
impl Clips {
    pub fn mesh(&self) -> Option<&Arc<super::Mesh>> {
        self.5.as_ref()
    }
    /// OnSetAnimation 2702970–27029A0 looks up the raw clip name, not the current face.
    pub fn refresh_on_set(&self, name: &str) -> bool {
        self.3.get(name) == Some(&false)
    }
    /// 26B4B98–BC4: reset can refresh Default, but OnReset does not clear the point cache.
    pub fn reset_mounts(&self, previous: Option<MountSample>) -> Option<MountSample> {
        let Some(clip) = self.0.get("Default") else {
            return previous;
        };
        let face = clip.faces[0].as_ref()?;
        let refresh = self.refresh_on_set(&face.name);
        if !refresh && previous.is_some() {
            return previous;
        }
        Some(MountSample {
            clip: clip.clone(),
            face: refresh.then_some(0),
            time: 0.,
            from: None,
        })
    }
    pub fn three(&self) -> bool {
        matches!(self.1, Faces::Three { .. })
    }
    /// 26F0A58: the first valid hook wins even if it leaves the key alone.
    pub fn resolve_key<'a>(
        key: &'a str,
        unit: &'a crate::entity::Unit,
        battle: &crate::engine::BattleController,
        from: Option<&str>,
    ) -> Option<&'a str> {
        let active = unit.modes[unit.mode]
            .animations
            .iter()
            .find(|h| h.when.as_ref().is_none_or(|test| test(battle)));
        let Some(h) = active else {
            return Some(key);
        };
        let pairs = unit.animation_pairs.get(&h.path).unwrap_or(&h.pairs);
        if unit
            .animation_excluded
            .get(&h.path)
            .unwrap_or(&h.excluded)
            .iter()
            .any(|k| k == key)
        {
            return None;
        }
        let target = pairs
            .iter()
            .find(|p| p[0] == key)
            .map_or(key, |p| p[1].as_str());
        // 26B0824: only playback checks the current raw name against the replaced key.
        if target.is_empty()
            || h.when.is_none()
                && from
                    .is_some_and(|name| h.disabled.iter().any(|p| p[0] == name && p[1] == target))
        {
            return None;
        }
        Some(target)
    }
}
impl Animation {
    pub fn face(&self, index: usize, three: Faces) -> Option<usize> {
        if self.faces[index].is_some() {
            return Some(index);
        }
        match three {
            Faces::Standard => [0, 1].into_iter().find(|&i| self.faces[i].is_some()),
            Faces::Three { fallback: true } => {
                [2, 0, 1].into_iter().find(|&i| self.faces[i].is_some())
            }
            Faces::Three { fallback: false } => None,
        }
    }
}

/// 2704C50: only the immediate predecessor, not a blend of the previous blend.
#[derive(Clone)]
pub(crate) struct Mixing {
    pub clip: Arc<Animation>,
    pub face: usize,
    pub time: Fp,
    pub duration: Fp,
}
#[derive(Clone)]
pub(crate) struct MountSample {
    pub clip: Arc<Animation>,
    /// A newly allocated cache point has no parent until the first refresh (2706BC8).
    pub face: Option<usize>,
    pub time: f32,
    pub from: Option<Mixing>,
}

#[derive(Clone, Default)]
pub(crate) struct SpineState {
    tracks: [SkeletonTrack; 3],
    index: usize,
}
#[derive(Clone, Default)]
pub(crate) struct SkeletonTrack {
    // SetAnimation rolls an unapplied request back to its predecessor (93FAEB4–AF34).
    applied: Option<(Arc<Animation>, f32)>,
    current: Option<Arc<Animation>>,
    /// A deactivated skeleton keeps its next entry even when the bake drops the mix (26A5198).
    queued: Option<(Arc<Animation>, f32)>,
    // 26BBAF8: the cached request can name the target while the intro is playing.
    requested: Option<Arc<str>>,
    /// SkeletonAnimation.loop (+138), written at 26B8AE8 before any intro lookup and copied on turn (26B42D4).
    pub looping: bool,
    pub time: f32,
    pub last: f32,
    next_last: f32,
    pub from: Option<Mixing>,
}
impl SkeletonTrack {
    fn matches(&self, face: &Timeline, looping: bool) -> bool {
        self.requested.as_ref() == Some(&face.name)
            && self.current.as_ref().is_some_and(|c| c.looping == looping)
    }
    fn start(&mut self, clips: &Clips, index: usize, target: &Timeline, time: f32) {
        self.queued = None;
        self.time = time;
        self.last = -1.;
        self.next_last = -1.;
        self.from = None;
        let Some(mix) = &clips.4[index] else { return };
        let Some((clip, elapsed)) = &self.applied else {
            return;
        };
        let Some(face) = &clip.faces[index] else {
            return;
        };
        let duration = mix.duration(&face.name, &target.name);
        if duration > 0. && time < duration {
            self.from = Some(Mixing {
                clip: clip.clone(),
                face: index,
                time: Fp::from_float(*elapsed),
                duration: Fp::from_float(duration),
            });
        }
    }
}
impl SpineState {
    pub fn track(&mut self) -> &mut SkeletonTrack {
        &mut self.tracks[self.index]
    }
    pub fn apply(&mut self, index: usize, clip: &Arc<Animation>, step: f32) {
        self.index = index;
        let track = self.track();
        // 93F733C–7398 tests the previous track time, before adding this frame's delta.
        if let Some((next, delay)) = &track.queued {
            if track.time >= *delay {
                track.time -= delay;
                track.next_last = -1.;
                track.current = Some(next.clone());
                track.queued = None;
            }
        }
        let clip = track.current.as_ref().unwrap_or(clip);
        let Some(face) = &clip.faces[index] else {
            return;
        };
        // 93F7310 copies nextAnimationLast before the step, 93F85DC writes it at Apply.
        track.last = track.next_last;
        track.time += step;
        track.next_last = face.time(clip.looping, track.time);
        track.applied = Some((clip.clone(), track.next_last));
    }
}

#[derive(Clone)]
pub(crate) struct Playback {
    pub spine: SpineState,
    pub by: Option<AbilityRef>,
    pub clip: Arc<Animation>,
    pub face: Arc<Timeline>,
    pub speed: f32,
    pub elapsed: f32,
    /// 270395C: cumulative time from which the baked pose and event clock are sampled.
    pub loop_time: f32,
    pub delta: f32,
    pub next: usize,
    pub queued: Option<Arc<Animation>>,
    /// Until the first clip with both faces, turning would need an unexported track.
    pub front_only: Option<Refusal>,
    /// During the bake handoff the skeleton still shows the intro (93F734C).
    pub handoff_from: Option<Arc<Animation>>,
}
impl Playback {
    pub fn spine_clip(&self) -> &Arc<Animation> {
        self.handoff_from
            .as_ref()
            .or(self.spine.tracks[self.spine.index].current.as_ref())
            .unwrap_or(&self.clip)
    }
    pub fn spine_name(&self) -> &str {
        &self.spine_clip().faces[self.spine.index]
            .as_ref()
            .expect("playing skeleton has a track")
            .name
    }
    /// AnimationName 9432AE4 leaves a matching loop alone; only a turn seeks it (26B4424).
    /// `sync` has the time of the skeleton that showed before and its last applied one.
    pub fn start(&mut self, clips: &Clips, index: usize, sync: Option<(f32, f32)>) {
        self.spine.index = index;
        let track = self.spine.track();
        let continuing = self.clip.looping && track.matches(&self.face, true);
        let requested = self.queued.as_ref().unwrap_or(&self.clip);
        track.requested = requested.faces[index].as_ref().map(|f| f.name.clone());
        track.looping = requested.looping;
        track.current = Some(self.clip.clone());
        if !continuing {
            track.start(clips, index, &self.face, sync.map_or(0., |s| s.0));
        } else if let Some((time, _)) = sync {
            track.time = time;
        }
        // 2702818/284C: during an event the applied track is one step behind the event clock.
        self.loop_time = if self.clip.looping { track.time } else { 0. };
        self.elapsed = self.face.time(self.clip.looping, track.time);
        // 26B43AC / 93FD064 sets both clocks; 270548C skips only strictly older markers.
        let before = if let Some((_, last)) = sync {
            track.last = last;
            track.next_last = last;
            last
        } else {
            self.elapsed
        };
        let past = self.face.markers.partition_point(|(t, _)| *t < before);
        // OnSyncAnimationState calls _UpdateBakedData before the forced zero-delta update (2705D64).
        self.next = if self.clip.looping && self.face.duration > 0. && self.elapsed < self.delta {
            0
        } else if continuing && sync.is_none() {
            self.next.max(past)
        } else {
            past
        };
    }
    /// 93FB388 → 2705774/84: AddAnimation subtracts the pair's fade before converting to FP.
    pub fn mix_delay(&self, clips: &Clips, index: usize) -> Option<f32> {
        let target = self.queued.as_ref()?.faces[index].as_ref()?;
        let fade = clips.4[index]
            .as_ref()
            .map_or(0., |m| m.duration(&self.face.name, &target.name));
        Some(self.face.duration - fade)
    }
    /// 26B16FC: a resumed skeleton can still have a next entry after the bake lost its queue.
    pub fn mix_target(&self) -> Option<&Arc<Animation>> {
        if self.handoff_from.is_some() {
            return Some(&self.clip);
        }
        self.queued.as_ref().or_else(|| {
            let (clip, _) = self.spine.tracks[self.spine.index].queued.as_ref()?;
            Some(clip)
        })
    }
    /// 26B4474 rebinds without a setter; 26B17A0 assigns the queued name without forcing it.
    pub fn rebind_face(
        &mut self,
        clips: &Clips,
        index: usize,
        target: Option<Arc<Animation>>,
    ) -> bool {
        let src_loop = self.spine.track().looping;
        if let Some(delay) = self.mix_delay(clips, self.spine.index) {
            self.spine.track().queued = self.queued.clone().map(|clip| (clip, delay));
        }
        let track = &mut self.spine.tracks[index];
        self.queued = None;
        self.handoff_from = None;
        let clip = if let Some(mut clip) = target {
            if clip.looping != src_loop {
                Arc::make_mut(&mut clip).looping = src_loop;
            }
            let face = clip.faces[index].as_ref().expect("validated mix target");
            if !track.matches(face, clip.looping) {
                track.start(clips, index, face, 0.);
                track.current = Some(clip.clone());
                track.requested = Some(face.name.clone());
            }
            track.looping = clip.looping;
            clip
        } else {
            // Both skeletons start with Default (26A5B24/5B6C, 26B4B98).
            let Some(clip) = track.current.as_ref().or_else(|| clips.0.get("Default")) else {
                return false;
            };
            let mut clip = clip.clone();
            if track.current.is_some() && clip.looping != track.looping {
                Arc::make_mut(&mut clip).looping = track.looping;
            }
            clip
        };
        let Some(face) = &clip.faces[index] else {
            return false;
        };
        self.spine.index = index;
        self.face = face.clone();
        self.clip = clip.clone();
        self.elapsed = face.time(clip.looping, track.time);
        self.loop_time = if clip.looping { track.time } else { 0. };
        // 2702840, 270548C: only events strictly before the last application have passed.
        self.next = face.markers.partition_point(|(t, _)| *t < track.next_last);
        true
    }
    pub fn advance(&mut self, dt: Fp) {
        let step = dt.as_float() * self.speed;
        // 27038E8–3914: m_currentDelta uses the previous time, not the speed.
        self.delta = self.elapsed * dt.as_float();
        self.elapsed += step;
        if self.clip.looping {
            self.loop_time += step;
            let length = Fp::from_float(self.face.duration);
            if length != Fp::from(0) {
                // 2704100–4168: wrap before checking events, even at equality.
                let time = self.loop_time % length.as_float();
                if Fp::from_float(self.elapsed) > length || time < self.delta {
                    self.next = 0;
                }
                self.elapsed = time;
            }
        }
        if let Some(from) = &mut self.spine.track().from {
            from.time = from.time + Fp::from_float(self.speed) * dt;
        }
    }
    pub fn mount_sample(&mut self) -> MountSample {
        let time = self.elapsed;
        let face = self.spine.index;
        let track = self.spine.track();
        if track
            .from
            .as_ref()
            .is_some_and(|m| Fp::from_float(time) >= m.duration)
        {
            track.from = None;
        }
        MountSample {
            clip: self.clip.clone(),
            face: Some(face),
            time,
            from: track.from.clone(),
        }
    }
    pub fn start_queued(&mut self, index: usize, elapsed: f32) {
        let Some(clip) = self.queued.take() else {
            return;
        };
        let face = clip.faces[index].as_ref().expect("validated mix target");
        self.face = face.clone();
        self.handoff_from = Some(std::mem::replace(&mut self.clip, clip));
        self.spine.index = index;
        let track = self.spine.track();
        track.current = Some(self.clip.clone());
        track.time = elapsed;
        track.last = -1.;
        track.next_last = -1.;
        track.from = None;
        self.elapsed = elapsed;
        self.next = 0;
    }
    /// AnimationEvent.Update (27044B8): equality is not a crossing. Consume one at a time because a
    /// callback can replace the animation, even with another occurrence of the very same clip.
    pub fn next_marker(&mut self) -> Option<Marker> {
        let &(time, event) = self.face.markers.get(self.next)?;
        if self.elapsed <= time {
            return None;
        }
        self.next += 1;
        Some(event)
    }
}
