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

// 27C67AC stops the clock only at exact capacity; 99E98D4 allows a smaller shortfall at cast time.
#[test]
fn a_cast_can_be_ready_while_natural_sp_still_accrues() {
    let (mut b, id) = charged();
    let mut config = b.skill(id).config;
    config.cost = 10;
    config.charges = 1;
    config.kinds = 1;
    b.update_sp_data(id, config, false);
    let half = b.unit(id).sp_period() / Fp::from(2);
    for (short, ready) in [(0, true), (42_949, true), (42_950, false), (42_951, false)] {
        let mut b = b.clone();
        b.set_sp(id, Fp::from(10) - Fp::from_raw(short));
        b.unit_mut(id).sp.restart();
        assert_eq!(b.skill_available(id), ready, "{short}");
        b.recover_sp(id, half);
        b.set_sp(id, Fp::from(9));
        b.recover_sp(id, half);
        assert_eq!(
            b.unit(id).sp.value(),
            Fp::from(if short == 0 { 9 } else { 10 })
        );
    }
}

// 27C61E8 reuses elapsed time on a full update; a cost-only update leaves the clock alone.
#[test]
fn updating_cost_alone_preserves_the_old_rate_and_sources() {
    let (mut b, id) = charged();
    let mut row = b.skill(id).config;
    row.kinds = 1;
    b.update_sp_data(id, row, false);
    b.set_sp(id, Fp::from(4));
    b.unit_mut(id).sp.restart();
    let quarter = b.unit(id).sp_period() / Fp::from(4);
    b.recover_sp(id, quarter);
    row.cost = 8;
    row.kinds = 3;
    row.increments[1] = Fp::from(2);
    for cost_only in [true, false] {
        let mut b = b.clone();
        b.unit_mut(id)
            .overwrite(crate::engine::Attribute::SpRecovery, Fp::from(2));
        b.update_sp_data(id, row, cost_only);
        assert_eq!(b.unit(id).sp.max, 8);
        b.recover_sp(id, quarter);
        assert_eq!(
            b.unit(id).sp.value(),
            Fp::from(if cost_only { 4 } else { 5 })
        );
        b.gain_sp(id, SpSource::Attack);
        assert_eq!(
            b.unit(id).sp.value(),
            Fp::from(if cost_only { 4 } else { 7 })
        );
    }
}

// 2A72778 and 2A65A90 carry distinct bits through the cost write itself.
#[test]
fn a_cost_cast_publishes_the_flags_of_its_own_class() {
    use super::modifier_tests::{Log, does};
    use crate::stage::prefab::registered_tests::skill_part;
    let (b, id) = charged();
    for (name, flags) in [
        ("skchr_catap2_1", 0x40000),
        ("skchr_catap2_2", 2 | 64 | 0x20000),
    ] {
        let mut b = b.clone();
        let s = b.skill_mut(id);
        s.class = skill_part(name, &[]).class;
        Arc::make_mut(&mut s.board).put("cost", Value::Number(2.));
        s.class.clone().init(&mut b, id);
        Arc::make_mut(&mut b.skill_mut(id).board).put("cost", Value::Number(0.));
        let log = Log::default();
        let seen = log.clone();
        does(&mut b, id, BuffEvent::AppliedModifier, move |_, s| {
            if s.modifier.target_type() == crate::engine::TargetType::Cost {
                seen.say(s.modifier.flags.to_string());
            }
        });
        let before = b.game().unwrap().cost();
        assert!(b.cast_skill(id, false));
        assert_eq!(b.game().unwrap().cost(), before - 2);
        assert_eq!(log.take(), flags.to_string());
    }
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
