//! Discriminating values from the T10 review; use the actual registry, graph and callbacks.
use super::ability_tests::SPOT;
use super::skill_tests::{alone, alone_on, fill, only, run_to};
use super::*;
use crate::engine::{Blackboard, BlackboardValue as Value, Flag, InstanceId};
use crate::entity::{Character, RebornData, Recovery, Registrant, Replaced, TalentClass};
use crate::stage::{SpData, SpSource};
use std::sync::Arc;

fn charged() -> (BattleController, InstanceId) {
    let mut b = alone(SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    fill(&mut b, id);
    (b, id)
}

#[test]
fn t10_j24_assignment_reaches_the_skill_and_its_own_ability() {
    for (name, cost, kind, scale) in [
        (SPOT, 40, 1, None),
        ("char_381_bubble", 45, 1, None),
        ("char_201_moeshd", 30, 1, None),
        ("char_226_hmau", 6, 4, Some(("heal_scale", 1.))),
        ("char_210_stward", 5, 2, Some(("atk_scale", 1.5))),
    ] {
        let tile = if kind == 2 { (4, 3) } else { (2, 2) };
        let b = alone_on(name, tile, &[], |_| {});
        let id = only(&b);
        assert_eq!(
            (b.skill(id).config.cost, b.unit(id).sp.kinds),
            (cost, kind),
            "{name}"
        );
        let a = b.main_skill(id);
        assert_eq!(b.ability(&a).attached, scale.is_none(), "{name}");
        if let Some((key, value)) = scale {
            assert_eq!(
                b.board(Some(&b.ability(&a).board))
                    .number(key)
                    .unwrap_or(1.),
                value,
                "{name}"
            );
        }
    }
}

#[test]
fn t10_j26_initial_capacity_and_all_four_sources() {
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
fn t10_j10_j13_minimum_precedes_free_and_global_counters_are_distinct() {
    let (mut b, id) = charged();
    b.skill_mut(id).state.free = true;
    b.skill_mut(id).state.minimum = 41;
    assert!(!b.enough(id));
    b.skill_mut(id).state.minimum = 40;
    b.skill_mut(id).state.maximum = 1;
    assert!(b.op_trig_skill(id, false, false));
    run_to(&mut b, 70);
    assert_eq!((b.skill(id).state.count, b.skill_count(id)), (1, 1));
    assert!(b.used_up(id));
    assert_eq!(b.unit(id).sp.value(), Fp::from(40));
    b.skill_mut(id).state.count = 0;
    assert!(!b.used_up(id));
    Arc::make_mut(&mut b.skill_mut(id).fields).global = true;
    assert!(b.used_up(id));
}

#[test]
fn t10_j18_replacement_is_owned_by_the_registrant_not_the_ability() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    let a = b.main_skill(id);
    b.register_replacement(
        id,
        Replaced {
            by: Registrant::Talent(1),
            ability: a.clone(),
            trigger: None,
            cancel_on_miss: false,
        },
    );
    assert!(!b.cancel_replacement(id, Registrant::Skill));
    assert!(b.ability(&a).attached);
    assert!(b.cancel_replacement(id, Registrant::Talent(1)));
    assert!(!b.ability(&a).attached);
}

use super::node_tests::{act, run};
use crate::parts::{SKILL_BEHAVIOURS, SKILLS, find};
use serde_json::{Value as Json, json};

type Reader<T> = fn(&mut dyn crate::read::Fields) -> crate::read::Result<T>;
fn component<T>(table: &[(&str, Reader<T>)], name: &str, data: Json) -> T {
    let log = crate::read::Log::default();
    let mut row = crate::read::Field::root(&log, std::path::Path::new("component"), &data)
        .object()
        .unwrap();
    let value = find(table, name).unwrap()(&mut row).unwrap();
    row.close();
    let errors = log.failures();
    assert!(errors.is_empty(), "{errors:?}");
    value
}

#[test]
fn t10_j11_j13_automatic_request_and_recheck_after_begin_are_separate() {
    let (mut b, id) = charged();
    assert!(!b.use_auto_skill_to_target(id, None));
    assert!(b.skill(id).state.pending.is_none());
    let chant = component(
        SKILL_BEHAVIOURS,
        "ChantBeforeSkill",
        json!({"_suspendableWhenMainChant":true}),
    );
    let s = b.skill_mut(id);
    s.behaviours.push((chant, Default::default()));
    Arc::make_mut(&mut s.board).put("chant_duration", Value::Number(0.2));
    assert!(b.op_trig_skill(id, false, false));
    assert!(b.skill(id).state.chanting);
    let mut other = b.clone();
    b.unit_mut(id).sp.set(Fp::from(39));
    run_to(&mut b, 50);
    run_to(&mut other, 50);
    assert_eq!(
        (b.skill(id).state.count, other.skill(id).state.count),
        (0, 1)
    );
    assert_eq!(b.unit(id).sp.value(), Fp::from(39));
    assert_ne!(b.character(id).state(), Character::SKILL);
}

#[test]
fn t10_j14_force_progress_never_sends_overload_synchronously() {
    let (mut b, id) = charged();
    Arc::make_mut(&mut b.skill_mut(id).fields).overload = true;
    assert!(b.op_trig_skill(id, false, false));
    run_to(&mut b, 65);
    assert!(b.force_overload(id));
    assert!(!b.skill(id).state.overloaded);
    b.tick_skill(id, Fp::from_raw(1));
    assert!(b.skill(id).state.overloaded);
    assert!(!b.force_overload(id));
}

#[test]
fn t10_j16_j27_cost_node_ceil_no_clamp_and_duration_type_not_inferred() {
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

#[test]
fn t10_j17_addition_pays_then_attaches_without_replacing_the_attack() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    run_to(&mut b, 40);
    fill(&mut b, id);
    let class = component(SKILLS, "NextAtkAdditionSkill", json!({}));
    b.skill_mut(id).class = class;
    let old = b.channel(id, crate::engine::ability::Channel::Attack);
    assert!(b.cast_skill(id, false));
    assert_eq!(b.channel(id, crate::engine::ability::Channel::Attack), old);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    assert!(b.ability(&b.main_skill(id)).attached);
}

#[test]
fn t10_j6_j7_reassign_invalidates_and_reactivates_only_valid_components() {
    let (mut b, id) = charged();
    grant(&mut b, id, false);
    grant(&mut b, id, true);
    let mut rows: Vec<_> = b
        .unit(id)
        .talents
        .iter()
        .map(|t| Some(t.spec.clone()))
        .collect();
    let last = rows.len() - 1;
    let old = rows[last].take();
    b.assign_talents(id, false, Some(&rows));
    assert!(!b.unit(id).talents[last].owner);
    assert!(!b.try_reborn(id, true));
    rows[last] = old;
    b.assign_talents(id, false, Some(&rows));
    assert!(b.unit(id).talents[last].owner);
    assert!(b.try_reborn(id, true));
}

#[test]
fn t10_j8_family_gate_precedes_guaranteed_attachment_and_detaches_after_attack() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    let a = b.main_skill(id);
    let kind = crate::engine::ability::Channel::Attack;
    let attack = b.channel(id, kind).unwrap();
    let key = b.unit(id).combat.strike.unwrap();
    let index = b.unit(id).talents.len();
    let mut spec = super::ability_component_tests::talent(key, None, false);
    Arc::make_mut(&mut spec.data.board).put("p", Value::Number(1.));
    b.unit_mut(id)
        .talents
        .push(crate::entity::TalentInstance::new(spec));
    for (mask, attached) in [(0, false), (31, true)] {
        let class = component(
            crate::parts::TALENTS,
            "ProbAdditionNextAtkTalent",
            json!({"_familyMask":mask,"_probKey":"p"}),
        );
        assert!(class.before(&mut b, id, index, kind, &attack));
        assert_eq!(b.ability(&a).attached, attached);
        class.after(
            &mut b,
            id,
            index,
            kind,
            &attack,
            crate::entity::FinishReason::Normal,
        );
        assert!(!b.ability(&a).attached);
    }
}

#[test]
fn t10_j19_multi_appear_can_be_armed_again_but_ordinary_cannot() {
    for (name, multiple) in [("AppearSkill", false), ("MultiAppearSkill", true)] {
        let (mut b, id) = charged();
        let class = component(SKILLS, name, json!({"_castOnLocate":true}));
        b.skill_mut(id).class = class.clone();
        class.born(&mut b, id);
        assert!(!b.skill(id).state.appeared);
        class.locate(&mut b, id);
        assert!(b.skill(id).state.appeared);
        assert!(!b.skill_available(id));
        let arm = act(
            "SetMultiAppearSkillPendingToCast",
            json!({"_targetType":"BUFF_OWNER"}),
        );
        assert!(run(&mut b, id, 0, &[arm]));
        assert_eq!(b.skill_available(id), multiple);
    }
}

#[test]
fn t10_j20_suspend_gate_checks_the_current_cast_number() {
    let (mut b, id) = charged();
    let class = component(
        SKILLS,
        "CastSkillWithSuspendable",
        json!({"_suspendableLimitedTimes":1,"_discardableInDoze":false,"_checkFinishedBuffWhenStopAffect":true,"_keepSkillStateWhenStunned":false}),
    );
    b.skill_mut(id).class = class.clone();
    assert!(b.op_trig_skill(id, false, false));
    run_to(&mut b, 65);
    assert!(class.discardable(&b, id));
    b.skill_mut(id).state.count = 2;
    assert!(!class.discardable(&b, id));
    b.skill_mut(id).state.count = 1;
    assert!(b.op_trig_skill(id, false, false));
    assert!(!b.skill_affecting(id));
}

#[test]
fn t10_j21_cost_cast_charges_both_resources_and_shared_bits_are_not_interchangeable() {
    let (mut b, id) = charged();
    let before = b.game().unwrap().cost();
    assert!(before >= 2);
    b.skill_mut(id).class = component(SKILLS, "CastSkillWithCost", json!({}));
    Arc::make_mut(&mut b.skill_mut(id).board).put("cost", Value::Number(2.));
    assert!(b.cast_skill(id, false));
    assert_eq!(b.game().unwrap().cost(), before - 2);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    for (flags, expected) in [(0x40000, false), (2 | 64 | 0x20000, true)] {
        let mut snapshot = b.snapshot();
        snapshot.modifier.flags = flags;
        let check = act(
            "CheckIfDamageHasSharedFlags",
            json!({"_sharedFlags":"IS_RETRIGGER_SKILL_USING","_isUnset":false}),
        );
        assert_eq!(
            super::node_tests::run_as(&mut b, &[check], crate::engine::action::BUFF, &mut snapshot),
            expected
        );
    }
}

#[derive(Debug)]
struct Grant(bool);
impl TalentClass for Grant {
    fn attached(&self, b: &BattleController, id: InstanceId, i: usize) -> bool {
        b.unit(id).talents[i].owner
    }
    fn grant(
        &self,
        b: &BattleController,
        id: InstanceId,
        i: usize,
        manual: bool,
    ) -> Option<RebornData> {
        (manual == self.0 && b.unit(id).talents[i].uses < 1).then(|| RebornData {
            duration: Fp::from(1),
            ratio: Fp::from_float(0.5),
            recharge: Fp::from(1),
            ..Default::default()
        })
    }
}
fn grant(b: &mut BattleController, id: InstanceId, manual: bool) {
    let mut spec =
        super::ability_component_tests::talent(crate::entity::ComponentKey(0), None, false);
    spec.class = Arc::new(Grant(manual));
    spec.ability = None;
    let i = b.unit(id).talents.len();
    b.unit_mut(id)
        .talents
        .push(crate::entity::TalentInstance::new(spec));
    b.mount_talent(id, i, true);
}
#[test]
fn t10_j23_v1_v2_v4_zero_is_not_a_departure_and_completion_is_strict() {
    let (mut b, id) = charged();
    grant(&mut b, id, false);
    grant(&mut b, id, true);
    assert_eq!(b.unit(id).rebirth.count, 0);
    b.suicide(id, false, false);
    assert_eq!(b.character(id).state(), Character::REBORN);
    assert!(b.unit(id).has(Flag::Invincible));
    assert_eq!(b.unit(id).rebirth.count, 1);
    assert!(b.try_reborn(id, true));
    assert!(!b.try_reborn(id, true));
    assert_eq!(b.unit(id).rebirth.count, 2);
    b.tick_reborn(id, Fp::from(1));
    assert!(b.is_reborning(id));
    b.tick_reborn(id, Fp::from_raw(1));
    assert!(!b.is_reborning(id));
    assert_eq!(b.unit(id).hp, b.unit(id).max_hp() * Fp::from_float(0.5));
    assert!(!b.unit(id).has(Flag::Invincible));
    b.suicide(id, false, false);
    assert!(!b.unfinished(id));
}
#[test]
fn t10_v5_skip_reborn_is_not_force_or_no_source() {
    for no_source in [false, true] {
        let (mut b, id) = charged();
        grant(&mut b, id, false);
        b.suicide(id, no_source, true);
        assert_eq!(b.unit(id).rebirth.count, 0);
        assert!(!b.unfinished(id));
    }
}
