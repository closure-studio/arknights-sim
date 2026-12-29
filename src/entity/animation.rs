//! Runtime animation rows. Logical keys and animation names are different (26B041C).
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
/// [source, target, intro], plus the attack path and turn refusal for a front-only target.
type Transition = ([String; 3], Option<(i64, Refusal)>);
#[derive(Clone, Default)]
pub(crate) struct Clips(
    pub BTreeMap<Arc<str>, Arc<Animation>>,
    pub Faces,
    pub Vec<Transition>,
    /// BakedAnimData.skipZeroFrameUpdate by face key (270501C).
    pub BTreeMap<Arc<str>, bool>,
);
impl Clips {
    /// OnSetAnimation 2702970–27029A0 looks up the raw clip name, not the current face.
    pub fn refresh_on_set(&self, name: &str) -> bool {
        self.3.get(name) == Some(&false)
    }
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
pub(crate) struct Playback {
    pub by: Option<AbilityRef>,
    pub clip: Arc<Animation>,
    pub face: Arc<Timeline>,
    pub speed: f32,
    pub elapsed: f32,
    /// 270395C: cumulative loop time, independent of next_marker's event cursor.
    pub loop_time: f32,
    pub next: usize,
    pub queued: Option<Arc<Animation>>,
    /// Only this playback, including its queued target, needs the front skeleton.
    pub front_only: Option<Refusal>,
    pub just_handed_off: bool,
}
impl Playback {
    pub fn mount_sample(&self) -> (Arc<Animation>, f32) {
        // 2704100–270412C: fmodf wraps even at equality, before any marker is sent.
        let time = if self.clip.looping && self.face.duration > 0. {
            self.loop_time % self.face.duration
        } else {
            self.elapsed
        };
        (self.clip.clone(), time)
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
