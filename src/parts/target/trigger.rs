//! The classes of trigger that a run executes (appendix B of P5_BATTLE_FRAMEWORK.md).
use crate::engine::{BattleController, InstanceId, ObjectPtr, Trigger, TriggerClass, TriggerRef};
use crate::entity::Targeting;
use crate::read::Rule::Data;
use crate::read::{Fields, Result};
use std::sync::Arc;

/// Reads the fields of its class.
pub(crate) type TriggerReader = fn(&mut dyn Fields) -> Result<Arc<dyn TriggerClass>>;

/// DEFAULT_SEARCH_TARGET_TICK of a SelectorTrigger, unless the data say another one, which can be 0 (2B48130).
const SEARCH_TARGET_TICK: u32 = 3;
/// That of a TileTrigger (2B4AF84).
const SEARCH_TILE_TICK: u32 = 5;

/// SelectorTrigger, with `_minTargetNum`, `_keepTarget` and `_overrideSearchTargetTick`.
#[derive(Debug)]
struct Selects {
    least: usize,
    ranged: bool,
    keeps: bool,
    period: u32,
}

impl Selects {
    fn read(f: &mut dyn Fields) -> Result<Self> {
        let (least, keeps) = (f.whole("_minTargetNum"), f.truth("_keepTarget"));
        let period = f.whole("_overrideSearchTargetTick")?;
        Ok(Self {
            least: least?.max(0) as usize,
            ranged: false,
            keeps: keeps?,
            period: match u32::try_from(period) {
                Ok(period) => period,
                Err(_) => SEARCH_TARGET_TICK,
            },
        })
    }
}

pub(in crate::parts) fn selects(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Selects::read(f)?))
}

pub(in crate::parts) fn ranged(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Selects {
        ranged: true,
        ..Selects::read(f)?
    }))
}
impl TriggerClass for Selects {
    fn ignores_free(&self) -> bool {
        self.ranged
    }
    fn period(&self) -> u32 {
        self.period
    }
    fn extends(&self) -> bool {
        true
    }
    /// Search 2B47030. One that is not due leaves the last target.
    fn search(&self, battle: &mut BattleController, own: &TriggerRef, force: bool) -> bool {
        if !battle.begin_search(own, force) {
            return false;
        }
        let selector = battle.trigger(own).selector.clone();
        let found = selector.and_then(|selector| battle.find_targets(&selector));
        let found = found.unwrap_or_default();
        let last = battle.trigger_target(own);
        let kept = last.filter(|last| self.keeps && found.contains(last));
        let target = match found.len() < self.least {
            true => None,
            false => kept.or_else(|| found.first().copied()),
        };
        // One that asks for no one says no all the same without a target (2B47290).
        let target = target.map(|target| ObjectPtr::new(battle, target));
        battle.trigger_mut(own).last = target;
        target.is_some()
    }
}

#[derive(Debug)]
struct Boomberang(Selects);

pub(in crate::parts) fn boomberang(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Boomberang(Selects::read(f)?)))
}
impl TriggerClass for Boomberang {
    fn period(&self) -> u32 {
        self.0.period
    }
    fn extends(&self) -> bool {
        true
    }
    // 2B4263C: cache the trait before binding the base selector.
    fn reset(&self, b: &mut BattleController, t: &TriggerRef, ability: &Targeting) {
        let owner = b.trigger(t).owner.lock(b);
        if let Some(a) = owner.and_then(|id| crate::parts::ability::boomberang::component(b, id)) {
            b.trigger_mut(t).own.add(a);
        }
        self.0.reset(b, t, ability);
    }
    // 2B428A4: an outstanding shot blocks even forced searches without advancing the ticker.
    fn search(&self, b: &mut BattleController, t: &TriggerRef, force: bool) -> bool {
        b.trigger(t)
            .own
            .find::<crate::entity::AbilityRef>()
            .is_none_or(|a| crate::parts::ability::boomberang::ready(b, a))
            && self.0.search(b, t, force)
    }
}

/// HunterBulletTrigger (2B47BA0, 2B47F14, 2B4818C, 2B4822C).
#[derive(Debug)]
struct HunterBullet {
    base: Selects,
    valid: Vec<i32>,
    check_reload: bool,
    reload_flag: i32,
}

pub(in crate::parts) fn hunter_bullet(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(HunterBullet {
        base: Selects::read(f)?,
        valid: f.members(
            "_triggerValidType",
            &[("FULL", 0), ("HAS_BULLET_BUT_NOT_FULL", 1), ("ZERO", 2)],
            Data("require a HunterBulletType"),
        )?,
        check_reload: f.truth("_checkReloadFlag")?,
        reload_flag: f.whole("_reloadFlag")?,
    }))
}
impl TriggerClass for HunterBullet {
    fn period(&self) -> u32 {
        self.base.period
    }
    fn extends(&self) -> bool {
        true
    }
    // 2B47C60, 2B47F94: bind_trigger clears the cached ability on reset.
    fn search(&self, b: &mut BattleController, t: &TriggerRef, force: bool) -> bool {
        let cached = b.trigger(t).own.find::<crate::entity::AbilityRef>();
        let ta = cached.cloned().or_else(|| {
            let id = b.trigger(t).owner.lock(b)?;
            let ta = crate::parts::node::calculation::trait_ability(b, id)?;
            b.trigger_mut(t).own.add(ta.clone());
            Some(ta)
        });
        let Some(ta) = ta else {
            return false;
        };
        let bb = b.board(Some(&b.ability(&ta).board));
        if self.check_reload && bb.int("RELOAD_FLAG").unwrap_or(0) != self.reload_flag {
            return false;
        }
        let cnt = bb.int("cnt").unwrap_or(0);
        let max_cnt = bb.int("max_cnt").unwrap_or(0);
        let ok = self.valid.iter().any(|&kind| match kind {
            0 => cnt == max_cnt,
            1 => cnt >= 1 && cnt < max_cnt,
            2 => cnt == 0,
            _ => false,
        });
        ok && self.base.search(b, t, force)
    }
}

/// FuzeSkill2Trigger (2B44DD8, 2B44E50, 2B44EB8, 2B44FDC, 2B4534C, 2B45568).
#[derive(Debug)]
struct FuzeSkill2;

pub(in crate::parts) fn fuze_skill2(_: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(FuzeSkill2))
}
impl TriggerClass for FuzeSkill2 {
    /// 2B44E50: isReadyToTrig always returns true.
    fn ready(&self, _: &BattleController, _: &crate::engine::Trigger) -> bool {
        true
    }
    /// 2B45568: CheckTargetIn always returns true.
    fn contains(
        &self,
        _: &BattleController,
        _: &crate::engine::Trigger,
        _: crate::math::Vec2,
    ) -> bool {
        true
    }
    /// 2B44FDC, 2B4534C: two tiles ahead along owner.direction; first must be HIGHLAND
    /// (origin or current) or hold Trap "trap_141_sheltr", second must be WALK-passable.
    fn search(&self, b: &mut BattleController, t: &TriggerRef, _: bool) -> bool {
        let Some(owner) = b.trigger(t).owner.lock(b) else {
            return false;
        };
        b.trigger_mut(t).last = None;
        let grid = b.grid(owner);
        let dir = b.unit(owner).direction as usize;
        let Some(&(dr, dc)) = crate::stage::map::FOUR.get(dir) else {
            return false;
        };
        let p1 = crate::stage::GridPosition {
            row: grid.row + dr,
            col: grid.col + dc,
        };
        let p2 = crate::stage::GridPosition {
            row: grid.row + dr * 2,
            col: grid.col + dc * 2,
        };
        if !b.on_map(p1) || !b.on_map(p2) {
            return false;
        }
        if !b.original_highland(p1)
            && !b.tile(p1).highland
            && b.bottom_trap(p1)
                .is_none_or(|id| b.unit_key(id) != "trap_141_sheltr")
        {
            return false;
        }
        if !b.map().passable(p2, crate::stage::map::MotionMode::Walk) {
            return false;
        }
        b.trigger_mut(t).last = Some(ObjectPtr::new(b, owner));
        true
    }
}

#[derive(Debug)]
struct Conditional {
    base: Selects,
    buffs: Vec<String>,
    contains: bool,
    all: bool,
    sp: bool,
    excluded: Vec<crate::entity::Flag>,
}

pub(in crate::parts) fn conditional(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    use crate::read::Unused;
    let contains = f.truth("_checkContainBuffs")?;
    let buffs = if f.truth("_excludeBuffs")? || contains {
        f.words("_buffKeys")?
    } else {
        f.ignore(Unused::Native, &["_buffKeys"]);
        vec![]
    };
    let excluded = if f.truth("_checkNotAbnormalFlags")? {
        super::options::abnormal_flags(f)?
    } else {
        f.ignore(Unused::Native, &["_abnormalFlags"]);
        vec![]
    };
    Ok(Arc::new(Conditional {
        base: Selects::read(f)?,
        buffs,
        contains,
        all: f.truth("_isAnd")?,
        sp: f.truth("_checkHasSp")?,
        excluded,
    }))
}
impl TriggerClass for Conditional {
    fn period(&self) -> u32 {
        self.base.period
    }
    fn extends(&self) -> bool {
        true
    }
    fn search(&self, b: &mut BattleController, own: &TriggerRef, force: bool) -> bool {
        let allowed = b.trigger(own).owner.lock(b).is_some_and(|id| {
            let has = |k: &String| {
                b.enabled_buffs(id, k, crate::engine::By::Anyone)
                    .next()
                    .is_some()
            };
            let matches = if self.contains && self.all {
                self.buffs.iter().all(has)
            } else {
                self.buffs.iter().any(has) == self.contains
            };
            matches
                && (!self.sp || b.unit(id).sp.value() > crate::engine::Fp::default())
                && !self.excluded.iter().any(|&flag| b.unit(id).has(flag))
        });
        // 2B4A80C: even a failed condition advances the ticker and updates the target.
        self.base.search(b, own, force) && allowed
    }
}

/// BuffTrigger: CheckBuffs 2B42C3C, which Search 2B42E84 only repeats. It has no target.
#[derive(Debug)]
struct Buffs {
    keys: Vec<String>,
    check: i32,
}

pub(in crate::parts) fn buffs(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Buffs {
        keys: f.words("_buffKeys")?,
        check: f.member(
            "_checkType",
            &[("No", 0), ("Any", 1), ("All", 2)],
            Data("require a CheckType"),
        )?,
    }))
}
impl TriggerClass for Buffs {
    fn ready(&self, b: &BattleController, t: &Trigger) -> bool {
        let Some(id) = t.owner.lock(b) else {
            return false;
        };
        let has = |key: &String| {
            b.enabled_buffs(id, key, crate::engine::By::Anyone)
                .next()
                .is_some()
        };
        match self.check {
            0 => !self.keys.iter().any(has),
            1 => self.keys.iter().any(has),
            _ => self.keys.iter().all(has),
        }
    }
    fn target(&self, _: &BattleController, _: &Trigger) -> Option<InstanceId> {
        None
    }
    fn contains(&self, b: &BattleController, t: &Trigger, _: crate::math::Vec2) -> bool {
        self.ready(b, t)
    }
    fn search(&self, b: &mut BattleController, t: &TriggerRef, _: bool) -> bool {
        self.ready(b, b.trigger(t))
    }
}

/// AlwaysTrigger 2B424CC, which has no target (2B42400).
#[derive(Debug)]
struct Always;

#[derive(Debug)]
struct HpRatio {
    compare: super::Comparison,
    ratio: crate::engine::Fp,
    lock: Option<(super::Comparison, crate::engine::Fp)>,
}
#[derive(Clone)]
struct RatioState {
    locked: bool,
    ability: Option<crate::entity::AbilityRef>,
}
pub(in crate::parts) fn hp_ratio(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    use crate::parts::card::fixed;
    let lock = if f.truth("_lockAfterSatisfied")? {
        Some((
            super::Comparison::read(f, "_lockCompareType")?,
            fixed(f, "_lockHpRatio")?,
        ))
    } else {
        f.ignore(
            crate::read::Unused::Native,
            &["_lockCompareType", "_lockHpRatio"],
        );
        None
    };
    Ok(Arc::new(HpRatio {
        compare: super::Comparison::read(f, "_compareType")?,
        ratio: fixed(f, "_hpRatio")?,
        lock,
    }))
}
impl TriggerClass for HpRatio {
    fn ready(&self, _: &BattleController, t: &Trigger) -> bool {
        self.lock.is_none() || !t.own.get::<RatioState>().locked
    }
    fn reset(&self, b: &mut BattleController, t: &TriggerRef, target: &Targeting) {
        let own = &mut b.trigger_mut(t).own;
        own.add(RatioState {
            locked: false,
            ability: target.ability.clone(),
        });
    }
    fn target(&self, _: &BattleController, _: &Trigger) -> Option<InstanceId> {
        None
    }
    fn contains(&self, _: &BattleController, _: &Trigger, _: crate::math::Vec2) -> bool {
        true
    }
    fn search(&self, b: &mut BattleController, t: &TriggerRef, _: bool) -> bool {
        let state = b.trigger(t).own.get::<RatioState>();
        if state.locked {
            return false;
        }
        let Some(id) = state
            .ability
            .as_ref()
            .and_then(|a| b.ability(a).owner.lock(b))
        else {
            return false;
        };
        let ratio = super::sort::hp_ratio(b, id);
        // 2B479BC: satisfying the separate lock predicate suppresses this search too.
        if self
            .lock
            .as_ref()
            .is_some_and(|(op, bound)| op.test(ratio, *bound))
        {
            b.trigger_mut(t).own.get_mut::<RatioState>().locked = true;
            return false;
        }
        self.compare.test(ratio, self.ratio)
    }
}

pub(in crate::parts) fn always(_: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Always))
}

impl TriggerClass for Always {
    fn ready(&self, _: &BattleController, _: &Trigger) -> bool {
        true
    }
    fn contains(&self, _: &BattleController, _: &Trigger, _: crate::math::Vec2) -> bool {
        true
    }
    fn search(&self, _: &mut BattleController, _: &TriggerRef, _: bool) -> bool {
        true
    }
}

/// NeverTrigger 2B49374.
#[derive(Debug)]
struct Never;

pub(in crate::parts) fn never(_: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Never))
}

impl TriggerClass for Never {
    fn search(&self, _: &mut BattleController, _: &TriggerRef, _: bool) -> bool {
        false
    }
}

/// SelectorOrAlwaysTrigger 2B49F00 always searches first, then asks IAlwaysTrigger.
#[derive(Debug)]
struct SelectsOrAlways(Selects);

pub(in crate::parts) fn selects_or_always(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(SelectsOrAlways(Selects::read(f)?)))
}

impl TriggerClass for SelectsOrAlways {
    fn ready(&self, _: &BattleController, _: &Trigger) -> bool {
        true
    }
    fn period(&self) -> u32 {
        self.0.period
    }
    fn extends(&self) -> bool {
        true
    }
    fn search(&self, battle: &mut BattleController, own: &TriggerRef, _: bool) -> bool {
        self.0.search(battle, own, true)
            || battle
                .trigger(own)
                .selector
                .as_ref()
                .and_then(|s| battle.selector(s).ability.as_ref())
                .is_some_and(|a| battle.always_trigger(a))
    }
}

#[derive(Debug)]
struct Branch {
    key: String,
    loops: bool,
}
pub(in crate::parts) fn branch(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Branch {
        key: f.word("_branchId")?.unwrap_or_default(),
        loops: f.truth("_isLoop")?,
    }))
}
/// 2B48F9C. Neither question advances the cursor or selects a target.
impl TriggerClass for Branch {
    fn contains(&self, b: &BattleController, t: &Trigger, _: crate::math::Vec2) -> bool {
        self.ready(b, t)
    }
    fn ready(&self, b: &BattleController, t: &Trigger) -> bool {
        b.game().is_some()
            && t.own
                .find::<String>()
                .is_some_and(|key| b.scheduler(b.current_sid()).branch_ready(key, self.loops))
    }
    fn reset(&self, b: &mut BattleController, t: &TriggerRef, ability: &Targeting) {
        b.trigger_mut(t).own.add(
            ability
                .board
                .text("branch_id")
                .unwrap_or(&self.key)
                .to_owned(),
        );
    }
    fn search(&self, b: &mut BattleController, t: &TriggerRef, _: bool) -> bool {
        self.ready(b, b.trigger(t))
    }
}

#[derive(Debug)]
enum Cards {
    Count(String, i32, i32),
    Gain(String, bool),
    Buff(String, bool, bool, bool),
}
pub(in crate::parts) fn count(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Cards::Count(
        f.word("_cardKey")?.unwrap_or_default(),
        f.whole("_minCardCount")?,
        f.whole("_maxCardCount")?,
    )))
}
pub(in crate::parts) fn gain(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Cards::Gain(
        f.word("_cardKey")?.unwrap_or_default(),
        f.truth("_releaseDiscardIfAllUsedUp")?,
    )))
}
pub(in crate::parts) fn deck_buff(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Cards::Buff(
        f.word("_deckBuffKey")?.unwrap_or_default(),
        f.truth("_checkOneWithoutBuff")?,
        f.truth("_exceptTokenAndTrap")?,
        f.truth("_filterIsInHand")?,
    )))
}
#[test]
fn proper_count_measures_stock_not_rows() {
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    let c = b.card_of(id).unwrap();
    let key = b.card_data(c).member.character.clone();
    let t = b.attack_trigger(id).unwrap();
    b.trigger_mut(&t).own.add((4i32, 4i32));
    b.card_mut(c).state = crate::entity::card::CardState::Ready;
    b.card_mut(c).stock = 4;
    let trigger = Cards::Count(key, 4, 4);
    assert!(trigger.search(&mut b, &t, false));
    b.card_mut(c).stock = 3;
    assert!(!trigger.search(&mut b, &t, false));
}
impl TriggerClass for Cards {
    fn ready(&self, _: &BattleController, _: &Trigger) -> bool {
        true
    }
    fn contains(&self, _: &BattleController, _: &Trigger, _: crate::math::Vec2) -> bool {
        true
    }
    fn reset(&self, b: &mut BattleController, t: &TriggerRef, ability: &Targeting) {
        if let Self::Count(_, min, max) = self {
            b.trigger_mut(t).own.add((
                ability.board.int("min_cnt").unwrap_or(*min),
                ability.board.int("max_cnt").unwrap_or(*max),
            ));
        }
    }
    /// 2B4304C, 2B4579C, 2B433AC. The first two inspect the default deck only.
    fn search(&self, b: &mut BattleController, t: &TriggerRef, _: bool) -> bool {
        let hand = || b.hand(crate::engine::PlayerSide::Default);
        match self {
            Self::Count(key, ..) => {
                let &(min, max) = b.trigger(t).own.get::<(i32, i32)>();
                let n = hand()
                    .filter(|&c| b.card_data(c).member.character == *key && b.in_hand(c))
                    .map(|c| b.card(c).stock)
                    .sum::<i32>();
                !key.is_empty() && (min..=max).contains(&n)
            }
            Self::Gain(key, release) => {
                if key.is_empty() {
                    return false;
                }
                if hand().any(|c| {
                    b.card_data(c).member.character == *key
                        && !b.in_hand(c)
                        && b.card(c).state != crate::entity::card::CardState::Using
                }) {
                    return true;
                }
                *release && b.release_discarded(key)
            }
            Self::Buff(key, missing, except, in_hand) => {
                !key.is_empty()
                    && b.active_sides().any(|side| {
                        b.hand(side).any(|c| {
                            (!in_hand || b.in_hand(c))
                                && (!except || b.card_data(c).profession & 639 != 0)
                                && b.card(c).grants.iter().any(|g| g.given.data.key == *key)
                                    != *missing
                        })
                    })
            }
        }
    }
}

/// GroupTrigger with its `_checkType` and `_resetTriggers`.
#[derive(Debug)]
struct Group {
    real: bool,
    all: bool,
    resets: bool,
}

pub(in crate::parts) fn group(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    let types = &[("AT_LEAST_ONE", 0), ("ALL", 1)];
    let kind = f.member("_checkType", types, Data("require a CheckType"));
    let resets = f.truth("_resetTriggers");
    Ok(Arc::new(Group {
        real: f.truth("_useRealCheckTargetIn")?,
        all: kind? == 1,
        resets: resets?,
    }))
}

impl TriggerClass for Group {
    fn ready(&self, _: &BattleController, t: &Trigger) -> bool {
        !t.children.is_empty()
    }
    /// 2B45CC8: the non-real path reads readiness and never runs Search again.
    fn contains(&self, b: &BattleController, t: &Trigger, point: crate::math::Vec2) -> bool {
        if !self.real {
            return self.ready(b, t);
        }
        let child = |child| b.trigger_contains(child, point);
        if self.all {
            t.children.iter().all(child)
        } else {
            t.children.iter().any(child)
        }
    }
    /// Search 2B461CC: its target is that of the first child, or of the first one that says yes. The children
    /// before one that says no have searched all the same.
    fn search(&self, battle: &mut BattleController, own: &TriggerRef, force: bool) -> bool {
        let children = battle.trigger(own).children.clone();
        let mut children_left = children.iter();
        let found = match self.all {
            true => children_left
                .all(|child| battle.search_trigger(child, force))
                .then(|| children.first())
                .flatten(),
            false => children_left.find(|child| battle.search_trigger(child, force)),
        };
        let Some(found) = found else {
            return false;
        };
        let target = battle.trigger_target(found);
        let target = target.map(|target| ObjectPtr::new(battle, target));
        battle.trigger_mut(own).last = target;
        true
    }
    /// 2B46030: Reset propagates only with the flag; SetData is independent.
    fn reset(&self, battle: &mut BattleController, own: &TriggerRef, ability: &Targeting) {
        if self.resets {
            for child in battle.trigger(own).children.clone() {
                battle.bind_trigger(&child, ability);
            }
        }
    }
}

/// TileTrigger 2B4B09C: whether its selector finds `_minTileNum` tiles. Its target is its own unit (2B4AEA8).
#[derive(Debug)]
struct Tiles {
    least: usize,
}

pub(in crate::parts) fn tiles(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    let least = f.whole("_minTileNum")?;
    Ok(Arc::new(Tiles {
        least: least.max(0) as usize,
    }))
}

impl TriggerClass for Tiles {
    fn period(&self) -> u32 {
        SEARCH_TILE_TICK
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    fn target(&self, battle: &BattleController, own: &Trigger) -> Option<InstanceId> {
        own.owner.lock(battle)
    }
    fn search(&self, battle: &mut BattleController, own: &TriggerRef, force: bool) -> bool {
        if !battle.begin_search(own, force) {
            return false;
        }
        let selector = battle.trigger(own).selector.clone();
        let tiles = selector.map(|selector| battle.find_tiles(&selector));
        tiles.is_some_and(|tiles| tiles.len() >= self.least)
    }
}
