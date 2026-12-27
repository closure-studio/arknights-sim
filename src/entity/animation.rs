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
    pub faces: [Option<Arc<Timeline>>; 3],
    /// The mount points whose track the bake record has for every face.
    pub mounts: BTreeMap<MountKind, Arc<MountTrack>>,
    pub speed: f32,
    pub looping: bool,
}

#[derive(Clone, Default)]
pub(crate) struct AnimationHook {
    pub when: Option<(String, i32)>,
    pub pairs: Vec<[String; 2]>,
}
#[derive(Clone, Default)]
pub(crate) struct Clips(pub BTreeMap<Arc<str>, Arc<Animation>>, pub Option<bool>);
impl Clips {
    /// 26F0A58: the first valid hook wins even if it leaves the key alone.
    pub fn resolve(
        &self,
        key: &str,
        hooks: &[AnimationHook],
        level: impl Fn(&str) -> Option<i32>,
    ) -> Option<&Arc<Animation>> {
        let active = hooks
            .iter()
            .find(|h| h.when.as_ref().is_none_or(|(k, n)| level(k) == Some(*n)));
        let pair = active.and_then(|h| h.pairs.iter().find(|p| p[0] == key));
        self.0.get(pair.map_or(key, |p| p[1].as_str()))
    }
}
impl Animation {
    pub fn face(&self, index: usize, three: Option<bool>) -> Option<usize> {
        if self.faces[index].is_some() {
            return Some(index);
        }
        match three {
            None => self.faces[0].as_ref().map(|_| 0),
            Some(true) => [2, 0, 1].into_iter().find(|&i| self.faces[i].is_some()),
            Some(false) => None,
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
