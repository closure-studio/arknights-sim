//! Chapter 12 and appendix C.2 of P5_BATTLE_FRAMEWORK.md: the flags of a unit, what keeps them away and what
//! resists them.
use super::BattleController;
use super::buff_group_tests::object;
use super::buff_service_tests::alone;
use super::buff_tests::{crowd, flagged, run_for};
use super::event_tests::{costs, heard, pays};
use super::lifecycle::Reason;
use super::modifier_tests::brought;
use super::node_tests::{act, run};
use super::side_tests::advance_until;
use super::talent_tests::neighbours;
use crate::engine::{
    Arg, BuffEvent, EnemyState, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, UnitEvent,
};
use crate::entity::{AbilityBuff, Attribute, Character, FLAGS, Flags, Masks, Provider, Spared};
use crate::stage::map::MotionMode;
use serde_json::json;
use std::sync::Arc;

fn bits(flags: &[Flag]) -> u64 {
    flags.iter().fold(0, |all, flag| all | flag.bit())
}

pub(super) fn gives(key: &str, flags: &[Flag]) -> AbilityBuff {
    let mut own = alone(key);
    own.edit().masks.flags = bits(flags);
    own
}

pub(super) fn masked(key: &str, masks: Masks) -> AbilityBuff {
    let mut own = alone(key);
    own.edit().masks = masks;
    own
}

const SLEEPING: u64 = 1;
const SHELTERING: u64 = 1 << 1;
const NIGHTMARE: u64 = 1 << 3;

fn updates(b: &BattleController, id: InstanceId, given: AbilityBuff) -> u32 {
    let mut b = b.clone();
    let time = FIXED_DELTA_TIME_FP * Fp::from(10);
    let mut given = given.lasts(1.);
    given.edit().lifetime = time;
    let own = b.put(id, None, given);
    let mut updates = 0;
    while !b.unit(id).buffs.is_finished(own) {
        run_for(&mut b, 1);
        updates += 1;
    }
    updates
}
