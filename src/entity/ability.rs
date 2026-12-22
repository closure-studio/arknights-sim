use super::Panel;
use crate::engine::{CoroutineId, Fp};

#[derive(Clone, Copy)]
pub(crate) struct Shot {
    pub key: &'static str,
    pub speed: f32,
    pub arts: bool,
    pub arc: Option<Parabola>,
    /// [front/back][right/left] in graphic-holder space.
    pub muzzle: [[[f32; 3]; 2]; 2],
}
#[derive(Clone, Copy)]
pub(crate) struct Parabola {
    pub raise: f32,
    pub threshold: f32,
}
/// One animation and what its OnAttack event starts.
#[derive(Clone, Copy)]
pub(crate) struct Clip {
    pub duration: f32,
    pub event: f32,
    pub shot: Option<Shot>,
}
/// One ability as the prefab configures it.
#[derive(Clone, Copy)]
pub(crate) enum Attack {
    /// The ability plays its `_animKey`, and a cast lasts as long as the scaled clip.
    Own { clip: Clip, cap: f32 },
    /// NoPreOneshotAnimation plays `first` or `next` for an ability without `_animKey`, whose
    /// cast then lasts the whole period.
    NoPre { first: Clip, next: Clip, cap: f32 },
}
/// A clip at the speed the ability plays it.
#[derive(Clone, Copy)]
pub(crate) struct Motion {
    pub speed: f32,
    pub event: f32,
    pub shot: Option<Shot>,
}
#[derive(Clone, Copy)]
pub(crate) struct Playback {
    pub period: Fp,
    pub duration: Fp,
    /// Played by a cast made on entering ATTACK or COMBAT (`firstAttack`), and by any other.
    pub first: Motion,
    pub next: Motion,
}
impl Clip {
    fn at(self, scale: f32) -> Motion {
        Motion {
            speed: 1. / scale,
            event: self.event,
            shot: self.shot,
        }
    }
}
/// A negative cap is no cap.
fn capped(scale: f32, cap: f32) -> f32 {
    if cap >= 0. { scale.min(cap) } else { scale }
}
impl Attack {
    // Unit attackTime 2735DA4–5E1C.
    fn playback(self, panel: Panel) -> Playback {
        let rate = Fp::from_raw(panel.0[Panel::ATTACK_SPEED]).clamp(Fp::from(10), Fp::from(600))
            / Fp::from(100);
        let period = Fp::from_raw(panel.0[Panel::BASE_ATTACK_TIME]) / rate;
        match self {
            // AbstractAnimatedAbility 306C30C–5D8.
            Self::Own { clip, cap } => {
                let scale = capped((period.as_float() / clip.duration).max(0.1), cap);
                let motion = clip.at(scale);
                Playback {
                    period,
                    duration: Fp::from_float(clip.duration * scale),
                    first: motion,
                    next: motion,
                }
            }
            // No clip answers to the empty key, so 306C37C leaves m_attackTime at the period; the
            // behaviour scales its own clip without the 0.1 floor (31126A8–3112738).
            Self::NoPre { first, next, cap } => {
                let play = |clip: Clip| clip.at(capped(period.as_float() / clip.duration, cap));
                Playback {
                    period,
                    duration: period,
                    first: play(first),
                    next: play(next),
                }
            }
        }
    }
}

/// Index into [`super::Unit::abilities`], fixed for the unit's life. Slots of one path ID hold
/// the same index, so they share one timer and one cast.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct AbilityId(pub usize);

/// What a native ability object owns: PeriodicTimer +70 and its running cast.
#[derive(Clone)]
pub(crate) struct Ability {
    pub playback: Playback,
    pub cooldown: Fp,
    pub cast: Option<Cast>,
}
/// Exists from DoCast to CleanupForNextCast (268AEE8), like native m_isCasting +60.
#[derive(Clone, Copy)]
pub(crate) struct Cast {
    pub routine: CoroutineId,
    pub motion: Motion,
    /// Native m_castStartFrameCnt +64.
    pub frame: u32,
    pub elapsed: f32,
    pub fired: bool,
}
impl Ability {
    pub fn new(attack: Attack, panel: Panel) -> Self {
        Self {
            playback: attack.playback(panel),
            cooldown: Fp::from(0),
            cast: None,
        }
    }
    pub fn ready(&self) -> bool {
        self.cast.is_none() && self.cooldown < Fp::EN5
    }
    /// Entity 27C36B0–3738 skips only the ability whose cast frame is the current one (268AD10).
    pub fn tick(&mut self, frame: u32, dt: Fp) {
        if self.cast.is_none_or(|cast| cast.frame != frame) {
            self.cooldown = (self.cooldown - dt).max(Fp::from(0));
        }
    }
}

/// The rules of the exported selector that differ between admitted units.
#[derive(Clone, Copy)]
pub(crate) struct Search {
    /// BlockedOrAdvancedSelector takes the blocked list before it searches (2AC5EC0).
    pub blocked_first: bool,
    /// `_targetMotion` 1.
    pub ground_only: bool,
    /// SecondaryFilterAdvancedSelector prefers aerial targets.
    pub air_first: bool,
}
/// The Attack slot's SelectorTrigger, which owns its search ticker (+48).
#[derive(Clone)]
pub(crate) struct Trigger {
    pub search: Search,
    pub next_search: u32,
}
impl Trigger {
    // SelectorTrigger uses an absolute deadline (29CD504, 29CD690), unlike block polls.
    pub fn due(&mut self, frame: u32) -> bool {
        if frame < self.next_search {
            return false;
        }
        self.next_search = frame.wrapping_add(3);
        true
    }
}

/// The slots of a unit mode. `None` is an empty slot or an ability that does nothing.
#[derive(Clone, Default)]
pub(crate) struct Mode {
    pub combat: Option<AbilityId>,
    pub attack: Option<(AbilityId, Trigger)>,
}
