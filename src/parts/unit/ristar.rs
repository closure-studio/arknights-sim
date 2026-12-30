//! Torappu.Battle.EnemyRistar (cs 488945): what would push it fills the count of its hits instead.
use super::enemy::EnemyClass;
use crate::engine::blackboard::BlackboardValue;
use crate::engine::{
    BattleController, BoardRef, BuffId, By, InstanceId, Modifier, ObjectPtr, UnitClass,
};
use crate::math::Vec2;
use crate::read::{Fields, Result};
use std::sync::Arc;

const COUNTER: &str = "enemy_ristar_hit_counter";

#[derive(Debug)]
pub(super) struct Ristar {
    /// `_modeIndexToUseHitRange`, in which it can be hit only from the range `_hitRangeId`.
    modes: Vec<i32>,
    range: Option<Arc<str>>,
}

#[derive(Clone, Default)]
pub(crate) struct Hits {
    /// m_useHitRange.
    limited: bool,
    /// m_hitCounter, which it looks for once in each mode, and m_maxHitCount, once in its life.
    counter: Option<BuffId>,
    most: Option<i32>,
    /// m_hitCount, which only the progress beside its SP shows (2BA44BC).
    pub(crate) count: i32,
}

impl Ristar {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        Ok(Arc::new(Self {
            modes: d.numbers("_modeIndexToUseHitRange")?,
            range: d.word("_hitRangeId")?.map(Arc::from),
        }))
    }
}

pub(in crate::parts) fn first_counter(battle: &BattleController, id: InstanceId) -> Option<BuffId> {
    battle.enabled_buffs(id, COUNTER, By::Anyone).next()
}

/// hitCounter 2BA4370, and its board.
fn counter(battle: &mut BattleController, id: InstanceId) -> Option<BoardRef> {
    let known = battle.unit(id).own.get::<Hits>().counter;
    let known = known.or_else(|| first_counter(battle, id));
    let unit = battle.unit_mut(id);
    unit.own.get_mut::<Hits>().counter = known;
    known.and_then(|own| unit.buffs.board(own.uid).cloned())
}

/// UpdateHitCount 2BA4730.
pub(in crate::parts) fn refresh_count(battle: &mut BattleController, id: InstanceId, clear: bool) {
    if let Some(board) = counter(battle, id) {
        if clear {
            battle.write(Some(&board), "hit_count", BlackboardValue::Number(0.));
        }
        let count = battle.board(Some(&board)).int("hit_count").unwrap_or(0);
        battle.unit_mut(id).own.get_mut::<Hits>().count = count;
    }
}

impl UnitClass for Ristar {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 2BA4428.
    fn hit_range_id(&self, battle: &BattleController, id: InstanceId) -> Option<Arc<str>> {
        let limited = battle
            .unit(id)
            .own
            .find::<Hits>()
            .is_some_and(|own| own.limited);
        self.range.clone().filter(|_| limited)
    }

    /// 2BA4638.
    fn mode_changed(&self, battle: &mut BattleController, id: InstanceId, last: Option<usize>) {
        EnemyClass.mode_changed(battle, id, last);
        let limited = self.modes.contains(&(battle.unit(id).mode as i32));
        let own = &mut battle.unit_mut(id).own;
        if own.find::<Hits>().is_none() {
            own.add(Hits::default());
        }
        let own = own.get_mut::<Hits>();
        (own.limited, own.counter, own.count) = (limited, None, 0);
    }

    /// 2BA4828, with UpdateHitCount 2BA4730: what counts is the buff.
    fn take_damage(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        modifier: &mut Modifier,
        force: bool,
    ) {
        EnemyClass.take_damage(battle, id, modifier, force);
        if self.modes.contains(&(battle.unit(id).mode as i32)) {
            refresh_count(battle, id, false);
        }
    }

    /// 2BA4918, whoever it is and whatever the force.
    fn knock_back(&self, battle: &mut BattleController, id: InstanceId, _: Vec2, _: f32, _: bool) {
        let Some(board) = counter(battle, id) else {
            return;
        };
        // maxHitCount 2BA42B0.
        let most = battle.unit(id).own.get::<Hits>().most;
        let most =
            most.unwrap_or_else(|| battle.board(Some(&board)).int("max_hit_count").unwrap_or(1));
        battle.unit_mut(id).own.get_mut::<Hits>().most = Some(most);
        battle.write(
            Some(&board),
            "hit_count",
            BlackboardValue::Number(most as f32),
        );
    }

    /// 2BA4A38.
    fn begin_pull(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: ObjectPtr,
        _: Vec2,
        _: f32,
    ) -> bool {
        false
    }
}
