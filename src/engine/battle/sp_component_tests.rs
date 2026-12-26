use super::node_tests::{act, run};
use super::skill_component_tests::charged;
use super::*;
use crate::engine::{Blackboard, BlackboardValue as Value};
use crate::entity::Recovery;
use crate::stage::{SpData, SpSource};
use serde_json::json;

#[test]
fn initial_capacity_and_all_four_sources() {
    let row = SpData {
        sp_type: 2,
        max_charge_time: 2,
        cost: 8,
        initial: 14,
        increment: 3.,
    };
    let mut board = Blackboard::default();
    for (i, n) in [(0, 2.), (2, 4.)] {
        board.put(Recovery::KEYS[i], Value::Number(n));
    }
    let data = Recovery::from_data(&row, &board, false);
    assert_eq!(data.kinds, 7);
    assert_eq!(data.increments, [2, 3, 4, 1].map(Fp::from));
    board.put(Recovery::KEYS[3], Value::Number(9.));
    assert_eq!(Recovery::from_data(&row, &board, false).kinds, 15);
    let (mut b, id) = charged();
    b.unit_mut(id).start_sp(&data);
    assert_eq!(b.unit(id).sp.value(), Fp::from(14));
    let mut changed = data;
    changed.cost = 3;
    changed.kinds = 8;
    b.update_sp_data(id, changed, true);
    assert_eq!(b.unit(id).sp.kinds, 7);
    assert_eq!(b.unit(id).sp.value(), Fp::from(14));
    b.update_sp_data(id, changed, false);
    assert_eq!(b.unit(id).sp.max, 6);
    assert_eq!(b.unit(id).sp.increment(SpSource::Attack), None);
    assert_eq!(b.unit(id).sp.value(), Fp::from(14));
}

#[test]
fn cost_node_ceil_no_clamp_and_duration_type_not_inferred() {
    let (mut b, id) = charged();
    let mut config = b.skill(id).config;
    config.cost = 5;
    b.update_sp_data(id, config, true);
    let change=act("ModifySpData",json!({"_targetType":"BUFF_OWNER","_spCostString":"direct","_updateSpCostViaMaxRatioKey":"ratio","_assignOldValueKey":"old","_updateSkillSpCostMin":true,"_onlyUpdateSpCost":true})).with("ratio",0.5).with("direct",7.);
    assert!(run(&mut b, id, 0, &[change]));
    assert_eq!((b.unit(id).sp.max, b.skill(id).state.minimum), (3, 3));
    assert_eq!(b.unit(id).sp.value(), Fp::from(40));
    let check = act(
        "CheckTargetSkillDurationType",
        json!({"_targetType":"BUFF_OWNER","_checkTypes":["AMMO"]}),
    );
    assert!(!run(&mut b, id, 0, std::slice::from_ref(&check)));
    b.skill_mut(id).duration_type = 1;
    assert!(run(&mut b, id, 0, &[check]));
}
