use std::collections::BTreeMap;
use std::sync::Arc;

use super::modifier::Modifier;
use super::tween::Callback;
use super::{BattleController, BuffId, InstanceId, ObjectPtr};
use crate::entity::{Element, Flag};

/// Entity.Event (cs 490743): what the pool of one unit tells of, as far as something raises it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum UnitEvent {
    Born,
    Death,
    Finish,
    Locate,
    SkillUsed,
    SkillStart,
    SkillEnd,
    ToggleSkill,
    RebornBegin,
    RebornEnd,
    BeforeApplyingModifier,
    ApplyingModifier,
    AppliedModifier,
    OutputModifier,
    TakeDamage,
    TakeHeal,
    OutputDamage,
    EvadeDamage,
    BuffStart,
    BuffTrigger,
    BuffFinish,
    AppearOrDisappear,
    Attack,
    AttackFinished,
    AttackCheckpoint,
    AnimationStart,
    AnimationEnd,
    Levitate(bool),
    BlockeeChanged,
    /// Whether the state STUN of an operator begins.
    Stunned(bool),
    /// Whether the state FROZEN begins.
    Frozen(bool),
    BeforeAppearOrDisappear,
    AbnormalFlagDirty,
    /// Attributes.onAbnormalComboDirty, distinct from a change of an individual flag.
    AbnormalComboDirty,
    EpBreakStart,
    EpBreakFinish,
    SideSwitch,
    /// The state DOZE begins or ends.
    DozeChanged,
    /// ON_CREATE_PROJECTILE (40).
    ProjectileCreated,
    /// ON_PROJECTILE_REACHED (41).
    ProjectileReached,
    /// ON_PLAY_DIALOG_ANIM (39).
    DialogAnim,
    /// ON_ROOT_TILE_CHANGED.
    RootTileChanged,
    /// ON_MAP_LAYER_CHANGED.
    MapLayerChanged,
    /// The enemy slides beside a highland tile, or its friction has slowed it down.
    BesideHighland,
    FrictionUpdated,
}

/// BattleEvent (cs 270702): what the pool of the battle tells of, as far as something raises it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BattleEvent {
    PredefinedLocation,
    LifeZero,
    Revive,
    CoopLevel,
    Plugin(i32),
    WaveWillStart,
    WaveWillFinish,
    BeforeAction,
    EnemyInfo,
    PreviewCreated,
    GameReady,
    GameStart,
    Playing,
    GameOver,
    StateChanged,
    GiveUp,
    DeckCreated,
    UnitPostBorn,
    UnitBorn,
    UnitFinish,
    UnitSwitchSide,
    BossEnter,
    EnemyReachedExit,
    EnemyRecycled,
    CharacterLocate,
    CharacterDirectionChanged,
    BeforeApplyingModifier,
    ApplyingModifier,
    AppliedModifier,
    LifePointChanged,
    CharacterAtkOrCbt,
    AbilityCasted,
    SkillCastSucceed,
    SkillBeginVoice,
    RangeChanged,
    /// BattleAttackRangeController publishes only after comparing both ordered lists.
    AttackTilesUpdated,
    BlockAnyRoutes,
    AmmoConsume,
    RallypointDead,
    UnitReborn,
    RallypointReborn,
    RallypointlikeSwitch,
    TileListenerRemoved,
}

/// What an event brings beside its unit.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Arg {
    Location(Arc<str>),
    Side(super::PlayerSide),
    Plugin(String, i32, f32, Option<ObjectPtr>),
    Grid(crate::stage::GridPosition),
    Delay(f32),
    Action(super::scheduler::ActionRef),
    EnemyInfo(super::scheduler::Sid, usize),
    State(super::battle::finish::BattleState),
    GameResult(Option<super::GameResult>),
    Bgm(Option<Arc<str>>),
    LifeDelta(super::Fp),
    Ability(crate::entity::AbilityRef),
    Ammo(i32),
    Nothing,
    Modifier(Modifier),
    Buff(BuffId),
    Projectile(ObjectPtr),
    /// Which one has changed (27C3E00).
    Flag(Flag),
    /// The one that breaks (27C6B6C, 27C6BD0).
    Element(Element),
    /// What a dialog has a unit play.
    Bundle(Arc<AnimBundle>),
    /// What begins or ends (27C06F8, 27C0818).
    On(bool),
}

/// AnimBundle (cs 490718).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AnimBundle {
    pub key: Arc<str>,
    pub loop_idle: Arc<str>,
    pub no_idle: bool,
    pub speed: f32,
    /// SharedConsts.Direction: up, right, down or left.
    pub direction: u8,
}

/// The `object arg` of an emission: the unit of the event, unless that belongs to none, and a copy of what it
/// brings. Nothing that a listener does to it goes back (27C0F24-94).
pub(crate) type Told = (Option<InstanceId>, Arg);
/// Who hears of an event. The same [`Arc`] is the same one, as an equal delegate is.
pub(crate) type Listener = Callback<Told>;

/// EventPoolBase.AddOrRemoveSafeCallbackSet.
#[derive(Default)]
struct Listeners {
    /// A HashSet: in the order of their coming, but the next one takes the place that has been left last
    /// (6EE5338-60, 6EE2C7C-B0).
    slots: Vec<Option<Listener>>,
    free: Vec<usize>,
    /// How many emissions go over it. It stays as it is meanwhile.
    depth: usize,
    /// Who comes or goes after the outermost of them, in order (9A2D610, 9A2CC84).
    later: Vec<(Listener, bool)>,
}

impl Listeners {
    fn set(&mut self, listener: &Listener, hears: bool) {
        if self.depth > 0 {
            self.later.push((Arc::clone(listener), hears));
            return;
        }
        let same =
            |slot: &Option<Listener>| slot.as_ref().is_some_and(|l| Arc::ptr_eq(l, listener));
        match (self.slots.iter().position(same), hears) {
            (None, true) => {
                let slot = Some(Arc::clone(listener));
                match self.free.pop() {
                    Some(at) => self.slots[at] = slot,
                    None => self.slots.push(slot),
                }
            }
            (Some(at), false) => {
                self.slots[at] = None;
                self.free.push(at);
                if self.free.len() == self.slots.len() {
                    self.slots.clear();
                    self.free.clear();
                }
            }
            (Some(_), true) | (None, false) => {}
        }
    }

    /// The slot `at` for a running emission. Without a count the set has been reset, which ends every one
    /// (9A2D800).
    fn slot(&self, at: usize) -> Option<Option<Listener>> {
        self.slots.get(at).filter(|_| self.depth > 0).cloned()
    }

    /// The end of one emission (9A2D8D4-980).
    pub(crate) fn leave(&mut self) {
        self.depth -= 1;
        if self.depth == 0 {
            for (listener, hears) in std::mem::take(&mut self.later) {
                self.set(&listener, hears);
            }
        }
    }
}

/// A clone that a listener makes is in no emission, so who comes or goes later does so at once.
impl Clone for Listeners {
    fn clone(&self) -> Self {
        let mut clone = Self {
            slots: self.slots.clone(),
            free: self.free.clone(),
            ..Self::default()
        };
        for (listener, hears) in &self.later {
            clone.set(listener, *hears);
        }
        clone
    }
}

/// EventPool<TEnum> (cs 498325). No pool passes an event on to another one.
#[derive(Clone)]
pub(crate) struct EventPool<E> {
    /// Those that hear of an event each time, then those that hear of it once.
    sets: [BTreeMap<E, Listeners>; 2],
}

impl<E> Default for EventPool<E> {
    fn default() -> Self {
        Self {
            sets: [BTreeMap::new(), BTreeMap::new()],
        }
    }
}

impl<E: Ord> EventPool<E> {
    /// On 6DDCDDC, or Once 6DDCE38.
    pub fn listen(&mut self, event: E, once: bool, listener: &Listener) {
        let set = self.sets[usize::from(once)].entry(event).or_default();
        set.set(listener, true);
    }

    /// Remove 6DDCF8C, however it listens.
    pub fn forget(&mut self, event: E, listener: &Listener) {
        for set in self.sets.iter_mut().filter_map(|set| set.get_mut(&event)) {
            set.set(listener, false);
        }
    }
}

/// The events of one kind of pool.
pub(crate) trait Pooled: Copy + Ord + 'static {
    /// The pool that tells of what happens to `unit`, unless that has gone.
    fn pool(
        battle: &mut BattleController,
        unit: Option<InstanceId>,
    ) -> Option<&mut EventPool<Self>>;
}

impl Pooled for UnitEvent {
    fn pool(
        battle: &mut BattleController,
        unit: Option<InstanceId>,
    ) -> Option<&mut EventPool<Self>> {
        Some(&mut battle.any_unit_mut(unit?)?.events)
    }
}

impl Pooled for BattleEvent {
    fn pool(battle: &mut BattleController, _: Option<InstanceId>) -> Option<&mut EventPool<Self>> {
        Some(&mut battle.events)
    }
}

impl BattleController {
    /// Emit 6DDCE94: those that listen to `event` hear of it at once, one after the other, and those
    /// that do so once come last and are gone then, whoever has come meanwhile (9A2D2E8).
    pub(crate) fn emit<E: Pooled>(
        &mut self,
        event: E,
        unit: impl Into<Option<InstanceId>>,
        given: Arg,
    ) {
        let unit = unit.into();
        for once in [false, true] {
            let Some(listeners) = self.listeners(event, unit, once) else {
                continue;
            };
            listeners.depth += 1;
            let run = |battle: &mut Self| {
                let mut at = 0;
                let slot = |battle: &mut Self, at| battle.listeners(event, unit, once)?.slot(at);
                while let Some(listener) = slot(battle, at) {
                    at += 1;
                    if let Some(listener) = listener {
                        listener(battle, (unit, given.clone()));
                    }
                }
            };
            self.scoped(run, |battle| {
                let listeners = battle.listeners(event, unit, once);
                if let Some(listeners) = listeners.filter(|listeners| listeners.depth > 0) {
                    listeners.leave();
                }
                if let Some(pool) = E::pool(battle, unit).filter(|_| once) {
                    pool.sets[1].remove(&event);
                }
            });
        }
    }

    fn listeners<E: Pooled>(
        &mut self,
        event: E,
        unit: Option<InstanceId>,
        once: bool,
    ) -> Option<&mut Listeners> {
        E::pool(self, unit)?.sets[usize::from(once)].get_mut(&event)
    }
}

#[cfg(test)]
mod tests {
    use super::BattleEvent::{UnitBorn, UnitFinish};
    use super::*;
    use std::sync::Mutex;

    /// Who has heard of an event, in order.
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<&'static str>>>);

    impl Log {
        /// One that writes down its name and then does `act`.
        fn listener(
            &self,
            name: &'static str,
            act: impl Fn(&mut BattleController)
            + Send
            + Sync
            + std::panic::UnwindSafe
            + std::panic::RefUnwindSafe
            + 'static,
        ) -> Listener {
            let log = self.clone();
            Arc::new(move |battle, _| {
                log.0.lock().unwrap().push(name);
                act(battle);
            })
        }
        fn take(&self) -> Vec<&'static str> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    fn battle() -> (BattleController, InstanceId, Log) {
        let mut battle = BattleController::new(0);
        let unit = battle.allocate(crate::engine::PlayerSide::Default, None, "BObject");
        (battle, unit, Log::default())
    }

    fn born(battle: &mut BattleController, unit: InstanceId, log: &Log) -> Vec<&'static str> {
        battle.emit(UnitBorn, unit, Arg::Nothing);
        log.take()
    }

    #[test]
    fn a_listener_takes_the_place_that_was_left_last() {
        let (mut b, unit, log) = battle();
        let [first, second, third, fourth, fifth] =
            ["1", "2", "3", "4", "5"].map(|name| log.listener(name, |_| {}));
        for listener in [&first, &second, &third, &first] {
            b.events.listen(UnitBorn, false, listener);
        }
        assert_eq!(born(&mut b, unit, &log), ["1", "2", "3"]);
        b.events.forget(UnitBorn, &first);
        b.events.forget(UnitBorn, &second);
        b.events.forget(UnitFinish, &third);
        b.events.listen(UnitBorn, false, &fourth);
        assert_eq!(born(&mut b, unit, &log), ["4", "3"]);
        b.events.listen(UnitBorn, false, &fifth);
        b.events.listen(UnitBorn, false, &first);
        assert_eq!(born(&mut b, unit, &log), ["5", "4", "3", "1"]);
        // An empty set has no places.
        for listener in [&first, &third, &fourth, &fifth] {
            b.events.forget(UnitBorn, listener);
        }
        b.events.listen(UnitBorn, false, &first);
        b.events.listen(UnitBorn, false, &second);
        assert_eq!(born(&mut b, unit, &log), ["1", "2"]);
    }

    #[test]
    fn who_comes_or_goes_in_an_emission_does_so_after_the_outermost() {
        let (mut b, unit, log) = battle();
        let leaves = log.listener("leaves", |_| {});
        let comes = log.listener("comes", |_| {});
        let depth = Arc::new(Mutex::new(0));
        let changes = {
            let (leaves, comes) = (Arc::clone(&leaves), Arc::clone(&comes));
            log.listener("changes", move |b| {
                *depth.lock().unwrap() += 1;
                if *depth.lock().unwrap() < 3 {
                    b.events.forget(UnitBorn, &leaves);
                    b.events.listen(UnitBorn, false, &comes);
                    // The emission within finds and leaves the same listeners.
                    b.emit(UnitBorn, unit, Arg::Nothing);
                }
            })
        };
        b.events.listen(UnitBorn, false, &changes);
        b.events.listen(UnitBorn, false, &leaves);
        let nested = [
            "changes", "changes", "changes", "leaves", "leaves", "leaves",
        ];
        assert_eq!(born(&mut b, unit, &log), nested);
        assert_eq!(born(&mut b, unit, &log), ["changes", "comes"]);
    }

    #[test]
    fn one_that_listens_once_hears_after_the_others_and_is_gone() {
        let (mut b, unit, log) = battle();
        let always = log.listener("always", |_| {});
        let late = log.listener("late", |_| {});
        let once = {
            let late = Arc::clone(&late);
            // The set is gone after the emission, with who has come to it meanwhile (9A2D3AC).
            log.listener("once", move |b| b.events.listen(UnitBorn, true, &late))
        };
        b.events.listen(UnitBorn, true, &once);
        b.events.listen(UnitBorn, false, &always);
        assert_eq!(born(&mut b, unit, &log), ["always", "once"]);
        assert_eq!(born(&mut b, unit, &log), ["always"]);
        b.events.listen(UnitBorn, true, &late);
        b.events.forget(UnitBorn, &late);
        assert_eq!(born(&mut b, unit, &log), ["always"]);
    }

    /// The emission within takes the set away, which ends the one around it.
    #[test]
    fn an_emission_within_leaves_none_that_listens_once() {
        let (mut b, unit, log) = battle();
        let again = Arc::new(Mutex::new(true));
        let first = log.listener("first", move |b| {
            if std::mem::take(&mut *again.lock().unwrap()) {
                b.emit(UnitBorn, unit, Arg::Nothing);
            }
        });
        let second = log.listener("second", |_| {});
        b.events.listen(UnitBorn, true, &first);
        b.events.listen(UnitBorn, true, &second);
        assert_eq!(born(&mut b, unit, &log), ["first", "first", "second"]);
        assert!(born(&mut b, unit, &log).is_empty());
    }

    /// A clone that a listener makes is in no emission: who has come or gone has done so there.
    #[test]
    fn a_clone_and_a_panic_leave_no_emission() {
        let (mut b, unit, log) = battle();
        let next = log.listener("next", |_| {});
        let copy = Arc::new(Mutex::new(None));
        let clones = {
            let (next, copy) = (Arc::clone(&next), Arc::clone(&copy));
            log.listener("clones", move |b| {
                b.events.listen(UnitBorn, false, &next);
                if copy.lock().unwrap().is_none() {
                    *copy.lock().unwrap() = Some(b.clone());
                    panic!("a listener");
                }
            })
        };
        b.events.listen(UnitBorn, false, &clones);
        let run = std::panic::AssertUnwindSafe(|| b.emit(UnitBorn, unit, Arg::Nothing));
        assert!(std::panic::catch_unwind(run).is_err());
        assert_eq!(log.take(), ["clones"]);
        let mut clone = copy.lock().unwrap().take().unwrap();
        *copy.lock().unwrap() = Some(clone.clone());
        for b in [&mut b, &mut clone] {
            assert_eq!(born(b, unit, &log), ["clones", "next"]);
        }
    }
}
