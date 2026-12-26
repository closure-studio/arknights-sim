//! Torappu.Battle.EnemyRistar (cs 488945): what would push it fills the count of its hits instead.
use super::enemy::EnemyClass;
use crate::engine::blackboard::BlackboardValue;
use crate::engine::{BattleController, BuffId, By, InstanceId, ObjectPtr, UnitClass};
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
struct Hits {
    /// m_useHitRange.
    limited: bool,
    /// m_hitCounter, which it looks for once in each mode, and m_maxHitCount, once in its life.
    counter: Option<BuffId>,
    most: Option<i32>,
}

impl Ristar {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        Ok(Arc::new(Self {
            modes: d.numbers("_modeIndexToUseHitRange")?,
            range: d.word("_hitRangeId")?.map(Arc::from),
        }))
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
        (own.limited, own.counter) = (limited, None);
    }

    /// 2BA4918, whoever it is and whatever the force.
    fn knock_back(&self, battle: &mut BattleController, id: InstanceId, _: Vec2, _: f32, _: bool) {
        // hitCounter 2BA4370 and maxHitCount 2BA42B0.
        let own = battle.unit(id).own.get::<Hits>().clone();
        let counter = own
            .counter
            .or_else(|| battle.enabled_buffs(id, COUNTER, By::Anyone).next());
        battle.unit_mut(id).own.get_mut::<Hits>().counter = counter;
        let board = counter.and_then(|counter| battle.unit(id).buffs.board(counter.uid).cloned());
        let Some(board) = board else {
            return;
        };
        let most = own
            .most
            .unwrap_or_else(|| battle.board(Some(&board)).int("max_hit_count").unwrap_or(1));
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
