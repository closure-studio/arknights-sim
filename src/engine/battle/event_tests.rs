//! Chapters 8 and 10 of P5_BATTLE_FRAMEWORK.md: the context, the walks and the entries of the events.
use super::ability_tests::{MAIN_01_01, SPOT, captured_battle, load};
use super::buff_tests::{buff, run_for, struck, stunning};
use super::lifecycle::Reason;
use super::lifecycle_tests::finish;
use super::node_tests::{
    Act, clear_all, cost, create, damage_scale, evade, finish_buff, give, named, new, with,
};
use super::side_tests::{advance_until, start};
use super::talent_tests::{neighbours, passive, uids};
use super::*;
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::event_pool::Told;
use crate::engine::{Arg, InstanceId, Listener, Modifier, ObjectPtr, TargetType, UnitEvent};
use crate::entity::{AbilityBuff, Attribute, BuffData, DamageType, Operation};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub(super) fn costs(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<i32> {
    let from = b.trace().unwrap().len();
    act(b);
    let rows = b.trace().unwrap()[from..].iter();
    let costs = rows.filter_map(|row| match row.event {
        Event::CostMod { delta, .. } => Some(delta),
        _ => None,
    });
    costs.collect()
}

fn hit(b: &mut BattleController, id: InstanceId) {
    struck(b, None, id, Fp::from(100), DamageType::Physical);
}

#[derive(Debug)]
struct Pays(i32);

impl ActionNode for Pays {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        battle.modify_cost(None, self.0);
        true
    }
}

pub(super) fn pays(key: &str, events: &[(BuffEvent, i32)]) -> AbilityBuff {
    let events = events.iter();
    let lists = events.map(|&(event, by)| (event, ActionList::new(vec![Box::new(Pays(by))])));
    let data = BuffData {
        alone: true,
        template: named(Arc::new(lists.collect())),
        ..buff(key, &[]).into()
    };
    AbilityBuff {
        data: data.into(),
        board: Arc::default(),
    }
}

#[derive(Debug)]
struct Breaks(AtomicU32);

impl ActionNode for Breaks {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        assert_eq!(self.0.load(Relaxed), 0, "{}", self.0.fetch_sub(1, Relaxed));
        battle.modify_cost(None, 1);
        true
    }
}

// 2749A8C limits the current list, not the walk or a sibling's first entry.

// 274D7E4 still sweeps after an unobserved always-entry, unlike the conditional entry at 275C270.

fn paid(by: i32) -> Listener {
    Arc::new(move |battle: &mut BattleController, (_, given): Told| {
        let of_cost = |own: &Modifier| own.target_type() == TargetType::Cost;
        if !matches!(&given, Arg::Modifier(own) if of_cost(own)) {
            battle.modify_cost(None, by);
        }
    })
}

pub(super) fn heard(
    b: &mut BattleController,
    id: InstanceId,
    buffs: &[(BuffEvent, i32)],
    unit: &[(UnitEvent, i32)],
    battle: &[(BattleEvent, i32)],
) -> u32 {
    for &(event, by) in unit {
        let pool = &mut b.unit_mut(id).events;
        pool.listen(event, false, &paid(10 + by));
    }
    for &(event, by) in battle {
        b.events.listen(event, false, &paid(100 + by));
    }
    b.put(id, None, pays("hears", buffs))
}
