//! Chapter 12 and appendix C.1 of P5_BATTLE_FRAMEWORK.md: the values of the attributes, who changes them and
//! what follows a change.
use super::buff_group_tests::{looks, object};
use super::buff_service_tests::alone;
use super::buff_tests::{buff, run_for};
use super::event_tests::{costs, pays};
use super::node_tests::{Act, act, run};
use super::skill_tests::{alone as unhindered, only};
use super::talent_tests::neighbours;
use super::{BattleController, Reason};
use crate::engine::{BuffEvent, BuffId, FIXED_DELTA_TIME_FP, Fp, InstanceId};
use crate::entity::{AbilityBuff, Attribute, Operation, OverrideType};
use Attribute::{Atk, BlockCnt, Def, DefPenetrate, MassLevel, MaxHp, ResPenetrate, RespawnTime};
use Operation::{Addition, FinalAddition, FinalScaler, Multiplier};
use serde_json::json;

/// A buff of no group that changes these.
fn changes(key: &str, changes: &[(Attribute, Operation, f32)]) -> AbilityBuff {
    alone(key).like(buff(key, changes))
}

fn get(b: &BattleController, id: InstanceId, attribute: Attribute) -> Fp {
    b.unit(id).get(attribute)
}

/// D8 and 26FFE48: a modified value stays in the range of its data, which has no lower end for a range that
/// extends, and 1 as the upper one of a share of penetration. `clamp` (entity/unit.rs) kept the first from
/// falling below zero and let the others above 1.
#[test]
fn a_modified_value_stays_in_the_range_of_its_data() {
    let (b, _, rangers) = neighbours();
    let ends = |number: usize| match number {
        0 => (Fp::from(1), None),
        3 | 31 | 32 => (Fp::from(0), Some(100)),
        6 => (Fp::from_raw(429_496_736), None),
        7 => (Fp::from(20), None),
        15 | 23 | 24 => (Fp::from(-5000), None),
        17..=19 | 33 | 34 | 36 => (Fp::from(0), Some(1)),
        20 => (Fp::from(-2), Some(2)),
        26 => (Fp::from_raw(4_294_967), Some(1000)),
        28 => (Fp::from(0), Some(1000)),
        _ => (Fp::from(0), None),
    };
    for row in crate::entity::ATTRIBUTES {
        let own = row.attribute;
        let (low, high) = ends(own as usize);
        let high = high.map_or(Fp::from(5000), Fp::from);
        for (value, end) in [(-5000., low), (5000., high)] {
            let mut b = b.clone();
            let changes = changes(
                "own",
                &[(own, Multiplier, -1.), (own, FinalAddition, value)],
            );
            b.put(rangers, None, changes);
            assert_eq!(get(&b, rangers, own), end, "{own:?} {value}");
        }
    }
    for (own, value, kept) in [
        (Attribute::RangeForwardExtend, -1., -1),
        (DefPenetrate, 1.5, 1),
        (ResPenetrate, 1.5, 1),
    ] {
        let mut b = b.clone();
        b.put(rangers, None, changes("own", &[(own, Addition, value)]));
        assert_eq!(get(&b, rangers, own), Fp::from(kept), "{own:?}");
    }
}

/// 27404A8-670: a change that fetches takes what its source has at that moment, and turns a factor into an
/// addition. It does not follow the source, only a new stack reads it again, and without the source it
/// counts for nothing. `changes` (parts/buff.rs) refused it.
#[test]
fn a_buff_adds_a_share_of_what_its_source_has() {
    let (base, source, target) = neighbours();
    let fetching = |operation, value: f32| {
        let mut own = changes("own", &[(Def, operation, value)]);
        own.edit().changes[0].fetches = true;
        own
    };
    // With 20 of the source, on 10 that something else doubles.
    let after = |operation, value: f32| {
        let mut b = base.clone();
        b.unit_mut(source).overwrite(Def, Fp::from(20));
        b.unit_mut(target).overwrite(Def, Fp::from(10));
        b.put(target, None, changes("double", &[(Def, Multiplier, 1.)]));
        b.put(target, Some(source), fetching(operation, value));
        get(&b, target, Def).as_float()
    };
    assert_eq!(after(Addition, 0.5), 61.);
    assert_eq!(after(Multiplier, 0.5), 40.);
    assert_eq!(after(FinalAddition, 0.5), 40.5);
    assert_eq!(after(FinalScaler, 0.5), 30.);
    assert_eq!(after(FinalScaler, -0.25), 35.);

    let mut b = base.clone();
    let own = |b: &BattleController| get(b, target, Def);
    let plain = own(&b);
    let stacking = stacking(fetching(Multiplier, 1.));
    b.unit_mut(source).overwrite(Def, Fp::from(20));
    b.put(target, Some(source), stacking.clone());
    assert_eq!(own(&b), plain + Fp::from(20));
    b.unit_mut(source).overwrite(Def, Fp::from(30));
    run_for(&mut b, 1);
    assert_eq!(own(&b), plain + Fp::from(20));
    b.put(target, Some(source), stacking.clone());
    assert_eq!(own(&b), plain + Fp::from(60));
    // One without a source.
    b.put(target, None, fetching(Multiplier, 1.));
    assert_eq!(own(&b), plain + Fp::from(60));
}

/// Takes any number of others into its stack.
fn stacking(mut own: AbilityBuff) -> AbilityBuff {
    let data = own.edit();
    data.alone = false;
    data.limits.kind = OverrideType::Stack;
    data.limits.most = -1;
    own
}

/// 2740510 with the own unit as the source, while its attack is dirty: that counts what of the new stack is
/// loaded by then. A value from before the reload gave 850.
#[test]
fn a_reload_reads_its_own_unit_between_two_changes() {
    let (mut b, _, rangers) = neighbours();
    let mut own = changes("own", &[(Atk, Addition, 10.), (Atk, Multiplier, 1.)]);
    own.edit().changes[1].fetches = true;
    let own = stacking(own);
    b.unit_mut(rangers).overwrite(Atk, Fp::from(100));
    let uid = b.put(rangers, Some(rangers), own.clone());
    assert_eq!(get(&b, rangers, Atk), Fp::from(100 + 10 + 100));
    // The new buff reads it before it goes into the stack.
    b.put(rangers, Some(rangers), own);
    assert_eq!(get(&b, rangers, Atk), Fp::from(100 + 20 + 2 * 210));
    b.unit_mut(rangers).overwrite(Atk, Fp::from(200));
    let first = BuffId {
        target: rangers,
        uid,
    };
    b.unstack_buff(first, 1, false, true);
    assert_eq!(get(&b, rangers, Atk), Fp::from(200 + 10 + (200 + 10)));
}

/// 27404F0-6F8: a change whose source is gone leaves the mask as the stack grows, so nothing marks its
/// attribute. One that was read keeps its value, and only one that was dirty loses what the buff added.
#[test]
fn a_change_without_its_source_leaves_the_attribute_as_it_is() {
    for (dirty, expected) in [(false, 50 + 30), (true, 50)] {
        let (mut b, shield, rangers) = neighbours();
        let mut own = changes("own", &[(Def, Multiplier, 1.)]);
        own.edit().changes[0].fetches = true;
        let own = stacking(own);
        b.unit_mut(shield).overwrite(Def, Fp::from(30));
        b.unit_mut(rangers).overwrite(Def, Fp::from(50));
        b.put(rangers, Some(shield), own.clone());
        assert_eq!(get(&b, rangers, Def), Fp::from(80));
        b.finish_me(shield, Reason::Withdraw);
        if dirty {
            b.unit_mut(rangers).overwrite(Def, Fp::from(50));
        }
        b.put(rangers, None, own);
        assert_eq!(get(&b, rangers, Def), Fp::from(expected), "{dirty}");
    }
}

fn range(attribute: &str, ends: Option<(&str, &str)>) -> Act {
    let (min, max) = ends.unwrap_or_default();
    let fields = json!({
        "_targetType": "BUFF_OWNER",
        "_attributeType": attribute,
        "_doClear": ends.is_none(),
        "_minValueKey": min,
        "_maxValueKey": max,
        "_refresh": true,
    });
    act("ModifyAttributeDataRangeOverride", fields)
}

/// 26FCC70 and 26FCE20: the end that a node does not give is that of the data and not of the node before.
/// One without any changes nothing.
#[test]
fn a_node_replaces_the_range_of_an_attribute() {
    let (mut b, _, rangers) = neighbours();
    let own = b.put(rangers, None, alone("own"));
    b.unit_mut(rangers).overwrite(Def, Fp::from(50));
    let mut after = |node: Act| {
        assert!(run(&mut b, rangers, own, &[node]));
        get(&b, rangers, Def)
    };
    let most = range("DEF", Some(("", "most"))).with("most", 60.);
    assert_eq!(after(most), Fp::from(50));
    let least = range("DEF", Some(("least", ""))).with("least", 75.);
    assert_eq!(after(least), Fp::from(75));
    assert_eq!(after(range("DEF", Some(("", "")))), Fp::from(75));
    assert_eq!(after(range("DEF", Some(("absent", "")))), Fp::from(75));
    let both = range("DEF", Some(("own", "own"))).with("own", 7.);
    assert_eq!(after(both), Fp::from(7));
    assert_eq!(after(range("DEF", None)), Fp::from(50));
}

/// What the change of the block count finds in the mass level of Rangers, which `act` changes as well: the
/// number that was read last, and what it is.
fn looked(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<i32> {
    looked_at(b, |b, own| look(b, own, MassLevel), act)
}

fn look(b: &mut BattleController, own: BuffId, attribute: Attribute) {
    let last = b.unit(own.target).attributes.cached(attribute);
    b.modify_cost(None, last.as_int());
    let now = get(b, own.target, attribute);
    b.modify_cost(None, now.as_int());
    assert_eq!(b.unit(own.target).attributes.cached(attribute), now);
}

fn looked_at(
    b: &mut BattleController,
    look: fn(&mut BattleController, BuffId),
    act: impl FnOnce(&mut BattleController),
) -> Vec<i32> {
    let rangers = b.operators().nth(1).unwrap().0;
    let looks = looks("looks", BuffEvent::BlockCntChange, look);
    let looks = b.bring(rangers, None, looks).unwrap();
    let seen = costs(b, act);
    b.remove_buff(looks);
    seen
}

fn heavier() -> AbilityBuff {
    let both = [(BlockCnt, Addition, 1.), (MassLevel, Addition, 10.)];
    stacking(changes("own", &both))
}

/// 26FD71C-7A0: a new buff is in every set before the first attribute is marked, and each is marked in its
/// turn. So what follows the first one still finds the old value of the second, but the new one if nobody had
/// read that since it became dirty. If each were computed as it is marked, both would give 3.
#[test]
fn what_follows_the_first_attribute_of_a_new_buff_reads_a_later_one() {
    let (mut b, _, rangers) = neighbours();
    get(&b, rangers, MassLevel);
    b.unit_mut(rangers).overwrite(MassLevel, Fp::from(3));
    let mut clean = b.clone();
    assert_eq!(get(&clean, rangers, MassLevel), Fp::from(3));
    let act = |b: &mut BattleController| {
        b.put(rangers, None, heavier());
    };
    assert_eq!(looked(&mut clean, act), [3, 3]);
    assert_eq!(get(&clean, rangers, MassLevel), Fp::from(13));
    let before = b.unit(rangers).attributes.cached(MassLevel).as_int();
    assert_ne!(before, 3);
    assert_eq!(looked(&mut b, act), [before, 13]);
}

/// 2700FF4-1080: a change of the stack marks all of them first, and each hears of the value that was read
/// last. So the first one that reads a later one changes what that hears. If each were computed at once, the
/// last value would be 23 before the reading. The second pair is that of the new buff, which goes at once
/// (26FF128-58). `retouch` (engine/battle/buff.rs) let the later ones wait, which gave 13 in the first.
#[test]
fn a_new_stack_marks_every_attribute_before_anything_follows() {
    let (mut b, _, rangers) = neighbours();
    b.unit_mut(rangers).overwrite(MassLevel, Fp::from(3));
    b.put(rangers, None, heavier());
    assert_eq!(get(&b, rangers, MassLevel), Fp::from(13));
    let act = |b: &mut BattleController| {
        b.put(rangers, None, heavier());
    };
    assert_eq!(looked(&mut b, act), [13, 23, 23, 23]);
}

/// 274070C and 274A1BC: each load of the modifiers of a buff ends with a reading of nine attributes of its
/// source, before the buff counts there. So what follows the first change of a buff that a unit gives itself
/// finds the old value of a later one, but the new one if someone else gives it. Without the reading a dirty
/// one was new in both, and the stack gave [23, 13].
#[test]
fn cached_damage_uses_the_last_load_of_each_buff() {
    let (mut b, source, target) = neighbours();
    let hit = super::node_tests::shipped_act("aosta_t_1", "ApplyCacheAtkDamageFromBuff")
        .but("_damageType", json!("PURE"))
        .with("atk_scale", 1.);
    b.unit_mut(source).overwrite(Atk, Fp::from(100));
    let first = stacking(changes("first", &[(Def, Addition, 1.)]));
    let uid = b.put(target, Some(source), first.clone());
    b.unit_mut(source).overwrite(Atk, Fp::from(180));
    let other = b.put(target, Some(source), alone("second"));
    let mut fork = b.clone();
    fork.put(target, Some(source), first);
    for (b, key, delta) in [(&mut b, uid, 100), (&mut fork, uid, 180)] {
        let hp = b.unit(target).hp;
        assert!(run(b, target, key, std::slice::from_ref(&hit)));
        assert_eq!(hp - b.unit(target).hp, Fp::from(delta));
    }
    let hp = b.unit(target).hp;
    assert!(run(&mut b, target, other, &[hit]));
    assert_eq!(hp - b.unit(target).hp, Fp::from(180));
}

#[test]
fn recovery_replaces_the_whole_formula_once() {
    let (mut b, _, id) = neighbours();
    let rate = Attribute::HpRecovery;
    let uid = b.put(
        id,
        None,
        changes(
            "recover",
            &[
                (rate, Addition, 3.),
                (rate, Multiplier, 1.),
                (rate, FinalAddition, 9.),
                (rate, FinalScaler, 2.),
            ],
        ),
    );
    let set = super::node_tests::shipped_act("atk_to_hp_recovery", "AtkToHpRecovery")
        .with("atk_to_hp_recovery_ratio", 0.5);
    b.unit_mut(id).overwrite(Atk, Fp::from(100));
    let before = b.clone();
    assert!(run(&mut b, id, uid, &[set.clone(), set]));
    assert_eq!(
        b.unit(id).buffs.terms(uid, rate),
        Some(&crate::entity::Terms {
            addition: Fp::from(50),
            ..Default::default()
        })
    );
    assert_eq!(
        before.unit(id).buffs.terms(uid, rate).unwrap().multiplier,
        Fp::from(1)
    );
    let expected = get(&b, id, BlockCnt).as_int() + 3;
    let seen = looked_at(
        &mut b,
        |b, f| look(b, f, BlockCnt),
        |b| {
            for _ in 0..2 {
                b.update_terms(BuffId { target: id, uid }, BlockCnt, |t| {
                    t.addition = Fp::from(1);
                    t.final_addition = Fp::from(2);
                });
            }
        },
    );
    // 2B6A6F4: limit_blockees already read the new count before the event.
    assert_eq!(seen, [expected, expected]);
}

#[test]
fn a_buff_reads_nine_attributes_of_its_source_as_it_loads() {
    let look = |b: &mut BattleController, own| look(b, own, RespawnTime);
    let both = [(BlockCnt, Addition, 1.), (RespawnTime, Addition, 10.)];
    let own = stacking(changes("own", &both));
    let (mut b, shield, rangers) = neighbours();
    let last = get(&b, rangers, RespawnTime).as_int();
    b.unit_mut(rangers).overwrite(RespawnTime, Fp::from(3));
    for (source, seen) in [(rangers, [3, 3]), (shield, [last, 13])] {
        let mut b = b.clone();
        let put = |b: &mut BattleController| b.put(rangers, Some(source), own.clone());
        let mut uid = 0;
        assert_eq!(looked_at(&mut b, look, |b| uid = put(b)), seen);
        put(&mut b);
        assert_eq!(get(&b, rangers, RespawnTime), Fp::from(23));
        b.unit_mut(rangers).overwrite(RespawnTime, Fp::from(3));
        let first = BuffId {
            target: rangers,
            uid,
        };
        let loses = |b: &mut BattleController| b.unstack_buff(first, 1, false, true);
        let last = if source == rangers { 13 } else { 23 };
        assert_eq!(looked_at(&mut b, look, loses), [last, 13]);
    }
}

/// 27402C4, 27422C0-D4 and 26FF1A0: what a node has given a buff is gone with the next load, and nobody marks
/// that attribute, neither then nor as the buff ends. So a value that was read stays until something else
/// marks it, and one that was dirty comes without the buff. As `enemy_shushu_support`, with a stack of which
/// one counts.
#[test]
fn what_a_node_has_changed_is_lost_unnoticed_at_the_next_load() {
    for (dirty, seen) in [(false, 160), (true, 100)] {
        let (mut b, _, rangers) = neighbours();
        let mut own = stacking(alone("own"));
        (own.edit().limits.most, own.edit().limits.valid) = (20, 1);
        b.unit_mut(rangers).overwrite(Atk, Fp::from(100));
        let uid = b.put(rangers, None, own.clone());
        b.put(rangers, None, own);
        let fields = json!({
            "_attributeType": "ATK",
            "_formulaType": "ADDITION",
            "_value": 60.,
            "_useBlackboard": false,
        });
        let write = act("UpdateBuffAttributeModifier", fields);
        assert!(run(&mut b, rangers, uid, &[write]));
        if !dirty {
            assert_eq!(get(&b, rangers, Atk), Fp::from(160));
        }
        let own = BuffId {
            target: rangers,
            uid,
        };
        b.unstack_buff(own, 1, false, true);
        assert_eq!(b.unit(rangers).buffs.stack(uid, false), Some(1));
        b.unstack_buff(own, 1, false, true);
        run_for(&mut b, 2);
        assert!(!b.unit(rangers).buffs.has(uid));
        assert_eq!(get(&b, rangers, Atk), Fp::from(seen), "{dirty}");
        b.put(rangers, None, changes("next", &[(Atk, Addition, 5.)]));
        assert_eq!(get(&b, rangers, Atk), Fp::from(105));
    }
}

/// 26FCC34-50: one that is marked again without a reading in between hears of the same old value. The HP
/// keep their share of the 500 that were there last. A value for each mark gave 438.
#[test]
fn a_second_mark_still_hears_of_the_value_that_was_read() {
    let (mut b, _, rangers) = neighbours();
    let unit = b.unit_mut(rangers);
    unit.overwrite(MaxHp, Fp::from(500));
    assert_eq!(unit.max_hp(), Fp::from(500));
    unit.hp = Fp::from(250);
    unit.overwrite(MaxHp, Fp::from(1000));
    unit.overwrite(MaxHp, Fp::from(800));
    b.put(rangers, None, changes("own", &[(MaxHp, Addition, 600.)]));
    let unit = b.unit(rangers);
    assert_eq!((unit.hp, unit.max_hp()), (Fp::from(700), Fp::from(1400)));
}

/// 26FCDEC and 26FCE9C: only with `_refresh` does the node read the new value at once, which decides what a
/// later buff leaves of it for the time before its turn. A value at once gave 7 in both.
#[test]
fn a_new_range_is_read_at_once_only_on_request() {
    for (refresh, seen) in [(true, [7, 7]), (false, [3, 13])] {
        let (mut b, _, rangers) = neighbours();
        b.unit_mut(rangers).overwrite(MassLevel, Fp::from(3));
        assert_eq!(get(&b, rangers, MassLevel), Fp::from(3));
        let own = b.put(rangers, None, alone("own"));
        let node = range("MASS_LEVEL", Some(("least", ""))).with("least", 7.);
        let node = node.but("_refresh", json!(refresh));
        assert!(run(&mut b, rangers, own, &[node]));
        let act = |b: &mut BattleController| {
            b.put(rangers, None, heavier());
        };
        assert_eq!(looked(&mut b, act), seen, "{refresh}");
    }
}

fn overwrite(attribute: &str) -> Act {
    let fields = json!({
        "_targetType": "BUFF_OWNER",
        "_attributeType": attribute,
        "_valueKey": "raw",
    });
    act("UpdateAttributeRawData", fields)
}

/// 321B050 and 26FCA94, as enemy_duskls_revive_listener does it: the HP follow each raw maximum at once, and
/// the unit hears of each once, of one that was there already too. Without an entry the value is 1 (321B154).
#[test]
fn a_node_overwrites_the_raw_value_of_an_attribute() {
    let (mut b, _, rangers) = neighbours();
    let own = b.put(rangers, None, alone("own"));
    b.unit_mut(rangers).overwrite(MaxHp, Fp::from(5000));
    b.unit_mut(rangers).hp = get(&b, rangers, MaxHp);
    // 27BDA20: it hears of every write that leaves it with all its HP.
    b.put(rangers, None, pays("hears", &[(BuffEvent::OwnerHpFull, 1)]));
    for (raw, hp) in [
        (Some(5), 5),
        (Some(5000), 5000),
        (Some(5000), 5000),
        (None, 1),
    ] {
        let mut node = overwrite("MAX_HP");
        if let Some(raw) = raw {
            node = node.with("raw", raw as f32);
        }
        let told = costs(&mut b, |b| assert!(run(b, rangers, own, &[node])));
        assert_eq!((told, b.unit(rangers).hp), (vec![1], Fp::from(hp)));
    }
    // What modifies it comes on top.
    b.put(rangers, None, changes("adds", &[(MaxHp, Addition, 600.)]));
    let node = overwrite("MAX_HP").with("raw", 1400.);
    assert!(run(&mut b, rangers, own, &[node]));
    assert_eq!(b.unit(rangers).hp, Fp::from(2000));
    let nobody = overwrite("MAX_HP").but("_targetType", json!("MAINBUFF_SOURCE"));
    assert!(!run(&mut b, rangers, own, &[nobody]));
}

/// 26FCB5C-68.
#[test]
fn a_new_raw_value_is_read_at_once_only_on_request() {
    for (refresh, seen) in [(true, 7), (false, 3)] {
        let (mut b, _, rangers) = neighbours();
        b.unit_mut(rangers).overwrite(MassLevel, Fp::from(3));
        assert_eq!(get(&b, rangers, MassLevel), Fp::from(3));
        b.overwrite_raw(rangers, MassLevel, Fp::from(7), refresh);
        let last = b.unit(rangers).attributes.cached(MassLevel);
        assert_eq!(last, Fp::from(seen), "{refresh}");
        assert_eq!(get(&b, rangers, MassLevel), Fp::from(7));
    }
}

/// 27C3ADC-B10 and 27C6624: a change of the rate at which SP come keeps the time that has passed since the
/// last one. No buff could change it.
#[test]
fn sp_come_at_the_new_rate_with_the_time_that_has_passed() {
    let mut b = unhindered("char_284_spot", &[], |_| {});
    let id = only(&b);
    let sp = |b: &mut BattleController| b.unit(id).sp.value();
    b.unit_mut(id).sp.set(Fp::from(0));
    while sp(&mut b) != Fp::from(1) {
        run_for(&mut b, 1);
    }
    // A third of a second, then twice as fast.
    run_for(&mut b, 10);
    let faster = [(Attribute::SpRecoverRatio, Multiplier, 1.)];
    b.put(id, None, changes("own", &faster));
    let mut updates = 0;
    while sp(&mut b) == Fp::from(1) {
        run_for(&mut b, 1);
        updates += 1;
    }
    let left = Fp::from_float(0.5) - FIXED_DELTA_TIME_FP * Fp::from(10);
    assert_eq!(updates, (left / FIXED_DELTA_TIME_FP).round().as_int());
}

/// 274CAA0-B10: EXTEND puts the entries of the next buff over those of the first one, if that one asks for
/// it. `limits` (parts/buff.rs) refused it.
#[test]
fn one_that_is_extended_can_take_the_entries_of_the_next() {
    for assigns in [false, true] {
        let (mut b, _, rangers) = neighbours();
        let given = |own: f32| {
            let mut new = alone("own").lasts(5.);
            let data = new.edit();
            data.alone = false;
            data.limits.kind = OverrideType::Extend;
            data.assigns = assigns;
            data.board = [(
                "own".to_owned(),
                crate::engine::BlackboardValue::Number(own),
            )]
            .into_iter()
            .collect();
            new
        };
        let first = b.put(rangers, Some(rangers), given(1.));
        let last = get(&b, rangers, RespawnTime);
        b.unit_mut(rangers).overwrite(RespawnTime, Fp::from(3));
        assert_eq!(b.put(rangers, None, given(2.)), 0);
        // 274CAC0: it reads its source again.
        let read = b.unit(rangers).attributes.cached(RespawnTime);
        assert_eq!(read, if assigns { Fp::from(3) } else { last });
        assert_eq!(object(&b, rangers, first).uid, first);
        let board = b.board(b.unit(rangers).buffs.board(first));
        let expected = if assigns { 2. } else { 1. };
        assert_eq!(board.number("own"), Some(expected));
    }
}
