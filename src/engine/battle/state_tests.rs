//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: the state machines of the units.
use super::BattleController;
use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, crowd, run_for};
use super::event_tests::{costs, pays};
use super::flag_tests::gives;
use super::lifecycle::Reason;
use super::lifecycle_tests::instant_kill;
use super::modifier_tests::{Log, does};
use super::push_tests::hound;
use super::side_tests::{advance_until, start};
use super::skill_tests::alone;
use super::talent_tests::passive;
use crate::engine::{
    BattleEvent, BuffEvent, EnemyState, Flag, Fp, InstanceId, Listener, UnitClass, UnitEvent,
};
use crate::entity::{Attribute, Character, Operation, StateMachine};
use crate::parts::unit::enemy::EnemyClass;
use crate::trace::{Event, Record};
use serde_json::json;
use std::sync::{Arc, Mutex};

fn state(b: &BattleController, id: InstanceId) -> i32 {
    b.unit(id).machine.current()
}

fn states(
    b: &mut BattleController,
    id: InstanceId,
    event: UnitEvent,
    then: fn(&mut BattleController, InstanceId, usize),
) -> Arc<Mutex<Vec<i32>>> {
    let told = Arc::new(Mutex::new(Vec::new()));
    let own = Arc::clone(&told);
    let listener: Listener = Arc::new(move |b, _| {
        let count = own.lock().unwrap().len();
        own.lock().unwrap().push(state(b, id));
        then(b, id, count);
    });
    b.unit_mut(id).events.listen(event, false, &listener);
    told
}

#[derive(Debug, Default)]
struct Still(Mutex<Vec<(i32, i32, bool)>>);

impl UnitClass for Still {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn first_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        0
    }
    fn enter_state(&self, b: &mut BattleController, id: InstanceId, last: i32) {
        let known = b.tables().all().contains(&id);
        self.0.lock().unwrap().push((last, state(b, id), known));
        EnemyClass.enter_state(b, id, last);
    }
}

#[derive(Debug)]
struct Eager;

impl UnitClass for Eager {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn attribute_changed(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        attribute: Attribute,
        old: Fp,
    ) {
        b.unit(id).max_hp();
        EnemyClass.attribute_changed(b, id, attribute, old);
    }
}
