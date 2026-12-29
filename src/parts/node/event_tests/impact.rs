use super::*;
use crate::engine::{CancelReason, context::AttackInfo};
use crate::entity::{DamageType, Element};

#[test]
fn dirctr_reads_the_break_type_before_phatm2_sees_recovery() {
    let early = node(
        "enemy_dirctr_t[aura2]",
        "FilterEPBreakRecoveryType",
        "_recoveryType",
    );
    let live = node(
        "phatm2_t_2[global]",
        "IsTargetInEPBreakRecovery",
        "_elementType",
    );
    let (mut b, id, _, mut s) = owner();
    b.unit_mut(id).ep.element = Some(Element::Sanity);
    assert!(b.run_actions(&early, None, BUFF, &mut s));
    assert!(!b.run_actions(&live, None, BUFF, &mut s));
    b.unit_mut(id).ep.recovering = true;
    assert!(b.run_actions(&live, None, BUFF, &mut s));
    b.unit_mut(id).ep.element = Some(Element::Fire);
    assert!(!b.run_actions(&live, None, BUFF, &mut s));
    assert!(!b.run_actions(&early, None, BUFF, &mut s));
    let mut raw = row("enemy_dirctr_t[aura2]", "FilterEPBreakRecoveryType");
    raw["_readTypeFromBb"] = json!(true);
    raw["_bbKey"] = json!("kind");
    let early = load(json!([raw])).unwrap();
    let h = b.boards.insert(Blackboard::default());
    for (name, want) in [
        ("fiRe", true),
        ("3", true),
        ("NONE", false),
        ("invalid", false),
    ] {
        b.write(Some(&h), "kind", V::String(name.into()));
        assert_eq!(b.run_actions(&early, Some(&h), BUFF, &mut s), want);
    }
}

#[test]
fn lin_skips_the_dice_on_ignore_sp_even_with_an_uncancelled_hit() {
    let mut list = template("lin_t_2")["eventToActions"]["ON_TAKE_DAMAGE"].clone();
    list.as_array_mut().unwrap().pop();
    let list = load(list).unwrap();
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "prob", V::Number(1.));
    s.modifier = Modifier::hp(Fp::from(-1), ObjectPtr::new(&b, id));
    let mut expected = b.clone();
    s.modifier.ignore_for_sp = true;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    s.modifier.ignore_for_sp = false;
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    expected.dice(1.);
    assert_eq!(b.random_imp().next(), expected.random_imp().next());
}

#[test]
fn saga_preserves_shared_bits_and_checks_live_target_hp() {
    let share = node("saga_t_1", "SetSharedFlag", "_sharedFlagIndex");
    let hp = node("saga_t_1", "FilterByTargetHp", "_condType");
    let (mut b, _, id, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let p = ObjectPtr::new(&b, id);
    s.modifier = Modifier::hp(Fp::from(-10), p);
    s.modifier.flags = Modifier::IS_CONTINUOUS;
    for _ in 0..2 {
        assert!(b.run_actions(&share, None, BUFF, &mut s));
        assert_eq!(
            s.modifier.flags,
            Modifier::IS_CONTINUOUS | Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME
        );
    }
    for (value, pass) in [(0, true), (1, false)] {
        b.unit_mut(id).hp = Fp::from(value);
        assert_eq!(b.run_actions(&hp, Some(&h), BUFF, &mut s), pass);
    }
    b.write(Some(&h), "hp", V::Number(1.));
    assert!(b.run_actions(&hp, Some(&h), BUFF, &mut s));
    let mut raw = row("saga_t_1", "SetSharedFlag");
    raw["_sharedFlagIndex"] = json!("DAMAGE_CAN_HURT_SLEEPING_ENTITY");
    let other = load(json!([raw])).unwrap();
    s.modifier = Modifier::hp(Fp::from(-10), p);
    assert!(b.run_actions(&other, None, BUFF, &mut s));
    assert_eq!(s.modifier.flags, Modifier::DAMAGE_CAN_HURT_SLEEPING_ENTITY);
}

#[test]
fn hbisc2_recalculates_but_cjdoor_scales_the_absolute_real_delta() {
    let heal = node("hbisc2_tr", "AssignDamageValueToBlackboard", "_damageType");
    let delta = node(
        "enemy_cjdoor_connect",
        "AssignDamageValueToBlackboard",
        "_owner",
    );
    let (mut b, id, other, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let h = Some(&h);
    b.write(h, "scale", V::Number(0.5));
    let info = AttackInfo::new(Fp::from(100), DamageType::Pure, Fp::from(1));
    s.modifier = Modifier::damage(
        Fp::from(100),
        &info,
        Some(ObjectPtr::new(&b, id)),
        ObjectPtr::new(&b, other),
    );
    s.modifier.real_delta = Fp::from(-20);
    let before = b.unit(id).hp;
    assert!(b.run_actions(&heal, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("value"), Some(50.));
    assert_eq!(b.unit(id).hp, before);
    assert!(b.run_actions(&delta, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("value"), Some(10.));
    b.write(h, "scale", V::Number(0.));
    assert!(!b.run_actions(&heal, h, BUFF, &mut s));
    b.write(h, "scale", V::Number(1.));
    assert!(s.modifier.cancel(CancelReason::Interrupt));
    assert!(!b.run_actions(&delta, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("value"), Some(10.));
}

#[test]
fn weak_block_and_doom_use_different_clocks() {
    let fixed = node(
        "act54side_common[weak_block_handler]",
        "AssignPlayTimeToBB",
        "_clock",
    );
    let frame = node("dctwch_try_cast_doom", "AssignPlayTimeToBB", "_clock");
    let user = node("dctwch_doom_countdown", "AssignPlayTimeToBB", "_clock");
    let (mut b, _, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    for _ in 0..2 {
        for list in [&fixed, &frame, &user] {
            assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
        }
        let bb = b.board(Some(&h));
        assert_eq!(bb.number("cur_time"), Some(b.fixed_play_time().as_float()));
        assert_eq!(
            bb.number("started_at"),
            Some(b.user_fixed_play_time().0.as_float())
        );
        assert_eq!(bb.int("requested_frame"), Some(b.fixed_frame_cnt() as i32));
        b.on_tick(|_, _| {});
    }
}

#[test]
fn weak_block_filters_cancelled_values_but_muwiz_can_read_zero() {
    let name = "AssignModifierValueIntoBlackboard";
    let filter = node(
        "act54side_common[weak_block_handler]",
        name,
        "_blackboardKey",
    );
    let read = node("enemy_muwiz_t[shield]", name, "_filterModifierCancelled");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let h = Some(&h);
    s.modifier = Modifier::hp(Fp::from(-40), ObjectPtr::new(&b, id));
    s.modifier.real_delta = Fp::from(-10);
    assert!(b.run_actions(&filter, h, BUFF, &mut s));
    s.modifier.set_value(Fp::from(0));
    assert!(!b.run_actions(&filter, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("cur_damage_value"), Some(40));
    assert!(b.run_actions(&read, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("value"), Some(0.));
    s.modifier.set_value(Fp::from(8));
    assert!(s.modifier.cancel(CancelReason::Interrupt));
    assert!(!b.run_actions(&filter, h, BUFF, &mut s));
    assert!(!b.run_actions(&read, h, crate::engine::action::FROM_ABILITY, &mut s));
    assert_eq!(b.board(h).int("cur_damage_value"), Some(40));
}

#[test]
fn phatm2_and_resistance_distinguish_element_from_direction() {
    let typed = node(
        "phatm2_s_3[sanity]",
        "FilterElementDamageModifer",
        "_epType",
    );
    let any = load(json!([row("element_resistance", "IsElementDamage")])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let p = ObjectPtr::new(&b, id);
    for kind in [Element::Fire, Element::Sanity] {
        s.modifier = Modifier::element_damage(Fp::from(0), kind, None, p);
        assert!(b.run_actions(&any, None, BUFF, &mut s));
        assert_eq!(
            b.run_actions(&typed, None, BUFF, &mut s),
            kind == Element::Sanity
        );
    }
    s.modifier = Modifier::element_heal(Fp::from(1), None, p);
    assert!(!b.run_actions(&any, None, BUFF, &mut s));
    assert!(!b.run_actions(&typed, None, BUFF, &mut s));
}
