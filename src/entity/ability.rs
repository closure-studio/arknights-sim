use super::Muzzle;
use super::{BattleSide, Panel};
use crate::engine::{CoroutineId, FIXED_DELTA_TIME_FP, Fp};
use crate::math::round_int;
use crate::stage::Passive;
use std::sync::Arc;

/// What a hit does to the HP of its target, as BattleFormula tells them apart (27350F4-2C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DamageType {
    Physical,
    Arts,
    Heal,
}
#[derive(Clone)]
pub(crate) struct Shot {
    pub key: &'static str,
    pub speed: f32,
    /// `_lifeTime` (m_lifeTime +A0): the flight ends in the step in which this time has passed.
    pub lifetime: Fp,
    pub content: Content,
    pub arc: Option<Parabola>,
    /// [front/back][right/left] in graphic-holder space.
    pub muzzle: Arc<Muzzle>,
}
/// What a strike, or a shot at its impact, does to its target.
#[derive(Clone, Debug)]
pub(crate) struct Content {
    pub damage: DamageType,
    pub base: Base,
    /// What it multiplies `base` with (m_atkScale +230, m_healScale +218).
    pub scale: Fp,
    /// What it puts on the target before it changes the HP (29EC388, 29EC2C8).
    pub buffs: Arc<[HitBuff]>,
}
/// What a hit multiplies.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Base {
    /// The attack that its source has at the hit, dead or not, or, once that is no object any more,
    /// the one it had at the launch (3222780-322284C, 325DB44-DC2C).
    Current,
    /// `_useCachedAtkOnly`: the attack that its source had at the launch, whatever has become of it
    /// (3222CF0, 325DB48). `sourced` is whether the change of the HP has a source at all: that of a heal
    /// has, that of damage only with `_transferSource` (2BF8B78).
    Launch { sourced: bool },
    /// `_isHpRatio`: the maximum HP of the target (325DAE8-325DB10).
    TargetMaxHp,
}
/// A buff on whom a hit reaches.
#[derive(Clone, Debug)]
pub(crate) struct HitBuff {
    pub passive: Passive,
    /// Whether a talent has attached it to the abilities of its operator, which takes it back when it
    /// leaves (3094C64): a hit after that comes without it. One of the ability itself needs no source
    /// (29EEDE8).
    pub attached: bool,
}
#[derive(Clone, Copy)]
pub(crate) struct Parabola {
    pub raise: f32,
    pub threshold: f32,
}
/// What a cast does to its target.
#[derive(Clone)]
pub(crate) enum Hit {
    Strike(Content),
    Shot(Shot),
    /// `_activeBuffs` of an AnimatedActionToOwnerAbility, whose target is its owner.
    Buffs(Arc<[Passive]>),
}
/// One animation and what its OnAttack event starts, if anything.
#[derive(Clone)]
pub(crate) struct Clip {
    pub duration: f32,
    pub event: f32,
    pub hit: Option<Hit>,
    /// Whether the back of an operator does not have it.
    pub front: bool,
}
/// One ability as the prefab configures it.
#[derive(Clone)]
pub(crate) struct AbilityData {
    pub attack: Attack,
    /// `_interruptAbilityOnDetach`: a mode switch ends its cast instead of dropping it.
    pub interrupt_on_detach: bool,
    /// Whether it has an `_endAnimKey`, whose clip has no events.
    pub end_anim: bool,
    /// `_escapeTime`: how long after its cast an operator without a target stays in ATTACK.
    pub escape: Fp,
    /// `_selectTargetTiming` BEFORE_SPELL_START of a basic attack: it searches again as its event
    /// comes.
    pub at_event: bool,
    /// What BuffAfterAffecting puts on the owner once each cast has no effect any more.
    pub after: Arc<[Passive]>,
}
/// Abilities of the same unit that are cast as one.
#[derive(Clone)]
pub(crate) struct AbilityGroup {
    pub children: Arc<[AbilityId]>,
    pub kind: Grouping,
    /// Of the cooldowns that its children have before they are attached, the sum in a sequence (3068804)
    /// and the longest in parallel (30639AC).
    pub period: Fp,
}
/// How a group casts its children.
#[derive(Clone, Copy)]
pub(crate) enum Grouping {
    /// AbilitySequenceGroup: one after another. With `always_next` (`_alwaysNext`) the next one follows
    /// also one that has been interrupted.
    Sequence { always_next: bool },
    /// AbilityParallelGroup: all at once, and it ends with the last one.
    Parallel,
}
/// What a cast plays and starts.
#[derive(Clone)]
pub(crate) enum Attack {
    /// Without a clip a cast lasts the whole period and does nothing to its target.
    NoClip,
    /// Without a clip or `_waitForAttackEvent`: the spell comes after a wait of zero, and the cast
    /// lasts the whole period.
    Instant(Content),
    /// The ability plays its `_animKey`, and a cast lasts as long as the scaled clip. `timed` is
    /// `_timeMode` FROM_ANIMATION: the period is the length of the clip, whatever the attack time
    /// (306B210-58). Without `_waitForAttackEvent` it is `instant`: the spell comes after a wait of
    /// zero, whatever the clip.
    Own {
        clip: Clip,
        cap: f32,
        timed: bool,
        instant: bool,
    },
    /// NoPreOneshotAnimation plays `first` or `next` for an ability without `_animKey`, whose
    /// cast then lasts the whole period.
    /// `ends` if an end animation follows the clip.
    NoPre {
        first: Clip,
        next: Clip,
        cap: f32,
        ends: bool,
    },
    /// An ActiveBuffAbility puts these on its owner, one update after the cast and one before its end.
    /// With `_waitForCasting` the cast `lasts` as long as the longest of them (303C8C8, 303CB90).
    Buffs {
        buffs: Arc<[Passive]>,
        lasts: bool,
    },
    /// An AnimatedActionToTargetAbility without an animation that puts these on whom it finds as it is
    /// cast. It lasts one update after its spell, also without a target (`_allowNoTarget`).
    Mark {
        selector: Selector,
        buffs: Arc<[Passive]>,
    },
    Group(AbilityGroup),
}
/// A clip at the speed the ability plays it.
#[derive(Clone)]
pub(crate) struct Motion {
    pub speed: f32,
    pub event: f32,
    pub hit: Option<Hit>,
    pub front: bool,
}
#[derive(Clone)]
pub(crate) struct Playback {
    pub period: Fp,
    pub duration: Fp,
    /// Played by a cast made on entering ATTACK or COMBAT (`firstAttack`), and by any other.
    /// `None` leaves the running clip alone.
    pub motions: Option<[Motion; 2]>,
}
impl Clip {
    fn at(&self, speed: f32) -> Motion {
        Motion {
            speed,
            event: self.event,
            hit: self.hit.clone(),
            front: self.front,
        }
    }
}
impl Playback {
    pub fn motion(&self, first: bool) -> Option<&Motion> {
        let [entering, other] = self.motions.as_ref()?;
        Some(if first { entering } else { other })
    }
}
/// ActiveBuffAbility.SetLifeTime 303BCF4: the longest lifetime of its `buffs`, that of one which lasts
/// until it is removed being so many seconds.
pub(crate) fn lasting(buffs: &[Passive]) -> Fp {
    const ENDLESS: Fp = Fp::from_float(180_000.);
    let lifetimes = buffs.iter().map(|p| p.buff.lifetime.unwrap_or(ENDLESS));
    lifetimes.fold(Fp::from(0), Fp::max)
}
/// A negative cap is no cap.
fn capped(scale: f32, cap: f32) -> f32 {
    if cap >= 0. { scale.min(cap) } else { scale }
}
impl Attack {
    /// PassiveAttachmentAbility.DoAttach 3094A78, for buffs whose validator takes only allies: they
    /// come with every heal.
    pub fn attach(&mut self, buffs: &Arc<[HitBuff]>) {
        for content in self.contents() {
            if content.damage == DamageType::Heal {
                content.buffs = buffs.clone();
            }
        }
    }
    /// Its hits multiply the attack with `scale`.
    pub fn scale(&mut self, scale: Fp) {
        self.contents().for_each(|content| content.scale = scale);
    }
    fn contents<'a>(&'a mut self) -> impl Iterator<Item = &'a mut Content> {
        let hit = |clip: &'a mut Clip| match &mut clip.hit {
            Some(Hit::Shot(shot)) => Some(&mut shot.content),
            Some(Hit::Strike(content)) => Some(content),
            Some(Hit::Buffs(_)) | None => None,
        };
        let contents = match self {
            Self::NoClip | Self::Buffs { .. } | Self::Mark { .. } | Self::Group(_) => [None, None],
            Self::Instant(content) => [Some(content), None],
            Self::Own { clip, .. } => [hit(clip), None],
            Self::NoPre { first, next, .. } => [hit(first), hit(next)],
        };
        contents.into_iter().flatten()
    }
    /// Whether the spell waits for no event.
    pub fn instant(&self) -> bool {
        match self {
            Self::Instant(_) | Self::Buffs { .. } | Self::Mark { .. } => true,
            Self::Own { instant, .. } => *instant,
            Self::NoClip | Self::NoPre { .. } | Self::Group(_) => false,
        }
    }
    /// Whether an end animation follows its clips.
    pub fn ends(&self) -> bool {
        matches!(self, Self::NoPre { ends: true, .. })
    }
    /// Whether the end animation would replace a clip whose event has not fired. It starts in the
    /// P7 where a float wait of the scaled clip runs out (31128CC–D4, 26F9884); that wait counts
    /// the P7 of the cast frame, so the animation has made one step less.
    pub fn ends_before_event(&self, panel: Panel) -> bool {
        let Self::NoPre {
            first,
            next,
            ends: true,
            ..
        } = self
        else {
            return false;
        };
        let playback = self.playback(panel);
        let dt = FIXED_DELTA_TIME_FP.as_float();
        [first, next]
            .into_iter()
            .zip(playback.motions.iter().flatten())
            .any(|(clip, motion)| {
                let ticks = round_int(clip.duration / motion.speed / dt).max(1);
                let elapsed = (1..ticks).fold(0., |t, _| t + dt * motion.speed);
                elapsed <= motion.event
            })
    }
    // Unit attackTime 2735DA4–5E1C.
    fn playback(&self, panel: Panel) -> Playback {
        let rate = Fp::from_raw(panel.0[Panel::ATTACK_SPEED]).clamp(Fp::from(10), Fp::from(600))
            / Fp::from(100);
        let period = Fp::from_raw(panel.0[Panel::BASE_ATTACK_TIME]) / rate;
        match self {
            // The empty key plays nothing (306B2E4, 306B3C0) and leaves the period (306C37C).
            Self::NoClip | Self::Instant(_) => Playback {
                period,
                duration: period,
                motions: None,
            },
            // AbstractAnimatedAbility 306C30C–5D8. OnCastStart plays 1/scale (306B3D8–3F0), not
            // the clamped speed that behaviours read.
            &Self::Own {
                ref clip,
                cap,
                timed,
                ..
            } => {
                let period = if timed {
                    Fp::from_float(clip.duration)
                } else {
                    period
                };
                let scale = capped((period.as_float() / clip.duration).max(0.1), cap);
                let motion = clip.at(1. / scale);
                Playback {
                    period,
                    duration: Fp::from_float(clip.duration * scale),
                    motions: Some([motion.clone(), motion]),
                }
            }
            // No clip answers to the empty key, so 306C37C leaves m_attackTime at the period; the
            // behaviour scales its own clip without the 0.1 floor (31126A8–3112738). It plays the
            // speed that DoUpdatePlaybackSpeed clamps (2692C24–44).
            Self::NoPre {
                first, next, cap, ..
            } => {
                let play = |clip: &Clip| {
                    let scale = capped(period.as_float() / clip.duration, *cap);
                    clip.at((1. / scale).clamp(0.01, 100.))
                };
                Playback {
                    period,
                    duration: period,
                    motions: Some([play(first), play(next)]),
                }
            }
            Self::Buffs { buffs, lasts } => {
                let period = lasting(buffs);
                Playback {
                    period,
                    duration: if *lasts { period } else { Fp::from(0) },
                    motions: None,
                }
            }
            // LOAD_FROM_DATA with a `_cooldown` of 0 (100-p57-t #87726).
            Self::Mark { .. } => Playback {
                period: Fp::from(0),
                duration: Fp::from(0),
                motions: None,
            },
            Self::Group(group) => Playback {
                period: group.period,
                duration: Fp::from(0),
                motions: None,
            },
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
    pub attack: Attack,
    /// What `attack` gives at the attack time of the unit, while the ability is attached.
    pub playback: Playback,
    pub interrupt_on_detach: bool,
    pub end_anim: bool,
    pub escape: Fp,
    pub at_event: bool,
    pub cooldown: Fp,
    pub cast: Option<Cast>,
    /// Whether its `_OnReceiveEvent` waits in the unit's `onceEventsMap`. A cast registers it
    /// (306ED34) and the event or the end of the wait removes it (306ECD8), but nothing that stops
    /// the routine does (306EB94). The map is a set (9A2D5BC), so it waits once at most.
    pub listening: bool,
    pub after: Arc<[Passive]>,
    /// Whether [`Self::after`] is still to come for the last cast (+29).
    pub pending: bool,
    /// The buffs that the last spell of an ActiveBuffAbility has put on, by their UIDs (+1A8).
    pub given: Vec<u32>,
}
/// Exists from DoCast to CleanupForNextCast (268AEE8), like native m_isCasting +60.
#[derive(Clone, Copy)]
pub(crate) struct Cast {
    /// `None` for an [`AbilityGroup`], which its last child ends: its own wait, of 3600 s in a sequence
    /// (306A258), is longer than any of them.
    pub routine: Option<CoroutineId>,
    /// Native firstAttack, which picks the [`Motion`].
    pub first: bool,
    /// Native m_castStartFrameCnt +64.
    pub frame: u32,
    /// m_cachedDuration +140: a change of the attack time leaves the cast as it is (306B4C8).
    pub duration: Fp,
    /// The [`AbilityGroup`] that hears of its end.
    pub by: Option<AbilityId>,
    /// How many children of an [`AbilityGroup`] are still to end (m_remainingJobCnt +150).
    pub left: usize,
}
/// The attack clip on a unit's animator. It runs until another animation starts, which the end of
/// its cast need not do ([`Ability::plays_end`]).
#[derive(Clone, Copy)]
pub(crate) struct Playing {
    pub speed: f32,
    pub event: f32,
    pub elapsed: f32,
}
impl Playing {
    pub fn start(motion: &Motion) -> Self {
        Self {
            speed: motion.speed,
            event: motion.event,
            elapsed: 0.,
        }
    }
    /// Whether the event comes with this step (27044B8). It comes once: a cast without a clip may
    /// start to listen after it.
    pub fn step(&mut self, dt: f32) -> bool {
        let passed = self.elapsed > self.event;
        self.elapsed += dt * self.speed;
        !passed && self.elapsed > self.event
    }
}
impl Ability {
    pub fn new(data: AbilityData, panel: Panel) -> Self {
        Self {
            playback: data.attack.playback(panel),
            attack: data.attack,
            interrupt_on_detach: data.interrupt_on_detach,
            end_anim: data.end_anim,
            escape: data.escape,
            at_event: data.at_event,
            cooldown: Fp::from(0),
            cast: None,
            listening: false,
            after: data.after,
            pending: false,
            given: Vec::new(),
        }
    }
    /// Ability.get_isAffecting, but for a parallel group ([`super::Unit::affects`]). The timer of an
    /// ActiveBuffAbility is what is left of its effect (303B484).
    pub fn affects(&self) -> bool {
        let buffs = matches!(self.attack, Attack::Buffs { .. });
        self.cast.is_some() || buffs && !self.cooldown.near(Fp::from(0))
    }
    /// DoAttach 306B1A8 resets the timer to zero with the current period (268AEE0), which
    /// ResetButKeepPastTime then keeps, and OnAttached 2687904 updates the playback.
    pub fn attach(&mut self, panel: Panel) {
        self.playback = self.attack.playback(panel);
        self.cooldown = Fp::from(0);
    }
    /// AbstractAnimatedAbility.OnAttackTimeChanged 306ADD0, casting or not, with
    /// PeriodicTimer.ResetButKeepProgress 3E6EDCC. Only `_timeMode` FROM_ATTACK_SPEED hears of it.
    pub fn retime(&mut self, panel: Panel) {
        if let Attack::Buffs { .. }
        | Attack::Mark { .. }
        | Attack::Group(_)
        | Attack::Own { timed: true, .. } = self.attack
        {
            return;
        }
        let progress = self.progress();
        self.playback = self.attack.playback(panel);
        let period = self.playback.period;
        self.cooldown = period - progress * period;
    }
    /// PeriodicTimer.get_progress 3E6E9F0.
    fn progress(&self) -> Fp {
        let (period, one) = (self.playback.period, Fp::from(1));
        if period == Fp::from(0) {
            return one;
        }
        (one - self.cooldown / period).clamp(Fp::from(0), one)
    }
    pub fn ready(&self) -> bool {
        self.cast.is_none() && self.cooldown.near(Fp::from(0))
    }
    /// Whether a cast that ends now plays `_endAnimKey` (OnCastEnd 306B900-BA1C): not if the
    /// cooldown has run out and the cast lasts a period or more, so that the next one can follow.
    pub fn plays_end(&self) -> bool {
        let p = &self.playback;
        self.end_anim && (self.progress().below(Fp::from(1)) || p.duration.below(p.period))
    }
    /// Entity 27C36B0–3738 skips only the ability whose cast frame is the current one (268AD10).
    pub fn tick(&mut self, frame: u32, dt: Fp) {
        if self.cast.is_none_or(|cast| cast.frame != frame) {
            self.cooldown = (self.cooldown - dt).max(Fp::from(0));
        }
    }
}

/// `_targetSide`, relative to the side of the unit that searches.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TargetSide {
    Same,
    Opposite,
}
impl TargetSide {
    /// ConvertSideType 2BF7634, table 9ED6DB0.
    pub fn admits(self, source: BattleSide, target: BattleSide) -> bool {
        match (self, source) {
            (Self::Same, _) => target == source,
            (Self::Opposite, BattleSide::Enemy) => target != BattleSide::Enemy,
            (Self::Opposite, BattleSide::Ally | BattleSide::Neutral) => target == BattleSide::Enemy,
        }
    }
}
/// `_postFilter`: which target comes first.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Order {
    /// The highest hatred.
    Hatred,
    /// The highest hatred of the flyers, or without one that of the others (2B05058).
    FlyerThenHatred,
    /// The highest defence, then the highest hatred (2B04DF8).
    DefenceThenHatred,
    /// The highest mass level, then the highest hatred (2B08048).
    MassThenHatred,
    /// The lowest share of its HP, and no one at full HP.
    LowestHpRatio,
    /// DEFAULT: the one that was made first (2B03E4C), which is the order of the UIDs.
    Oldest,
}
impl Order {
    /// Weights in one step of this count as equal (FilterUtil 2B020F0-219C).
    pub fn gap(self) -> Fp {
        match self {
            Self::Hatred | Self::FlyerThenHatred => Fp::from_float(0.1),
            Self::DefenceThenHatred | Self::MassThenHatred | Self::LowestHpRatio | Self::Oldest => {
                Fp::EN3
            }
        }
    }
}
/// `_secondaryFilter` of SecondaryFilterAdvancedSelector: whoever passes it comes before the others,
/// whatever the order (2B19B58).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Preference {
    /// FLY_FIRST.
    Flyer,
    /// RANGED_APPLYWAY_FIRST.
    Ranged,
    /// SPECIFIED_FILTER_TAG: `_filterTag` is one of the tags of the enemy.
    Tagged(Arc<str>),
}
/// How many targets a search takes at most (AdvancedSelector.get_maxTargetNum 2AB6D28).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Limit {
    /// `_maxNum`, or 128 without `_limitTargetNum`.
    Most(usize),
    /// `_limitedMaxTargetNumToBlockedCnt`: as many as the unit can block now, held or not, and at
    /// least one (2AC6010, 2BF911C).
    Blocks,
}
/// What the exported selector itself says about its targets.
#[derive(Clone, Debug)]
pub(crate) struct Rules {
    /// BlockedOrAdvancedSelector takes the blocked list before it searches (2AC5EC0).
    pub blocked_first: bool,
    pub side: TargetSide,
    /// `_targetMotion` 1.
    pub ground_only: bool,
    pub first: Option<Preference>,
    pub order: Order,
    pub limit: Limit,
}
/// Where a target may stand; its body must overlap this.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Reach {
    /// AutoLoadBoxRange: the `(col, row)` offsets of the operator's range, facing right.
    Tiles(Arc<[(f32, f32)]>),
    /// CircleRange: the radius around the enemy.
    Circle(f32),
}
/// How a trigger finds its target. Loading builds it and nothing changes it.
#[derive(Clone, Debug)]
pub(crate) struct Selector {
    pub rules: Rules,
    pub reach: Reach,
}
/// Index into [`super::Unit::triggers`], as [`AbilityId`] is into the abilities.
#[derive(Clone, Copy)]
pub(crate) struct TriggerId(pub usize);

/// An Attack slot's SelectorTrigger, which owns its search ticker (+48).
#[derive(Clone)]
pub(crate) struct Trigger {
    pub selector: Selector,
    pub next_search: u32,
}
impl Trigger {
    // SelectorTrigger uses an absolute deadline (29CD504, 29CD690), unlike block polls.
    pub fn due(&mut self, frame: u32) -> bool {
        let due = frame >= self.next_search;
        if due {
            self.search(frame);
        }
        due
    }
    /// A search, due or forced, starts the wait for the next (2B47134).
    pub fn search(&mut self, frame: u32) {
        self.next_search = frame.wrapping_add(3);
    }
}

/// The ability that a skill casts in place of an attack, with its own trigger, if it has one.
#[derive(Clone, Copy)]
pub(crate) struct Replacement {
    pub ability: AbilityId,
    pub trigger: Option<TriggerId>,
}

/// The slots of a unit mode. `None` is an empty slot.
#[derive(Clone, Copy, Default)]
pub(crate) struct Mode {
    pub combat: Option<AbilityId>,
    pub attack: Option<(AbilityId, TriggerId)>,
}
impl Mode {
    /// Each ability once: Attach and Detach skip the second of two equal slots (2689EA4, 2689F54).
    pub fn abilities(self) -> impl Iterator<Item = AbilityId> {
        let attack = self.attack.map(|(ability, _)| ability);
        let combat = self.combat.filter(|_| self.combat != attack);
        combat.into_iter().chain(attack)
    }
}
