//! What a buff does with the time of an update: its triggers come before its end.
use super::BattleController;
use super::buff_tests::{buff, flagged, run_for};
use super::event_tests::{costs, pays};
use super::node_tests::{cost, finish_buff, learn, with};
use super::talent_tests::{edited_neighbours, neighbours, passive};
use crate::engine::{
    Arg, Blackboard, BlackboardValue, Buff, BuffEvent, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId,
    Listener, UnitEvent,
};
use crate::entity::{AbilityBuff, Attribute, LifeType, Operation, Trigger};
use crate::trace::Event;
use std::sync::Arc;

use BuffEvent::{
    BuffDisable, BuffEnable, BuffFinish, BuffLateEnable, BuffStart, BuffTrigger,
    OtherBuffLateEnable, OtherBuffStart,
};

fn steps(count: i32) -> Fp {
    FIXED_DELTA_TIME_FP * Fp::from(count)
}

const EACH_THIRD: fn() -> Trigger = || Trigger {
    count: -1,
    interval: steps(3),
    first: Fp::from(-1),
    waits: true,
};

fn triggering(trigger: Trigger) -> AbilityBuff {
    let mut buff = pays("own", &[(BuffTrigger, 1), (BuffFinish, 2)]);
    buff.edit().trigger = Some(trigger);
    buff
}

fn paid(b: &mut BattleController, updates: u32) -> Vec<(u32, i32)> {
    let mut paid = Vec::new();
    for update in 1..=updates {
        let costs = costs(b, |b| run_for(b, 1));
        paid.extend(costs.into_iter().map(|cost| (update, cost)));
    }
    paid
}

fn updates(base: &(BattleController, InstanceId, InstanceId), given: &AbilityBuff) -> Vec<u32> {
    let (mut b, _, rangers) = base.clone();
    b.put(rangers, None, given.clone());
    let paid = paid(&mut b, 10).into_iter();
    let triggers = paid.map(|(update, cost)| {
        assert_eq!(cost, 1);
        update
    });
    triggers.collect()
}
