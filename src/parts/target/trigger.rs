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

/// AlwaysTrigger 2B424CC, which has no target (2B42400).
#[derive(Debug)]
struct Always;

pub(in crate::parts) fn always(_: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    Ok(Arc::new(Always))
}

impl TriggerClass for Always {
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

/// GroupTrigger with its `_checkType` and `_resetTriggers`.
#[derive(Debug)]
struct Group {
    all: bool,
    resets: bool,
}

pub(in crate::parts) fn group(f: &mut dyn Fields) -> Result<Arc<dyn TriggerClass>> {
    let types = &[("ALL", 0), ("AT_LEAST_ONE", 1)];
    let kind = f.member("_checkType", types, Data("require a CheckType"));
    let resets = f.truth("_resetTriggers");
    Ok(Arc::new(Group {
        all: kind? == 0,
        resets: resets?,
    }))
}

impl TriggerClass for Group {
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
    /// Reset 2B45F0C and SetData 2B46060. A child that it does not reset hears of the board alone.
    fn reset(&self, battle: &mut BattleController, own: &TriggerRef, ability: &Targeting) {
        for child in battle.trigger(own).children.clone() {
            match self.resets {
                true => battle.reset_trigger(&child, ability),
                false => {
                    if let Some(selector) = battle.trigger(&child).selector.clone() {
                        battle.read_selector_board(&selector, &ability.board);
                    }
                }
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
