//! The checker owns its subscriptions. Neither a cast nor a change of the toggle owns them.
use crate::engine::ability::{BuffList, Channel};
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffId, By, Flag, Fp, InstanceId, Listener, Modifier,
    ObjectPtr, PeriodicTicker, RangeOptions, UnitEvent, turned_up,
};
use crate::entity::{AbilityRef, BattleSide, Character, RangeId, SelectorId, States};
use crate::parts::ability::toggle;
use crate::parts::target::sort::hp_ratio;
use crate::stage::GridPosition;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) trait Checker: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn init(&self, state: &mut States);
    fn load(&self, b: &mut BattleController, a: &AbilityRef);
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool;
    fn attached(&self, b: &mut BattleController, a: &AbilityRef);
    fn detached(&self, b: &mut BattleController, a: &AbilityRef);
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) -> Option<bool>;
    fn restore_delay(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        Fp::from(0)
    }
    /// Whether the selector that it shares with its toggle is one of tiles.
    fn finds_tiles(&self) -> bool {
        false
    }
}
#[derive(Debug)]
pub(crate) enum Tags {
    Map(Vec<String>),
    Game(bool),
}
impl Checker for Tags {
    fn init(&self, _: &mut States) {}
    fn load(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn initial(&self, b: &BattleController, _: &AbilityRef) -> bool {
        match self {
            Self::Map(keys) => b.contains_map_tag(keys),
            Self::Game(check) => *check && b.stage().rules.game_tag.as_deref() == Some("roguelike"),
        }
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        matches!(self, Self::Map(_)).then(|| self.initial(b, a))
    }
}
#[derive(Debug)]
struct RogueLife {
    min: i32,
    max: i32,
    equal: bool,
}
pub(crate) fn rogue(
    r: &mut (impl crate::read::Fields + ?Sized),
) -> crate::read::Result<Arc<dyn Checker>> {
    Ok(Arc::new(RogueLife {
        min: r.whole("_minLifePoint")?,
        max: r.whole("_maxLifePoint")?,
        equal: r.truth("_checkLifePointEqualMax")?,
    }))
}
#[derive(Clone, Copy)]
struct Bounds(i32, i32);
impl Checker for RogueLife {
    fn init(&self, own: &mut States) {
        own.add(Bounds(self.min, self.max));
    }
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        if !matches!(b.mode.kind(), 1 | 14) {
            return;
        }
        let Some(input) = b.game().unwrap().inputs.rogue else {
            return;
        };
        let bounds = if self.equal {
            Bounds(input.max_hp, input.max_hp)
        } else {
            Bounds(
                self.min,
                b.board(Some(&b.ability(a).board))
                    .int("life_point")
                    .unwrap_or(self.max),
            )
        };
        *b.ability_mut(a).own.get_mut() = bounds;
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        if !matches!(b.mode.kind(), 1 | 14) {
            return false;
        }
        let game = b.game().unwrap();
        let Some(input) = game.inputs.rogue else {
            return false;
        };
        // 30A3468 caps the live value by input.hp, not maxHp.
        let life = game.life_point().min(input.hp);
        let Bounds(min, max) = *b.ability(a).own.get::<Bounds>();
        life >= min && (max < 0 || life <= max)
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        matches!(b.mode.kind(), 1 | 14).then(|| self.initial(b, a))
    }
}
#[derive(Debug)]
pub(crate) struct Blocked {
    pub min: i32,
    pub max: i32,
    pub use_min: bool,
    pub buffs: BuffList,
}
#[derive(Clone, Default)]
struct Blocking {
    min: i32,
    max: i32,
    given: Vec<(ObjectPtr, Vec<BuffId>)>,
    listener: Option<Listener>,
}
impl Blocked {
    fn update(b: &mut BattleController, a: &AbilityRef, buffs: &BuffList) {
        if buffs.is_empty() {
            return;
        }
        let owner = b.ability_owner(a);
        let targets = b.blockees(owner);
        let mut given = std::mem::take(&mut b.ability_mut(a).own.get_mut::<Blocking>().given);
        // 309D5AC–309D96C: release backwards before adding newcomers in block order.
        for i in (0..given.len()).rev() {
            if given[i].0.lock(b).is_some_and(|id| !targets.contains(&id)) {
                for buff in given.remove(i).1 {
                    b.remove_buff(buff);
                }
            }
        }
        for id in targets {
            let ptr = ObjectPtr::new(b, id);
            if !given.iter().any(|v| v.0 == ptr) {
                given.push((
                    ptr,
                    buffs
                        .iter()
                        .filter_map(|data| b.give_ability_buff(a, id, data))
                        .collect(),
                ));
            }
        }
        b.ability_mut(a).own.get_mut::<Blocking>().given = given;
    }
}
impl Checker for Blocked {
    fn init(&self, state: &mut States) {
        state.add(Blocking::default());
    }
    /// 309C5C4: `cnt` overrides exactly one bound.
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let count = b.board(Some(&b.ability(a).board)).int("cnt");
        let state = b.ability_mut(a).own.get_mut::<Blocking>();
        (state.min, state.max) = if self.use_min {
            (count.unwrap_or(self.min), self.max)
        } else {
            (self.min, count.unwrap_or(self.max))
        };
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let state = b.ability(a).own.get::<Blocking>();
        let owner = b.ability_owner(a);
        // 309C72C: of an enemy only whether it is in combat.
        let n = match b.is_enemy(owner) {
            true => i32::from(b.in_combat(owner)),
            false => b.blockees(owner).len() as i32,
        };
        n >= state.min && (state.max < 0 || n <= state.max)
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        let me = a.clone();
        let buffs = self.buffs.clone();
        let cb: Listener = Arc::new(move |b, _| Self::update(b, &me, &buffs));
        b.unit_mut(owner)
            .events
            .listen(UnitEvent::BlockeeChanged, false, &cb);
        b.events.listen(BattleEvent::RallypointReborn, false, &cb);
        b.ability_mut(a).own.get_mut::<Blocking>().listener = Some(cb);
        Self::update(b, a, &self.buffs);
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        let state = b.ability_mut(a).own.get_mut::<Blocking>();
        let old = std::mem::take(&mut state.given);
        if let Some(cb) = state.listener.take() {
            if let Some(id) = b.ability(a).owner.lock(b) {
                b.unit_mut(id).events.forget(UnitEvent::BlockeeChanged, &cb);
            }
            b.events.forget(BattleEvent::RallypointReborn, &cb);
        }
        for (_, list) in old {
            for buff in list {
                b.remove_buff(buff);
            }
        }
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
}

/// AirSupportReachExitChecker 30A41C8 / 30A427C / 30A42E4.
#[derive(Debug)]
pub(crate) struct AirSupport {
    pub initial: bool,
    pub reached: bool,
    pub delay: Fp,
}
#[derive(Clone)]
struct ExitDelay(Fp);
impl Checker for AirSupport {
    fn init(&self, own: &mut States) {
        own.add(ExitDelay(Fp::default()));
    }
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let delay = b.board(Some(&b.ability(a).board)).number("delay");
        b.ability_mut(a).own.get_mut::<ExitDelay>().0 = delay.map_or(self.delay, Fp::from_float);
    }
    fn initial(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.initial
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        let id = b.ability(a).owner.lock(b)?;
        if b.is_enemy(id)
            && toggle::toggled(b, a) != self.reached
            && toggle::due(b, a)
            && super::cursor::route_reached(b, b.main_cursor(id))
        {
            toggle::turn(b, a, self.reached);
        }
        None
    }
    fn restore_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<ExitDelay>().0
    }
}

/// AdvancedCompoundToggleChecker (309A4D8)
#[derive(Debug)]
pub(crate) struct Compound {
    pub initial: bool,
    pub delay: Fp,
    /// What turns it off when its owner deals or takes it.
    pub attack: bool,
    pub heal: bool,
    pub damaged: bool,
    pub applied: bool,
    pub only_damage: bool,
    /// What keeps it off as long as it lasts.
    pub blocked: bool,
    pub attack_state: bool,
    pub combat_state: bool,
    pub moving: bool,
    pub reborn: bool,
}
type Counts = fn(&Modifier) -> bool;
#[derive(Clone, Default)]
struct Compounded {
    delay: Fp,
    listeners: Vec<(UnitEvent, Listener)>,
}
impl Checker for Compound {
    fn init(&self, state: &mut States) {
        state.add(Compounded::default());
    }
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let delay = b.board(Some(&b.ability(a).board)).number("delay");
        let state = b.ability_mut(a).own.get_mut::<Compounded>();
        state.delay = delay.map_or(self.delay, Fp::from_float);
    }
    fn initial(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.initial
    }
    /// 309A58C. The handlers 309B334, 309B420, 309B57C and 309B668 put off the return even when it is off.
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        let any = |_: &Modifier| true;
        let dealt = |m: &Modifier| m.is_damage() && m.real_delta != Fp::from(0);
        let applied = if self.only_damage { dealt } else { any };
        let rules: [(bool, UnitEvent, Counts); 4] = [
            (self.attack, UnitEvent::OutputDamage, any),
            (self.heal, UnitEvent::OutputModifier, Modifier::is_heal),
            (self.damaged, UnitEvent::TakeDamage, any),
            (self.applied, UnitEvent::AppliedModifier, applied),
        ];
        for (_, event, counts) in rules.into_iter().filter(|rule| rule.0) {
            let me = a.clone();
            let listener: Listener = Arc::new(move |b, (_, arg)| {
                let owner = b.ability(&me).owner.lock(b);
                let counts = matches!(&arg, Arg::Modifier(m) if counts(m));
                if counts && owner.is_some_and(|id| b.alive(id)) {
                    toggle::turn(b, &me, false);
                }
            });
            b.unit_mut(owner).events.listen(event, false, &listener);
            let state = b.ability_mut(a).own.get_mut::<Compounded>();
            state.listeners.push((event, listener));
        }
    }
    /// 309A7C4
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        let state = b.ability_mut(a).own.get_mut::<Compounded>();
        let listeners = std::mem::take(&mut state.listeners);
        if let Some(id) = b.ability(a).owner.lock(b) {
            for (event, listener) in listeners {
                b.unit_mut(id).events.forget(event, &listener);
            }
        }
    }
    /// 309AA64
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        let id = b.ability(a).owner.lock(b)?;
        if self.reborn && b.is_reborning(id) {
            if toggle::toggled(b, a) {
                toggle::turn(b, a, false);
            }
            return None;
        }
        // The states ATTACK and COMBAT of an enemy have the same numbers (2B7AE50, 2B7AEDC).
        let state = b.unit(id).machine.current();
        if self.blocked && b.in_combat(id)
            || self.attack_state && state == Character::ATTACK
            || self.combat_state && state == Character::COMBAT
            || self.moving && b.is_enemy(id) && b.moves_by_itself(id)
        {
            toggle::turn(b, a, false);
        } else if !toggle::toggled(b, a) && toggle::due(b, a) {
            toggle::turn(b, a, true);
        }
        None
    }
    fn restore_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Compounded>().delay
    }
}
/// 309B900–BC08: sample the threshold at assignment, the attribute on each check.
#[derive(Debug)]
pub(super) struct AttributeCheck {
    pub attr: crate::engine::Attribute,
    pub op: crate::parts::target::Comparison,
    pub fallback: f32,
}
#[derive(Clone, Default)]
struct Threshold(Fp);
impl Checker for AttributeCheck {
    fn init(&self, state: &mut States) {
        state.add(Threshold::default());
    }
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let value = b.fp(Some(&b.ability(a).board), "value", self.fallback);
        b.ability_mut(a).own.get_mut::<Threshold>().0 = value;
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let ability = b.ability(a);
        ability.owner.lock(b).is_some_and(|id| {
            b.alive(id)
                && self
                    .op
                    .test(b.unit(id).get(self.attr), ability.own.get::<Threshold>().0)
        })
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
}

/// HpRatioToggleChecker (30A08F4)
#[derive(Debug)]
pub(crate) struct HpRatio {
    pub min: f32,
    pub max: f32,
    /// Whether the entry `hp_ratio` of the board is the lower bound.
    pub board_min: bool,
    pub below_max: bool,
    pub delay: Fp,
    pub once: bool,
    pub initial: Option<bool>,
}
#[derive(Clone, Default)]
struct Ratio {
    bounds: [Fp; 2],
    delay: Fp,
    changed: bool,
}
impl Checker for HpRatio {
    fn init(&self, state: &mut States) {
        state.add(Ratio::default());
    }
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let mut bounds = [self.min, self.max];
        if let Some(ratio) = board.number("hp_ratio") {
            bounds[usize::from(!self.board_min)] = ratio;
        }
        let state = Ratio {
            bounds: bounds.map(Fp::from_float),
            delay: board.number("delay").map_or(self.delay, Fp::from_float),
            changed: false,
        };
        *b.ability_mut(a).own.get_mut() = state;
    }
    /// 30A0A0C, 30A0A8C
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.initial.unwrap_or_else(|| self.holds(b, a))
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// 30A0CB4
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        let holds = self.holds(b, a);
        if !self.once {
            return Some(holds);
        }
        let on = toggle::toggled(b, a);
        let state = b.ability_mut(a).own.get_mut::<Ratio>();
        if state.changed || on == holds {
            return None;
        }
        state.changed = true;
        Some(!on)
    }
    fn restore_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Ratio>().delay
    }
}
impl HpRatio {
    fn holds(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let Some(id) = b.ability(a).owner.lock(b).filter(|&id| b.alive(id)) else {
            return false;
        };
        let (ratio, [min, max]) = (hp_ratio(b, id), b.ability(a).own.get::<Ratio>().bounds);
        // MathUtil.GE 99E977C
        ratio > min - Fp::EN5
            && if self.below_max {
                ratio.below(max)
            } else {
                ratio.at_most(max)
            }
    }
}
#[derive(Debug)]
pub(super) struct AvailableCount {
    pub count: Fp,
    pub delay: Fp,
    pub waits: bool,
    pub op: crate::parts::target::Comparison,
}
#[derive(Clone, Debug, Default)]
struct ChargeThreshold {
    count: Fp,
    delay: Fp,
}
impl Checker for AvailableCount {
    fn init(&self, state: &mut States) {
        state.add(ChargeThreshold::default());
    }
    // 30A4E5C
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let state = ChargeThreshold {
            count: board.number("cnt").map_or(self.count, Fp::from_float),
            delay: board.number("delay").map_or(self.delay, Fp::from_float),
        };
        *b.ability_mut(a).own.get_mut() = state;
    }
    // 30A4F40, 30A4FA8, BasicSkill.get_availableCnt 2A555F0.
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let Some(id) = b.ability(a).owner.lock(b).filter(|&id| b.has_skill(id)) else {
            return false;
        };
        if self.waits && b.skill_affecting(id) {
            return true;
        }
        let cost = b.skill(id).config.cost;
        let count = if cost < 1 {
            0
        } else {
            (b.unit(id).sp.value() / Fp::from(cost)).as_int()
        };
        b.alive(id)
            && self.op.test(
                Fp::from(count),
                b.ability(a).own.get::<ChargeThreshold>().count,
            )
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    // 30A522C
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
    fn restore_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<ChargeThreshold>().delay
    }
}

/// SpRatioToggleChecker (30A48B8)
#[derive(Debug)]
pub(crate) struct SpRatio {
    pub min: f32,
    pub max: f32,
    pub delay: Fp,
    /// `_waitForAttackFinished`
    pub waits: bool,
}
impl Checker for SpRatio {
    fn init(&self, state: &mut States) {
        state.add(Ratio::default());
    }
    /// 30A476C
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let max = board.number("sp_ratio").unwrap_or(self.max);
        let state = Ratio {
            bounds: [self.min, max].map(Fp::from_float),
            delay: board.number("delay").map_or(self.delay, Fp::from_float),
            changed: false,
        };
        *b.ability_mut(a).own.get_mut() = state;
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let Some(id) = b.ability(a).owner.lock(b).filter(|&id| b.alive(id)) else {
            return false;
        };
        let (ratio, [min, max]) = (b.sp_ratio(id), b.ability(a).own.get::<Ratio>().bounds);
        let affects = |kind| b.channel(id, kind).is_some_and(|own| b.affecting(&own));
        // MathUtil.Between 99EA308
        ratio > min - Fp::EN5
            && ratio.at_most(max)
            && !(self.waits && (affects(Channel::Attack) || affects(Channel::Combat)))
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// 30A4CF0
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
    fn restore_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Ratio>().delay
    }
}
/// AdjacentAllyToggleChecker (309888C)
#[derive(Clone, Debug)]
pub(crate) struct Adjacent {
    pub kind: Kind,
    pub reach: Reach,
    /// Whether all of the kind must be within reach, however they are tagged, and not only one.
    pub all: bool,
    pub tags: Vec<String>,
    /// Whose units it looks at, if not those of its owner's side.
    pub side: Option<BattleSide>,
    pub reverse: bool,
}
#[derive(Clone, Debug)]
pub(crate) enum Kind {
    Any,
    Professions(i32),
    Buildable(i32),
}
#[derive(Clone, Debug)]
pub(crate) enum Reach {
    /// Between two distances, of which a negative one does not count; `square` takes the longer axis.
    Steps { square: bool, min: i32, max: i32 },
    /// The tiles of a row of range_table.json.
    Range(Arc<str>),
}
#[derive(Clone, Default)]
struct Heard(Option<Listener>);
impl Checker for Adjacent {
    fn init(&self, state: &mut States) {
        state.add(Heard::default());
    }
    fn load(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// 3098C2C
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.holds(b, b.ability_owner(a)) ^ self.reverse
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let (class, me) = (self.clone(), a.clone());
        // 3098FF8
        let listener: Listener = Arc::new(move |b, (unit, _)| {
            let (Some(owner), Some(unit)) = (b.ability(&me).owner.lock(b), unit) else {
                return;
            };
            let side = b.unit(unit).side;
            if side == b.unit(owner).side || class.side == Some(side) {
                let on = class.holds(b, owner) ^ class.reverse;
                toggle::set(b, &me, on, false);
            }
        });
        hear_units(b, a, listener, &UNITS);
    }
    /// 3098A5C
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        forget_units(b, a, &UNITS);
    }
    fn tick(&self, _: &mut BattleController, _: &AbilityRef, _: Fp) -> Option<bool> {
        None
    }
}
/// Who comes and who goes.
const UNITS: [BattleEvent; 3] = [
    BattleEvent::UnitBorn,
    BattleEvent::RallypointReborn,
    BattleEvent::UnitFinish,
];
fn hear_units(
    b: &mut BattleController,
    a: &AbilityRef,
    listener: Listener,
    events: &[BattleEvent],
) {
    for &event in events {
        b.events.listen(event, false, &listener);
    }
    b.ability_mut(a).own.get_mut::<Heard>().0 = Some(listener);
}
fn forget_units(b: &mut BattleController, a: &AbilityRef, events: &[BattleEvent]) {
    if let Some(listener) = b.ability_mut(a).own.get_mut::<Heard>().0.take() {
        for &event in events {
            b.events.forget(event, &listener);
        }
    }
}
/// ProfessionCntToggleChecker counts the operators, tokens and devices of the player whose toggle it is.
#[derive(Clone, Debug)]
pub(crate) struct Professions {
    /// None of them lets everyone count.
    pub mask: i32,
    pub least: i32,
    pub count: Count,
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Count {
    Units,
    /// Those of the most frequent profession.
    Same,
    /// Their professions.
    Different,
}
#[derive(Clone, Default)]
struct Least(i32);
fn load_least(b: &mut BattleController, a: &AbilityRef, fallback: i32) {
    let least = b.board(Some(&b.ability(a).board)).int("cnt");
    *b.ability_mut(a).own.get_mut() = Least(least.unwrap_or(fallback));
}

/// 309F630 / 32CAA2C: compare data.uniqueId, not the unit's own link back to its host.
pub(super) fn live_card(b: &BattleController, id: InstanceId, uid: u32) -> bool {
    b.is_character(id) && b.alive(id) && b.character_data(id).member.card == uid
}

#[derive(Clone, Debug)]
pub(crate) struct CertainCharacter {
    pub key: Option<String>,
    pub inverse: bool,
    pub least: i32,
}
const BIRTH_FINISH: [BattleEvent; 2] = [BattleEvent::UnitBorn, BattleEvent::UnitFinish];
impl Checker for CertainCharacter {
    fn init(&self, state: &mut States) {
        state.add(Heard::default());
        state.add(Least(self.least));
    }
    // 309EF4C
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        load_least(b, a, self.least);
    }
    // 309F2E8 / 309F350: inversion does not apply to a missing or dead owner.
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return false;
        };
        if !b.is_character(owner) || !b.alive(owner) {
            return false;
        }
        let units = b.tables().of_side(b.unit(owner).side);
        let count = units
            .iter()
            .filter(|&&id| match &self.key {
                Some(key) => b.alive(id) && b.unit_key(id) == key,
                None => live_card(b, id, b.character_data(owner).linked),
            })
            .count();
        (count as i32 >= b.ability(a).own.get::<Least>().0) ^ self.inverse
    }
    // 309F000 / 309F87C: despite the callback name, no rally-point rebirth.
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let (class, me) = (self.clone(), a.clone());
        let listener: Listener = Arc::new(move |b, (unit, _)| {
            let (Some(owner), Some(unit)) = (b.ability(&me).owner.lock(b), unit) else {
                return;
            };
            if b.unit(unit).side == b.unit(owner).side {
                let on = class.initial(b, &me);
                toggle::set(b, &me, on, false);
            }
        });
        hear_units(b, a, listener, &BIRTH_FINISH);
    }
    // 309F174
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        forget_units(b, a, &BIRTH_FINISH);
    }
    fn tick(&self, _: &mut BattleController, _: &AbilityRef, _: Fp) -> Option<bool> {
        None
    }
}
impl Professions {
    /// 30A13C8
    fn holds(&self, b: &BattleController, a: &AbilityRef, owner: InstanceId) -> bool {
        let player = b.unit(owner).player_side;
        let mut counts = std::collections::BTreeMap::<i32, i32>::new();
        for &id in b.tables().of_side(BattleSide::Ally) {
            if !b.is_character(id) || !b.alive_or_dying(id) || b.unit(id).player_side != player {
                continue;
            }
            // 2BF7BE0
            let profession = b.profession(id);
            if self.mask == 0 || profession & !self.mask == 0 {
                *counts.entry(profession).or_default() += 1;
            }
        }
        let count = match self.count {
            Count::Units => counts.values().sum(),
            Count::Same => counts.values().copied().max().unwrap_or(0),
            Count::Different => counts.len() as i32,
        };
        count >= b.ability(a).own.get::<Least>().0
    }
}
impl Checker for Professions {
    fn init(&self, state: &mut States) {
        state.add(Heard::default());
        state.add(Least(self.least));
    }
    /// 30A1468
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        load_least(b, a, self.least);
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.holds(b, a, b.ability_owner(a))
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let (class, me) = (self.clone(), a.clone());
        let listener: Listener = Arc::new(move |b, (unit, _)| {
            let (Some(owner), Some(unit)) = (b.ability(&me).owner.lock(b), unit) else {
                return;
            };
            if b.unit(unit).side == b.unit(owner).side {
                // 30A2388 sets the toggle, 30A23AC sets it again to what it then says.
                let on = class.holds(b, &me, owner);
                toggle::set(b, &me, on, false);
                toggle::turn(b, &me, toggle::toggled(b, &me));
            }
        });
        hear_units(b, a, listener, &UNITS);
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        forget_units(b, a, &UNITS);
    }
    fn tick(&self, _: &mut BattleController, _: &AbilityRef, _: Fp) -> Option<bool> {
        None
    }
}
impl Adjacent {
    /// 3098CAC
    fn holds(&self, b: &BattleController, owner: InstanceId) -> bool {
        let side = self.side.unwrap_or(b.unit(owner).side);
        let mut others = b.tables().of_side(side).iter().copied();
        let counts = |&id: &InstanceId| id != owner && b.alive(id) && self.is_kind(b, id);
        if self.all {
            others.filter(counts).all(|id| self.reaches(b, owner, id))
        } else {
            others.any(|id| counts(&id) && self.reaches(b, owner, id) && self.is_tagged(b, id))
        }
    }
    /// 3099184
    fn is_kind(&self, b: &BattleController, id: InstanceId) -> bool {
        match self.kind {
            Kind::Any => true,
            Kind::Professions(mask) => b.is_character(id) && b.profession(id) & !mask == 0,
            Kind::Buildable(mask) => {
                b.is_character(id) && b.character(id).build_condition.buildable & mask > 0
            }
        }
    }
    /// 30993AC
    fn reaches(&self, b: &BattleController, owner: InstanceId, id: InstanceId) -> bool {
        let (from, to) = (b.grid(owner), b.grid(id));
        match &self.reach {
            &Reach::Steps { square, min, max } => {
                let (x, y) = ((to.col - from.col).abs(), (to.row - from.row).abs());
                let steps = if square { x.max(y) } else { x + y };
                steps >= min && (max < 0 || steps <= max)
            }
            // LitePhysicsUtil.CheckOverlapInBox 2AAC368, CheckContainsPosition 2AABC50
            Reach::Range(key) => {
                let Some(range) = b.game().and_then(|game| game.run.ranges.get(&**key)) else {
                    return false;
                };
                let direction = b.unit(owner).direction;
                let holds = |to: GridPosition| {
                    let to = ((to.col - from.col) as f32, (to.row - from.row) as f32);
                    let (col, row) = turned_up(to, direction);
                    let (row, col) = (row as i32, col as i32);
                    range.tiles.contains(&GridPosition { row, col })
                };
                let giant = b.is_enemy(id) && b.is_giant_boss(id);
                holds(to) || giant && b.enemy(id).sub_tiles.iter().any(|&tile| holds(tile))
            }
        }
    }
    /// 3099674: Enemy.CheckHasFilterTag 2B7F9D0, Trap.CheckHasFilterTag 2BC2E98.
    fn is_tagged(&self, b: &BattleController, id: InstanceId) -> bool {
        let own = if b.is_enemy(id) {
            &*b.enemy(id).tags
        } else {
            let token = b.character_data(id).token.as_ref();
            token.map_or(&[][..], |token| &token.filter_tags)
        };
        self.tags.iter().all(|tag| own.contains(tag))
    }
}

/// RootTileBuildableMaskToggleChecker (30A36F0)
#[derive(Debug)]
pub(crate) struct RootTile(pub i32);
impl Checker for RootTile {
    fn init(&self, _: &mut States) {}
    fn load(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let root = b.ability(a).owner.lock(b).and_then(|id| b.root_tile(id));
        root.is_some_and(|at| self.0 & b.tile(at).conditions > 0)
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// 30A361C
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        toggle::set(b, a, false, false);
    }
    /// 30A3868
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
}
/// AdjacentTileToggleChecker (3099A1C)
#[derive(Debug)]
pub(crate) struct Tiles {
    pub places: Places,
    pub wants: TileCondition,
    pub ticks: bool,
}
#[derive(Debug)]
pub(crate) enum Places {
    /// Offsets on the map, or those `turned` with its owner, of one that faces right.
    Offsets {
        list: Vec<GridPosition>,
        turned: bool,
    },
    /// The row of range_table.json that `range_id` of the board can replace.
    Range(Arc<str>),
}
/// AdjacentTileToggleChecker.TileCondition
#[derive(Debug)]
pub(crate) struct TileCondition {
    pub highland: bool,
    pub buildable: i32,
    pub conditions: i32,
    pub key: Option<String>,
}
#[derive(Clone, Default)]
struct Wanted {
    count: i32,
    range: Option<Arc<str>>,
}
impl Checker for Tiles {
    fn init(&self, state: &mut States) {
        state.add(Wanted::default());
    }
    /// 30998B8
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let wanted = Wanted {
            count: board.int("cnt").unwrap_or(0),
            range: board.text("range_id").map(Arc::from),
        };
        *b.ability_mut(a).own.get_mut() = wanted;
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return false;
        };
        let wanted = b.ability(a).own.get::<Wanted>();
        let (from, direction) = (b.grid(owner), b.unit(owner).direction);
        // GridPosition.RotateVector of what lies there for one that faces up.
        let place = |tile: (f32, f32)| {
            let (col, row) = turned_up(tile, (4 - direction) % 4);
            GridPosition {
                row: from.row + row as i32,
                col: from.col + col as i32,
            }
        };
        let grid = |tile: &GridPosition| (tile.col as f32, tile.row as f32);
        let holds = |&at: &GridPosition| b.on_map(at) && self.wants.holds(b.tile(at));
        let count = match &self.places {
            // 3099AF8, 309A168
            Places::Offsets { list, turned: true } => {
                let right = 1;
                let tiles = list.iter().map(|tile| place(turned_up(grid(tile), right)));
                tiles.filter(holds).count()
            }
            Places::Offsets { list, .. } => {
                let tiles = list.iter().map(|tile| GridPosition {
                    row: from.row + tile.row,
                    col: from.col + tile.col,
                });
                tiles.filter(holds).count()
            }
            // 3099CC4
            Places::Range(own) => {
                let key = wanted.range.as_ref().unwrap_or(own);
                let row = b.game().and_then(|game| game.run.ranges.get(&**key));
                row.map_or(0, |row| {
                    let tiles = row.tiles.iter().map(|tile| place(grid(tile)));
                    tiles.filter(holds).count()
                })
            }
        };
        count as i32 >= wanted.count
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// 30999B0
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        toggle::set(b, a, false, false);
    }
    /// 309A298
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        self.ticks.then(|| self.initial(b, a))
    }
}
impl TileCondition {
    /// 3099FA8
    fn holds(&self, tile: &crate::stage::Tile) -> bool {
        let both = self.buildable & tile.buildable;
        (both > 0 || both == tile.buildable)
            && tile.highland == self.highland
            && self.conditions & tile.conditions == self.conditions
            && self.key.as_deref().is_none_or(|key| *tile.key == *key)
    }
}
#[derive(Debug)]
pub(crate) enum HasBuff {
    /// FilterBuffToggleChecker (309FFB4)
    One { key: String, exclude: bool },
    /// FilterBuffCountFitToggleChecker (309FAA8): how many of the keys the owner has, not how many buffs.
    Count {
        keys: Vec<String>,
        min: i32,
        max: i32,
    },
}
impl HasBuff {
    /// TOGGLE_CHECKER_TICK, which 30A0134 and 309FEF4 give to their tickers.
    const PERIOD: i32 = 10;
}
impl Checker for HasBuff {
    fn init(&self, state: &mut States) {
        state.add(PeriodicTicker::new(Self::PERIOD));
    }
    fn load(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// A dead owner does not take part in `_excludeBuff`.
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let Some(id) = b.ability(a).owner.lock(b) else {
            return false;
        };
        let has = |key: &String| b.enabled_buffs(id, key, By::Anyone).next().is_some();
        match self {
            Self::One { key, exclude } => has(key) != (*exclude && b.alive(id)),
            Self::Count { keys, min, max } => {
                let count = keys.iter().filter(|key| has(key)).count() as i32;
                b.alive(id) && (*min..=*max).contains(&count)
            }
        }
    }
    /// 30A0134, 309FDC8
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        *b.ability_mut(a).own.get_mut() = PeriodicTicker::new(Self::PERIOD);
    }
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// 30A01B4, 309FE44
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        let due = b.ability_mut(a).own.get_mut::<PeriodicTicker>().due();
        due.then(|| self.initial(b, a))
    }
}
/// AbnormalFlagsToggleChecker (3097BF0).
#[derive(Clone, Debug)]
pub(crate) struct HasFlag {
    pub flags: Vec<Flag>,
    pub combos: Vec<u64>,
    /// `_disableWhenAbnormalFlag`
    pub disable: bool,
}
impl HasFlag {
    fn holds(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let owner = b.ability(a).owner.lock(b);
        owner.is_some_and(|id| {
            let unit = b.unit(id);
            let found = self.flags.iter().any(|&flag| unit.has(flag))
                || self
                    .combos
                    .iter()
                    .any(|&mask| unit.attributes.flags.combo(mask, false));
            found != self.disable
        })
    }
}
impl Checker for HasFlag {
    fn init(&self, state: &mut States) {
        state.add(Heard::default());
    }
    fn load(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.holds(b, a)
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let (class, me) = (self.clone(), a.clone());
        // 3097DE0
        let listener: Listener = Arc::new(move |b, _| {
            let owner = b.ability(&me).owner.lock(b);
            if owner.is_some_and(|id| b.alive(id)) {
                let on = class.holds(b, &me);
                toggle::set(b, &me, on, false);
            }
        });
        let owner = b.ability_owner(a);
        let events = &mut b.unit_mut(owner).events;
        events.listen(UnitEvent::AbnormalFlagDirty, false, &listener);
        events.listen(UnitEvent::AbnormalComboDirty, false, &listener);
        b.ability_mut(a).own.get_mut::<Heard>().0 = Some(listener);
    }
    /// 3097968
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        let listener = b.ability_mut(a).own.get_mut::<Heard>().0.take();
        if let Some((id, listener)) = b.ability(a).owner.lock(b).zip(listener) {
            let events = &mut b.unit_mut(id).events;
            events.forget(UnitEvent::AbnormalFlagDirty, &listener);
            events.forget(UnitEvent::AbnormalComboDirty, &listener);
        }
    }
    fn tick(&self, _: &mut BattleController, _: &AbilityRef, _: Fp) -> Option<bool> {
        None
    }
}
/// RangeTileToggleChecker (30A2800)
#[derive(Debug)]
pub(crate) struct RangeTiles {
    pub selector: SelectorId,
    /// `_rangeToLoad`
    pub range: RangeId,
}
#[derive(Clone, Default)]
struct Search {
    /// m_minCnt
    least: usize,
    initial: bool,
}
impl Checker for RangeTiles {
    fn init(&self, state: &mut States) {
        state.add(Search::default());
    }
    /// 30A248C
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board)).clone();
        let number = |key, other| board.number(key).unwrap_or(other);
        let options = RangeOptions {
            id: board.text("range_id").map(Arc::from),
            radius: number("range_radius", 0.) * number("range_scale", 1.),
        };
        let least = board.int("cnt").unwrap_or(1).max(0) as usize;
        b.ability_mut(a).own.get_mut::<Search>().least = least;
        let range = b.unit(b.ability_owner(a)).ranges[self.range.0].clone();
        b.reset_range(&range, &options, &board);
    }
    /// 30A2990 searches here, just before anyone asks.
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let initial = self.holds(b, a);
        b.ability_mut(a).own.get_mut::<Search>().initial = initial;
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.ability(a).own.get::<Search>().initial
    }
    /// 30A2924
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        toggle::set(b, a, false, false);
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    /// 30A2754
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.holds(b, a))
    }
}
impl RangeTiles {
    fn holds(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let Some(id) = b.ability(a).owner.lock(b) else {
            return false;
        };
        let selector = b.unit(id).selectors[self.selector.0].clone();
        b.find_tiles(&selector).len() >= b.ability(a).own.get::<Search>().least
    }
}
