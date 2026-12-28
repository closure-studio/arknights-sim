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
#[derive(Clone, Default)]
pub(crate) struct AnimationHook {
    pub when: Option<Arc<Check>>,
    pub pairs: Vec<[String; 2]>,
    pub excluded: Vec<String>,
    pub disabled: Vec<[String; 2]>,
}
impl AnimationHook {
    pub fn key<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        if self.excluded.iter().any(|k| k == key) {
            return None;
        }
        Some(
            self.pairs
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
/// AnimationStateData 93FB3F0, keyed by timeline names on one skeleton.
pub(crate) struct SpineMix {
    pub(crate) default: f32,
    pub(crate) pairs: BTreeMap<String, BTreeMap<String, f32>>,
}

/// [source, target, intro], plus the attack path and turn refusal for a front-only target.
type Transition = ([String; 3], Option<(i64, Refusal)>);
#[derive(Clone, Default)]
pub(crate) struct Clips(
    pub BTreeMap<Arc<str>, Arc<Animation>>,
    pub Faces,
    pub Vec<Transition>,
    pub(crate) [Option<Arc<SpineMix>>; 3],
);
impl Clips {
    pub fn three(&self) -> bool {
        matches!(self.1, Faces::Three { .. })
    }
    /// 26F0A58: the first valid hook wins even if it leaves the key alone.
    pub fn resolve(
        &self,
        key: &str,
        hooks: &[AnimationHook],
        battle: &crate::engine::BattleController,
        from: Option<&str>,
    ) -> Option<&Arc<Animation>> {
        let active = hooks
            .iter()
            .find(|h| h.when.as_ref().is_none_or(|test| test(battle)));
        let Some(h) = active else {
            return self.0.get(key);
        };
        let target = h.key(key)?;
        // 26B0824: only playback checks the current raw name against the replaced key.
        if target.is_empty()
            || h.when.is_none()
                && from
                    .is_some_and(|name| h.disabled.iter().any(|p| p[0] == name && p[1] == target))
        {
            return None;
        }
        self.0.get(target)
    }
}
impl Animation {
    pub fn face(&self, index: usize, three: Faces) -> Option<usize> {
        if self.faces[index].is_some() {
            return Some(index);
        }
        match three {
            Faces::Standard => self.faces[0].as_ref().map(|_| 0),
            Faces::Three { fallback: true } => {
                [2, 0, 1].into_iter().find(|&i| self.faces[i].is_some())
            }
            Faces::Three { fallback: false } => None,
        }
    }
}

#[derive(Clone)]
struct Applied {
    clip: Arc<Animation>,
    time: f32,
}

#[derive(Clone)]
struct MixingFrom {
    clip: Arc<Animation>,
    time: Fp,
    duration: Fp,
}

/// SetAnimation 93FAEB4–93FAF34 falls back through an entry replaced before Apply.
#[derive(Clone, Default)]
pub(crate) struct SpinePlayback {
    applied: [Option<Applied>; 3],
    face: usize,
    track_time: f32,
    mixing: Option<MixingFrom>,
}

#[derive(Clone)]
pub(crate) struct Playback {
    pub by: Option<AbilityRef>,
    pub clip: Arc<Animation>,
    pub face: Arc<Timeline>,
    pub speed: f32,
    pub elapsed: f32,
    pub next: usize,
    pub queued: Option<Arc<Animation>>,
    /// Only this playback, including its queued target, needs the front skeleton.
    pub front_only: Option<Refusal>,
    pub just_handed_off: bool,
    pub(crate) spine: Option<Box<SpinePlayback>>,
}
impl Playback {
    /// 2704C50: read the actual previous track of this skeleton, not the requested animation key.
    pub fn start_spine(&mut self, clips: &Clips, face: usize) {
        if self.queued.is_some() {
            self.spine = None;
            return;
        }
        let table = clips.3[face].as_ref();
        if table.is_none() && self.spine.is_none() {
            return;
        }
        let spine = self.spine.get_or_insert_with(Default::default);
        spine.face = face;
        spine.track_time = self.elapsed;
        spine.mixing = table
            .zip(spine.applied[face].as_ref())
            .and_then(|(table, old)| {
                let from = old.clip.faces[face].as_ref()?;
                let seconds = table
                    .pairs
                    .get(from.name.as_ref())
                    .and_then(|row| row.get(self.face.name.as_ref()))
                    .copied()
                    .unwrap_or(table.default);
                let duration = Fp::from_float(seconds);
                (Fp::from_float(self.elapsed) < duration).then(|| MixingFrom {
                    clip: old.clip.clone(),
                    time: Fp::from_float(old.time),
                    duration,
                })
            });
    }

    /// 26B4424 / 2705D4C: synchronize from Spine trackTime, then force Apply(0) on the other face.
    pub fn sync_face(&mut self, clips: &Clips, index: usize, face: Arc<Timeline>) {
        let time = self.spine.as_ref().map_or(self.elapsed, |s| s.track_time);
        self.elapsed = (time / self.face.duration * face.duration).clamp(0., 1.);
        self.next = face.markers.partition_point(|(t, _)| *t < self.elapsed);
        self.face = face;
        self.start_spine(clips, index);
        self.apply_spine(0.);
    }

    /// 26B9A20–9A9C: Spine advances after the baked events, even if a callback replaced the track.
    pub fn apply_spine(&mut self, dt: f32) {
        let Some(spine) = &mut self.spine else { return };
        spine.track_time += dt * self.speed;
        let end = self.face.duration;
        let time = if self.clip.looping && end > 0. {
            spine.track_time % end
        } else {
            spine.track_time.min(end)
        };
        spine.applied[spine.face] = Some(Applied {
            clip: self.clip.clone(),
            time,
        });
    }

    pub fn advance(&mut self, dt: f32) {
        self.elapsed += dt * self.speed;
        let Some(spine) = &mut self.spine else { return };
        if let Some(from) = &mut spine.mixing {
            // 2703988–39A8: the source advances in FP at the destination's current speed.
            from.time = from.time + Fp::from_float(self.speed) * Fp::from_float(dt);
            if Fp::from_float(self.elapsed) >= from.duration {
                spine.mixing = None;
            }
        }
    }

    pub fn mix(&self, face: usize) -> Option<(&Animation, f32, f32)> {
        let spine = self.spine.as_ref().filter(|s| s.face == face)?;
        let from = spine.mixing.as_ref()?;
        let weight = (self.elapsed / from.duration.as_float()).clamp(0., 1.);
        Some((&from.clip, from.time.as_float(), weight))
    }

    pub fn start_queued(&mut self, index: usize, elapsed: f32) {
        let Some(clip) = &self.queued else { return };
        let Some(face) = &clip.faces[index] else {
            return;
        };
        self.face = face.clone();
        self.clip = clip.clone();
        self.queued = None;
        self.elapsed = elapsed;
        self.next = 0;
    }
    /// AnimationEvent.Update (27044B8): equality is not a crossing. Consume one at a time because a
    /// callback can replace the animation, even with another occurrence of the very same clip.
    pub fn next_marker(&mut self) -> Option<Marker> {
        loop {
            if let Some(&(time, event)) = self.face.markers.get(self.next) {
                if self.elapsed <= time {
                    return None;
                }
                self.next += 1;
                return Some(event);
            }
            if !self.clip.looping || self.elapsed <= self.face.duration || self.face.duration <= 0.
            {
                return None;
            }
            self.elapsed -= self.face.duration;
            self.next = 0;
        }
    }
}
