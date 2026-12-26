//! Runtime animation rows. Logical keys and animation names are different (26B041C).
use crate::entity::{AbilityRef, MountKind, MountTrack};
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
    pub duration: f32,
    pub markers: Arc<[(f32, Marker)]>,
}

#[derive(Clone)]
pub(crate) struct Animation {
    pub faces: [Option<Arc<Timeline>>; 2],
    /// The mount points whose track the bake record has for every face.
    pub mounts: BTreeMap<MountKind, Arc<MountTrack>>,
    pub speed: f32,
    pub looping: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Clips(pub BTreeMap<Arc<str>, Arc<Animation>>);
impl Clips {
    /// A hook replaces a key once; the replacement is not looked up in the hook again (26F2320).
    pub fn resolve(&self, key: &str, pairs: &[(Arc<str>, Arc<str>)]) -> Option<&Arc<Animation>> {
        let pair = pairs.iter().find(|(from, _)| **from == *key);
        self.0.get(pair.map_or(key, |(_, to)| to.as_ref()))
    }
}

#[derive(Clone)]
pub(crate) struct Playback {
    pub by: Option<AbilityRef>,
    pub clip: Arc<Animation>,
    pub face: Arc<Timeline>,
    pub speed: f32,
    pub elapsed: f32,
    pub next: usize,
}
impl Playback {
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
