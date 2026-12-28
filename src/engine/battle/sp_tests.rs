//! The SP of a unit: SpController (cs 490560), DoApplyModifier 27C2708 and what makes such a modifier.
use super::buff_tests::{flagged, run_for};
use super::flag_tests::masked;
use super::modifier_tests::{brought, does};
use super::node_tests::{Act, act, clear_sp, give, new, run};
use super::skill_tests::{alone, fill, only, replaced, run_to, sp};
use super::talent_tests::{keyed, neighbours, passive};
use super::*;
use crate::engine::modifier::{Modifier, TargetType};
use crate::engine::{Arg, Flag, ObjectPtr, UnitEvent};
use crate::entity::Masks;
use crate::stage::SpSource;
use serde_json::{Value, json};
use std::sync::Mutex;

const SPOT: &str = "char_284_spot";

/// ModifySp on the owner of its buff with these fields, and what the shipped data have most for the others.
fn modify(fields: &[(&str, Value)]) -> Act {
    let own = json!({
        "_targetType": "BUFF_OWNER",
        "_modifyByRatio": false,
        "_modifyRatio": 0.0,
        "_modifyByRatioBasedOnCurSP": false,
        "_modifyBySpCost": false,
        "_dontCheckSpType": false,
        "_spMask": "ALL",
        "_forceFlag": false,
        "_dontShowSpUI": false,
        "_modifyValue": 0,
        "_spString": "sp",
        "_isMinis": false,
        "_customModifierKey": "",
    });
    let fields = fields.iter().cloned();
    fields.fold(act("ModifySp", own), |node, (field, value)| {
        node.but(field, value)
    })
}

/// Spot alone with 10 SP of 40, for a skill that costs 8.
fn with_ten() -> (BattleController, InstanceId) {
    let mut b = alone(SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    let own = &mut b.unit_mut(id).sp;
    (own.max, own.cost) = (40, 8);
    own.set(Fp::from(10));
    (b, id)
}

/// 31D69EC: `_dontShowSpUI` marks the modifier, for whoever hears of it.
#[test]
fn a_node_can_hide_the_sp_that_it_gives() {
    let (mut b, id) = with_ten();
    let all = brought(&mut b, id, &[UnitEvent::AppliedModifier]);
    for hides in [false, true] {
        let node = modify(&[("_modifyValue", json!(3)), ("_dontShowSpUI", json!(hides))]);
        assert!(run(&mut b, id, 0, &[node]));
        let Some(Arg::Modifier(own)) = all.lock().unwrap().pop() else {
            panic!("a modifier");
        };
        assert_eq!(own.has(Modifier::FORCE_NOT_TO_DISPLAY_SP), hides);
    }
}

/// 31D6898-AF8: which amount counts, that the entry of the board comes before it, and how each is rounded.
#[test]
fn a_node_changes_the_sp_by_the_first_amount_that_it_has() {
    let yes = || json!(true);
    let ratio = || ("_modifyByRatio", yes());
    let current = || ("_modifyByRatioBasedOnCurSP", yes());
    let cost = || ("_modifyBySpCost", yes());
    let minus = || ("_isMinis", yes());
    let three = || ("_modifyValue", json!(3));
    let half = || ("_modifyRatio", json!(0.5));
    for (fields, written, left) in [
        (vec![three()], None, 13),
        (vec![three()], Some(5.), 15),
        // Rounded down.
        (vec![three()], Some(5.9), 15),
        (vec![three()], Some(-0.5), 9),
        (vec![three(), minus()], None, 7),
        (vec![three(), ("_spString", json!(""))], Some(5.), 13),
        (vec![three(), half(), ratio()], None, 30),
        // To the next whole number, and from the middle to the even one.
        (vec![half(), ratio()], Some(0.0625), 12),
        (vec![half(), ratio()], Some(0.09), 14),
        (vec![ratio(), current(), cost()], Some(0.25), 20),
        (vec![current(), cost()], Some(0.25), 12),
        (vec![three(), cost()], Some(5.), 18),
        (vec![cost(), minus()], None, 2),
        (vec![three()], Some(100.), 40),
        (vec![three(), minus()], Some(100.), 0),
    ] {
        let (mut b, id) = with_ten();
        let mut node = modify(&fields);
        if let Some(written) = written {
            node = node.with("sp", written);
        }
        assert!(run(&mut b, id, 0, &[node]), "{fields:?} {written:?}");
        assert_eq!(
            b.unit(id).sp.value(),
            Fp::from(left),
            "{fields:?} {written:?}"
        );
    }
    // A share of the current SP has no amount of its own, and a modifier of nothing is cancelled.
    let (mut b, id) = with_ten();
    assert!(!run(&mut b, id, 0, &[modify(&[current(), half()])]));
    assert_eq!(b.unit(id).sp.value(), Fp::from(10));
}

/// 31D6854-7C. A unit without a skill has SpData.GetDefault 452B990: no kind and no room for any SP.
#[test]
fn a_node_means_only_who_gets_sp_in_a_way_of_its_mask() {
    for (mask, meets) in [
        ("NONE", false),
        ("INCREASE_WITH_TIME", true),
        ("ATTACK_OR_DAMAGE", false),
        ("ALL", true),
    ] {
        for any in [false, true] {
            let (mut b, id) = with_ten();
            let node = modify(&[
                ("_modifyValue", json!(1)),
                ("_spMask", json!(mask)),
                ("_dontCheckSpType", json!(any)),
            ]);
            assert_eq!(run(&mut b, id, 0, &[node]), meets || any, "{mask}");
            let left = 10 + i32::from(meets || any);
            assert_eq!(b.unit(id).sp.value(), Fp::from(left), "{mask}");
        }
    }
    let (mut b, ..) = neighbours();
    let enemy = b.enemies().next().unwrap().0;
    for any in [false, true] {
        let node = modify(&[("_modifyValue", json!(1)), ("_dontCheckSpType", json!(any))]);
        assert_eq!(run(&mut b, enemy, 0, &[node]), any);
        assert_eq!(b.unit(enemy).sp.value(), Fp::from(0));
    }
}

/// 27C2708-289C: SP_RECOVER_STOPPED keeps SP from coming but not from going, SP_MODIFY_STOPPED refuses either,
/// and neither counts for a forced one. The flag was refused, and what a skill costs passed by them all.
#[test]
fn two_flags_stop_the_modifiers_of_sp_that_are_not_forced() {
    let recover = Some(Flag::SpRecoverStopped);
    let modify = Some(Flag::SpModifyStopped);
    for (flag, change, force, applied, left) in [
        (None, 3, false, true, 13),
        (None, -3, false, true, 7),
        (recover, 3, false, true, 10),
        (recover, -3, false, true, 7),
        (recover, 3, true, true, 13),
        (modify, 3, false, false, 10),
        (modify, -3, false, false, 10),
        (modify, 3, true, true, 13),
        (modify, -3, true, true, 7),
        (modify, -30, true, true, 0),
    ] {
        let (mut b, id) = with_ten();
        if let Some(flag) = flag {
            b.add_buff(id, None, flagged("stop", flag)).unwrap();
        }
        let from = b.trace().unwrap().len();
        let mut own = Modifier::sp(Fp::from(change), None, ObjectPtr::new(&b, id));
        let case = (flag, change, force);
        assert_eq!(b.apply_modifier(id, &mut own, force), applied, "{case:?}");
        assert_eq!(b.unit(id).sp.value(), Fp::from(left), "{case:?}");
        assert_eq!(own.real_delta, Fp::from(left - 10), "{case:?}");
        let rows: Vec<_> = b.trace().unwrap()[from..].iter().collect();
        let cancels = rows.iter().filter(|r| {
            matches!(
                r.event,
                Event::Modify {
                    applied: 0,
                    reason: 0,
                    ..
                }
            )
        });
        assert_eq!(cancels.count(), usize::from(!applied), "{case:?}");
        assert_eq!(rows.len(), 1 + usize::from(left != 10), "{case:?}");
    }
    // 2A705EC: so a skill gives back its cost, which could not be paid.
    let (mut b, id) = with_ten();
    let own = b.character(id).skill.as_ref().unwrap().config.cost;
    b.unit_mut(id).sp.max = 99;
    let stop = flagged("stop", Flag::SpModifyStopped);
    b.add_buff(id, None, stop).unwrap();
    b.refund_skill(id);
    assert_eq!(b.unit(id).sp.value(), Fp::from(10 + own));
    // What is no modifier only asks for the first one (27C6484, 27C684C).
    for (flag, points) in [(recover, 0), (modify, 1)] {
        let (mut b, id) = with_ten();
        b.add_buff(id, None, flagged("stop", flag.unwrap()))
            .unwrap();
        run_for(&mut b, 30);
        assert_eq!(b.unit(id).sp.value(), Fp::from(10 + points));
        b.unit_mut(id).sp.kinds = SpSource::Hit as i32;
        b.gain_sp(id, SpSource::Attack);
        b.gain_sp(id, SpSource::Hit);
        assert_eq!(b.unit(id).sp.value(), Fp::from(10 + 2 * points));
    }
}

/// 31D6A78: an entry of the board comes before the field of the node.
#[test]
fn the_board_can_force_a_node() {
    for (own, written, left) in [
        (false, None, 10),
        (true, None, 11),
        (true, Some(0.), 10),
        (false, Some(1.), 11),
    ] {
        let (mut b, id) = with_ten();
        b.add_buff(id, None, flagged("stop", Flag::SpModifyStopped))
            .unwrap();
        let mut node = modify(&[("_modifyValue", json!(1)), ("_forceFlag", json!(own))]);
        if let Some(written) = written {
            node = node.with("force_flag", written);
        }
        assert_eq!(run(&mut b, id, 0, &[node]), left == 11);
        assert_eq!(b.unit(id).sp.value(), Fp::from(left), "{own} {written:?}");
    }
    // ClearCharacterSp 3330F30 has only the field. Its period starts again all the same.
    for (force, left) in [(false, 10), (true, 0)] {
        let (mut b, id) = with_ten();
        b.add_buff(id, None, flagged("stop", Flag::SpModifyStopped))
            .unwrap();
        run_for(&mut b, 15);
        let node = clear_sp().but("_forceFlag", json!(force));
        assert!(run(&mut b, id, 0, &[node]));
        assert_eq!(b.unit(id).sp.value(), Fp::from(left));
        run_for(&mut b, 28);
        assert_eq!(b.unit(id).sp.value(), Fp::from(left));
        run_for(&mut b, 3);
        assert_eq!(b.unit(id).sp.value(), Fp::from(left + 1));
    }
}

/// 31D6A40, 31D6A54.
#[test]
fn a_node_gives_its_modifier_two_keys() {
    for (asked, found) in [("own", 1), ("written", 1), ("other", 0)] {
        let (mut b, id) = with_ten();
        let marks = vec![
            act("CheckModifierContainsKey", json!({ "_customKey": asked })),
            give("BUFF_OWNER", new("found", BuffEvent::TakeDamage, vec![])),
        ];
        let event = BuffEvent::BeforeApplyingModifier;
        b.put(id, None, passive("asks", event, marks));
        let node = modify(&[
            ("_modifyValue", json!(1)),
            ("_customModifierKey", json!("own")),
        ]);
        let node = node.says("modifier_custom_key", "written");
        assert!(run(&mut b, id, 0, &[node]));
        assert_eq!(keyed(&b, id, "found").len(), found, "{asked}");
    }
}

/// 2A5227C and 3330F0C: a payment and a node that clears the SP are modifiers of the operator for itself, of
/// which it hears at every step. Only the first two were raised, with nothing in them.
#[test]
fn an_operator_hears_of_every_step_of_its_own_payment() {
    use BuffEvent::*;
    for clears in [false, true] {
        let mut b = alone(SPOT, &[], |_| {});
        run_to(&mut b, 40);
        let id = only(&b);
        fill(&mut b, id);
        let cost = b.unit(id).sp.max;
        let log = Arc::new(Mutex::new(Vec::new()));
        for event in [
            BeforeApplyingModifier,
            ApplyingModifier,
            AppliedModifier,
            OutputModifier,
            TakeDamage,
            BeforeTargetApplyModifier,
        ] {
            let log = Arc::clone(&log);
            does(&mut b, id, event, move |b, snapshot| {
                let own = &snapshot.modifier;
                assert_eq!(own.target_type(), TargetType::Sp);
                assert_eq!(own.final_delta(), Fp::from(-cost));
                assert_eq!((own.source(b), own.is_damage()), (Some(id), false));
                log.lock().unwrap().push(event as u32);
            });
        }
        match clears {
            true => assert!(run(&mut b, id, 0, &[clear_sp()])),
            false => assert!(b.use_skill(id)),
        }
        assert_eq!(*log.lock().unwrap(), [5, 8, 6, 61, 7]);
        assert_eq!(sp(&b, id), 0);
        // One that has nothing to change is cancelled from the start.
        log.lock().unwrap().clear();
        assert!(run(&mut b, id, 0, &[clear_sp()]));
        assert!(log.lock().unwrap().is_empty());
    }
}

/// A skill that is cast by itself does not ask whether its payment goes through (2A62D64). One that replaces an
/// attack does: without it the attack goes on (2A6F070, 2A6FDA0).
#[test]
fn a_cast_without_a_payment_is_free_but_no_attack_is_replaced() {
    let mut b = alone(SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    fill(&mut b, id);
    let full = sp(&b, id);
    b.add_buff(id, None, flagged("stop", Flag::SpModifyStopped))
        .unwrap();
    assert!(b.use_skill(id));
    let ability = b.unit(id).combat.strike.unwrap();
    assert!(b.part(id, ability.0).cast.active);
    assert_eq!(sp(&b, id), full);
    let paid = |b: &BattleController| {
        let mut rows = b.trace().unwrap().iter();
        rows.any(|r| matches!(r.event, Event::Sp { uid, before, after } if uid == b.instance_uid(id) && after < before))
    };
    assert!(!paid(&b));

    for stopped in [false, true] {
        let mut b = replaced(1502);
        let id = b
            .operators()
            .find(|&(id, _)| b.instance_uid(id) == 607)
            .unwrap()
            .0;
        assert_eq!(sp(&b, id), 5 << 32);
        if stopped {
            b.add_buff(id, None, flagged("stop", Flag::SpModifyStopped))
                .unwrap();
        }
        let (ability, target) = b.hook_attack(id, id);
        assert_eq!(ability == b.unit(id).parts[0], stopped);
        assert_eq!(target, id);
        assert_eq!(b.unit(id).replacement.is_none(), stopped);
        assert_eq!(b.unit(id).has(Flag::SpRecoverStopped), !stopped);
        assert_eq!(sp(&b, id), if stopped { 5 << 32 } else { 0 });
    }
}

/// 2A56300, 2A53A68: while a skill affects its operator it is one more modifier with SP_RECOVER_STOPPED, which
/// comes and goes once and which an immunity hides. It was a switch of its own, that no buff heard of.
#[test]
fn the_skill_gives_the_flag_that_stops_its_sp() {
    let mut b = alone(SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    fill(&mut b, id);
    let heard = Arc::new(Mutex::new(0));
    let hears = Arc::clone(&heard);
    does(&mut b, id, BuffEvent::AbnormalFlagDirty, move |_, _| {
        *hears.lock().unwrap() += 1
    });
    assert!(b.use_skill(id));
    assert!(b.unit(id).has(Flag::SpRecoverStopped));
    run_for(&mut b, 60);
    assert_eq!((sp(&b, id), *heard.lock().unwrap()), (0, 1));

    let mut left = b.clone();
    left.finish_me(id, Reason::Withdraw);
    assert_eq!(*heard.lock().unwrap(), 2);

    *heard.lock().unwrap() = 1;
    let mut immune = b.clone();
    let immunes = Flag::SpRecoverStopped.bit();
    let masks = Masks {
        immunes,
        ..Masks::default()
    };
    immune.put(id, None, masked("immune", masks));
    run_for(&mut immune, 60);
    assert_eq!(sp(&immune, id), 2 << 32);

    *heard.lock().unwrap() = 1;
    let ability = b.unit(id).combat.strike.unwrap();
    while b.affecting(&b.unit(id).parts[ability.0]) {
        assert_eq!(*heard.lock().unwrap(), 1);
        run_for(&mut b, 1);
    }
    assert_eq!(*heard.lock().unwrap(), 2);
    run_for(&mut b, 60);
    assert_eq!((sp(&b, id) >> 32, *heard.lock().unwrap()), (2, 2));
}
