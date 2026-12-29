//! What the nodes ask of the buffs of a unit and do to them, each by its own filters. Loading refused every
//! node here as a missing part, and none of these services was there.
use super::BattleController;
use super::buff_tests::{buff, flagged, run_for, struck, stunning};
use super::event_tests::{costs, pays};
use super::node_tests::{Act, act, cost, derive, finish_buff, new, refused, run, run_as, with};
use super::talent_tests::{keyed, neighbours, passive, uids};
use crate::engine::action::BUFF;
use crate::engine::context::Snapshot;
use crate::engine::{BlackboardValue, BuffEvent, BuffId, FIXED_DELTA_TIME_FP, Fp, InstanceId};
use crate::entity::{
    AbilityBuff, Attribute, DamageType, Flag, Limits, Operation, OverrideType, Trigger,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// No unit in these tests.
const NOBODY: &str = "PROJECTILE_SOURCE";
/// Rangers, as [`run`] has it.
const OWN: &str = "BUFF_OWNER";

#[test]
fn a_shown_buff_is_a_weak_reference_independent_of_countdown() {
    let (mut b, source, id) = neighbours();
    let uid = b.put(source, None, alone("shown"));
    let shown = BuffId {
        target: source,
        uid,
    };
    b.set_sp_showed_buff(id, None, Some(true));
    assert!(!b.has_sp_showed_buff(id));
    b.set_sp_showed_buff(id, Some(shown), None);
    assert!(b.unit(id).sp_countdown && b.has_sp_showed_buff(id));
    let copy = b.clone();
    assert!(b.end_buff(source, uid));
    assert!(b.has_sp_showed_buff(id));
    run_for(&mut b, 2);
    assert!(!b.has_sp_showed_buff(id));
    assert!(copy.has_sp_showed_buff(id));
}

/// 2741A34-AB0: a buff that ends itself as it stops acting (25) does not hear of its end (111) again. Its guard
/// went with the nodes of 111 before, which came twice.
#[test]
fn a_buff_hears_of_its_end_only_once() {
    let (mut b, _, id) = neighbours();
    let own = with(
        buff("own", &[]),
        &[
            (BuffEvent::BuffBeforeFinish, vec![cost(1)]),
            (BuffEvent::BuffDisable, vec![finish_buff()]),
        ],
    );
    let uid = b.put(id, None, own);
    assert_eq!(costs(&mut b, |b| assert!(b.end_buff(id, uid))), [1]);
    assert!(keyed(&b, id, "own").is_empty());
}

fn finish(target: &str, key: &str) -> Act {
    let fields = json!({
        "_targetType": target,
        "_buffKey": key,
        "_loadFromBlackboard": false,
        "_finishHostBuff": false,
        "_decCntIfStack": false,
        "_decCnt": 1,
        "_decCntKey": null,
        "_updateOverrideMap": true,
        "_excludeThisBuff": false,
        "_checkBuffSource": false,
        "_sourceType": "BUFF_SOURCE",
        "_alsoClearNullSource": false,
    });
    act("FinishBuffsById", fields)
}

/// A buff without a group.
pub(super) fn alone(key: &str) -> AbilityBuff {
    pays(key, &[])
}

/// A buff that takes any number of others into its stack.
pub(super) fn stacking(key: &str) -> AbilityBuff {
    let mut own = alone(key);
    let data = own.edit();
    data.alone = false;
    data.limits = Limits {
        kind: OverrideType::Stack,
        most: -1,
        valid: -1,
    };
    own
}

struct Scene {
    b: BattleController,
    rangers: InstanceId,
    /// Buffs of Rangers with the key "own": from Croissant, from Rangers and from none.
    own: [u32; 3],
}

fn scene() -> Scene {
    let (mut b, croissant, rangers) = neighbours();
    let own = [Some(croissant), Some(rangers), None];
    let own = own.map(|source| b.put(rangers, source, alone("own")));
    b.put(rangers, Some(rangers), alone("other"));
    Scene { b, rangers, own }
}

/// 31AFA40, 274EAF8 and 274F294: FinishBuffsById ends every buff with its key, or those of one source.
#[test]
fn a_node_ends_the_buffs_with_a_key() {
    let left = |node: Act| {
        let Scene {
            mut b,
            rangers,
            own,
        } = scene();
        // The node runs as the second buff, whose source is Rangers.
        assert!(run(&mut b, rangers, own[1], &[node]));
        let left = keyed(&b, rangers, "own");
        let other = keyed(&b, rangers, "other").len();
        (own.map(|uid| left.contains(&uid)), other)
    };
    let own = || finish(OWN, "own");
    let by_source = || own().but("_checkBuffSource", true.into());
    let from_board = || own().but("_loadFromBlackboard", true.into());
    for (node, expected) in [
        (own(), ([false; 3], 1)),
        (finish(OWN, "OWN"), ([true; 3], 1)),
        (finish(OWN, ""), ([true; 3], 1)),
        (finish(NOBODY, "own"), ([true; 3], 1)),
        (
            own().but("_excludeThisBuff", true.into()),
            ([false, true, false], 1),
        ),
        (by_source(), ([true, false, true], 1)),
        // 274F4D4.
        (
            by_source().but("_alsoClearNullSource", true.into()),
            ([true, false, false], 1),
        ),
        // Without a source it does nothing (31AFC98), and without a key it takes all of the source (274F518).
        (
            by_source().but("_sourceType", NOBODY.into()),
            ([true; 3], 1),
        ),
        (
            by_source().but("_buffKey", "".into()),
            ([true, false, true], 0),
        ),
        // 31AFB24: the entry of the board comes first, if there is one.
        (from_board(), ([false; 3], 1)),
        (from_board().says("buff_key", "other"), ([true; 3], 0)),
        (own().says("buff_key", "other"), ([false; 3], 1)),
    ] {
        assert_eq!(left(node.clone()), expected, "{node:?}");
    }
    // 31AFA40: requesting the host of an ordinary operator does not clear the operator.
    let Scene {
        mut b,
        rangers,
        own: uids,
    } = scene();
    assert!(!run(
        &mut b,
        rangers,
        uids[1],
        &[own().but("_finishHostBuff", true.into())]
    ));
    assert_eq!(keyed(&b, rangers, "own"), uids);
}

/// 2750AC4 and 31AFCD4: with `_decCntIfStack` each only loses so many of its stack.
#[test]
fn a_node_takes_from_the_stack_of_a_buff() {
    let left = |node: Act| {
        let (mut b, _, rangers) = neighbours();
        let first = b.put(rangers, None, stacking("own"));
        (0..4).for_each(|_| assert_eq!(b.put(rangers, None, stacking("own")), 0));
        assert!(run(&mut b, rangers, first, &[node]));
        let lasts = !b.unit(rangers).buffs.is_finished(first);
        lasts.then(|| b.unit(rangers).buffs.stack(first, false).unwrap())
    };
    let one = || finish(OWN, "own").but("_decCntIfStack", true.into());
    let counted = || one().but("_decCntKey", "cnt".into());
    for (node, expected) in [
        (one(), Some(4)),
        (one().but("_decCnt", 3.into()), Some(2)),
        (one().but("_decCnt", 5.into()), None),
        (counted(), Some(4)),
        (counted().with("cnt", 2.9), Some(3)),
        (counted().with("cnt", 0.), Some(5)),
        (one().but("_excludeThisBuff", true.into()), Some(5)),
    ] {
        assert_eq!(left(node.clone()), expected, "{node:?}");
    }
}

/// `_updateOverrideMap` counts only for a stack (27B8144, 27B8168): without it the next one of the group waits
/// for the finish of the one that has ended (274DBE8).
#[test]
fn a_node_can_leave_the_group_of_a_buff_for_later() {
    let acts = |stacks: bool, updates: bool| {
        let (mut b, _, rangers) = neighbours();
        let own = |key: &str| {
            let mut own = alone(key);
            (own.edit().alone, own.edit().named) = (false, Some("group".into()));
            own
        };
        let first = b.put(rangers, None, own("own"));
        let next = b.put(rangers, None, own("next"));
        let node = finish(OWN, "own")
            .but("_decCntIfStack", stacks.into())
            .but("_updateOverrideMap", updates.into());
        assert!(run(&mut b, rangers, first, &[node]));
        let at_once = b.unit(rangers).buffs.acts(next);
        b.finish_buffs(rangers);
        (at_once, b.unit(rangers).buffs.acts(next))
    };
    assert_eq!(acts(true, true), (true, true));
    assert_eq!(acts(true, false), (false, true));
    assert_eq!(acts(false, false), (true, true));
}

/// 31AF734 and 274EEBC: the first one with the key can have ended already, and only `_checkBuffFinished`
/// looks for another one then.
#[test]
fn a_node_ends_the_first_buff_with_a_key() {
    let one = |target: &str, key: &str, skips: bool| {
        let fields = json!({
            "_targetType": target,
            "_buffKey": key,
            "_loadFromBlackboard": false,
            "_checkBuffFinished": skips,
        });
        act("FinishOneBuffById", fields)
    };
    let left = |ended: usize, node: Act| {
        let Scene {
            mut b,
            rangers,
            own,
        } = scene();
        own[..ended].iter().for_each(|&uid| {
            b.end_buff(rangers, uid);
        });
        let succeeds = run(&mut b, rangers, own[1], &[node]);
        (succeeds, keyed(&b, rangers, "own").len())
    };
    assert_eq!(left(0, one(OWN, "own", false)), (true, 2));
    assert_eq!(left(1, one(OWN, "own", false)), (true, 2));
    assert_eq!(left(1, one(OWN, "own", true)), (true, 1));
    assert_eq!(left(0, one(OWN, "", true)), (true, 3));
    assert_eq!(left(0, one(NOBODY, "own", true)), (false, 3));
}

/// 31B0950: without a source it does nothing, unless it `_alsoClearWhenSourceIsNull`, and then it takes those
/// without a source.
#[test]
fn a_node_ends_the_buffs_of_a_source() {
    let left = |source: &str, orphans: bool, without: bool| {
        let fields = json!({
            "_targetType": OWN,
            "_buffKey": "own",
            "_sourceType": source,
            "_alsoClearNullSource": orphans,
            "_alsoClearWhenSourceIsNull": without,
            "_useSourceHost": false,
        });
        let node = act("FinishBuffsByIdByBuffSource", fields);
        let Scene {
            mut b,
            rangers,
            own,
        } = scene();
        // 31B0950: a missing host is a null source, including for the orphan gate.
        let host = node.clone().but("_useSourceHost", true.into());
        let mut other = b.clone();
        assert!(run(&mut other, rangers, own[0], &[host]));
        assert_eq!(
            keyed(&other, rangers, "own").len(),
            if without { 2 } else { 3 }
        );
        assert!(run(&mut b, rangers, own[0], &[node]));
        let left = keyed(&b, rangers, "own");
        own.map(|uid| left.contains(&uid))
    };
    // The first one has Croissant as its source, while the list runs for Rangers.
    assert_eq!(left("BUFF_SOURCE", false, false), [false, true, true]);
    assert_eq!(left("SOURCE", false, false), [true, false, true]);
    assert_eq!(left("SOURCE", true, false), [true, false, false]);
    assert_eq!(left(NOBODY, true, false), [true; 3]);
    assert_eq!(left(NOBODY, false, true), [true, true, false]);
}

/// 31B0DF0 and 274AC20: of those that are derived from the buff itself only the ones with the key end.
#[test]
fn a_node_ends_what_is_derived_from_its_buff() {
    let (mut b, _, rangers) = neighbours();
    let child = |key: &str| derive(new(key, BuffEvent::BuffFinish, vec![]));
    let children = vec![child("one"), child("two"), child("one")];
    let parent = b.put(
        rangers,
        None,
        passive("parent", BuffEvent::TakeDamage, children),
    );
    b.put(rangers, None, alone("one"));
    struck(&mut b, None, rangers, Fp::from(1), DamageType::Arts);
    let node = |key: &str| {
        let fields =
            json!({ "_buffKey": key, "_decCntIfStack": false, "_updateOverrideMap": true });
        act("FinishDerivedBuffById", fields)
    };
    let count = |b: &BattleController| ["one", "two"].map(|key| keyed(b, rangers, key).len());
    assert_eq!(count(&b), [3, 1]);
    assert!(run(&mut b, rangers, parent, &[node("")]));
    assert_eq!(count(&b), [3, 1]);
    assert!(run(&mut b, rangers, parent, &[node("one")]));
    assert_eq!(count(&b), [1, 1]);
    // They are still derived from it, also once they are recycled (274AD60).
    run_for(&mut b, 2);
    assert!(run(&mut b, rangers, parent, &[node("one"), node("two")]));
    assert_eq!(count(&b), [1, 0]);
    let stacks = node("own").but("_decCntIfStack", true.into());
    let first = b.put(rangers, None, stacking("own"));
    b.put(rangers, None, stacking("own"));
    let [first, parent] = [first, parent].map(|uid| super::BuffId {
        target: rangers,
        uid,
    });
    b.derive(first, parent, true);
    for expected in [1, 0] {
        assert!(run(&mut b, rangers, parent.uid, &[stacks.clone()]));
        assert_eq!(keyed(&b, rangers, "own").len(), expected);
    }
}

/// 274FBE8 and 274FF5C: by what the buffs are, whether or not they act.
#[test]
fn a_node_ends_the_buffs_of_a_kind() {
    let (base, _, rangers) = neighbours();
    let left = |class: &str, flag: Option<&str>| {
        let mut b = base.clone();
        let stun = b.add_buff(rangers, None, stunning()).unwrap().unwrap();
        let hidden = b.add_buff(rangers, None, stunning()).unwrap().unwrap();
        let free = flagged("free", Flag::HealFree);
        let free = b.add_buff(rangers, None, free).unwrap().unwrap();
        assert!(!b.unit(rangers).buffs.acts(hidden.uid));
        let before = uids(&b, rangers).len();
        let mut fields = json!({ "_targetType": OWN });
        if let Some(flag) = flag {
            fields["_abnormalFlag"] = Value::from(flag);
        }
        let node = act(class, fields);
        let nobody = node.clone().but("_targetType", NOBODY.into());
        assert!(run(&mut b, rangers, stun.uid, &[nobody]));
        assert!(!b.unit(rangers).buffs.is_finished(stun.uid));
        assert!(run(&mut b, rangers, stun.uid, &[node]));
        let left = [stun, hidden, free].map(|own| !b.unit(rangers).buffs.is_finished(own.uid));
        b.finish_buffs(rangers);
        let ended = left.iter().filter(|&&left| !left).count();
        assert_eq!(uids(&b, rangers).len(), before - ended);
        left
    };
    assert_eq!(
        left("FinishAllStatusResistableBuffs", None),
        [false, false, true]
    );
    let class = "FinishAllBuffsWithCertainAbnormalFlag";
    assert_eq!(left(class, Some("STUNNED")), [false, false, true]);
    assert_eq!(left(class, Some("HEAL_FREE")), [true, true, false]);
    assert_eq!(left(class, Some("INVINCIBLE")), [true; 3]);
    assert_eq!(left(class, Some("DOZE")), [true; 3]);
    let fields = json!({ "_targetType": OWN, "_abnormalFlag": "E_NUM" });
    let (node, rule) = (act(class, fields), "require a flag");
    assert_eq!(refused(node), ("_abnormalFlag".into(), rule.into()));
}

/// 32D6680 and 2754794: whether a unit has buffs with these keys that are enabled.
#[test]
fn a_node_asks_whether_a_unit_has_buffs() {
    let node = |keys: &[&str]| {
        let fields = json!({
            "_targetType": OWN,
            "_buffKeys": keys,
            "isAND": true,
            "_loadFromBlackboard": false,
            "_checkBuffSource": false,
            "_buffSourceType": "BUFF_SOURCE",
            "_checkSourceHost": false,
        });
        act("CheckContainsBuff", fields)
    };
    let any = |keys: &[&str]| node(keys).but("isAND", false.into());
    let of = |source: &str, key: &str| {
        let node = node(&[key]).but("_checkBuffSource", true.into());
        node.but("_buffSourceType", source.into())
    };
    let board = || node(&["own"]).but("_loadFromBlackboard", true.into());
    let has = |node: Act| {
        let Scene {
            mut b,
            rangers,
            own,
        } = scene();
        // One that its group does not let act.
        let mut hidden = alone("own");
        (hidden.edit().alone, hidden.edit().named) = (false, Some("group".into()));
        b.put(rangers, None, hidden.clone());
        hidden.edit().key = "hidden".into();
        b.put(rangers, None, hidden);
        run(&mut b, rangers, own[0], &[node])
    };
    for (node, expected) in [
        (node(&["own"]), true),
        (node(&["OWN"]), false),
        (node(&["hidden"]), false),
        (node(&[]), false),
        (any(&[]), false),
        (node(&["own", "other"]), true),
        (node(&["own", "none"]), false),
        (any(&["none", "own"]), true),
        (node(&["own"]).but("_targetType", NOBODY.into()), false),
        (of("BUFF_OWNER", "other"), true),
        (of("BUFF_SOURCE", "other"), false),
        // A source that is gone is that of a buff without one (2754DDC).
        (of(NOBODY, "own"), true),
        (of(NOBODY, "other"), false),
        // 32D67B4: only the entry of the board counts.
        (board(), false),
        (board().says("buff_key", "other"), true),
        (board().says("buff_key", "none"), false),
    ] {
        assert_eq!(has(node.clone()), expected, "{node:?}");
    }
    let host = of("BUFF_SOURCE", "own").but("_checkSourceHost", true.into());
    assert!(!has(host)); // 32D67B4: the source of this buff is not a token.
    assert!(has(node(&["own"]).but("_checkSourceHost", true.into())));
}

/// A buff of `rangers` with a stack of 5, of which 2 count, before the ones of [`scene`].
fn counted() -> (BattleController, InstanceId, [u32; 4]) {
    let Scene {
        mut b,
        rangers,
        own,
    } = scene();
    let stack = || {
        let mut own = stacking("stack");
        own.edit().limits.valid = 2;
        own
    };
    let first = b.put(rangers, Some(rangers), stack());
    (0..4).for_each(|_| assert_eq!(b.put(rangers, None, stack()), 0));
    (b, rangers, [first, own[0], own[1], own[2]])
}

/// 32D8668: the stack of the first buff, the number of the buffs, or the stack of the one that runs the node.
#[test]
fn a_node_compares_the_stack_of_a_buff() {
    let node = |key: &str, holds: &str, count: i32| {
        let fields = json!({
            "_targetType": OWN,
            "_buffKey": key,
            "_stackCount": count,
            "_stackCountKey": "",
            "_stackCountPeeling": 0,
            "_condType": holds,
            "_checkFromUnoverridableBuffCount": false,
            "_checkSnapshotBuff": false,
            "_checkBuffSource": false,
            "_sourceType": "BUFF_OWNER",
            "_checkTargetHost": false,
        });
        act("FilterByBuffStackCount", fields)
    };
    let holds = |node: Act| {
        let (mut b, rangers, [first, ..]) = counted();
        run(&mut b, rangers, first, &[node])
    };
    for (holds_for, expected) in [
        ("LT", [false, false, true]),
        ("LE", [false, true, true]),
        ("GT", [true, false, false]),
        ("GE", [true, true, false]),
        ("EQUALS", [false, true, false]),
    ] {
        let found = [4, 5, 6].map(|count| holds(node("stack", holds_for, count)));
        assert_eq!(found, expected, "{holds_for}");
    }
    let buffs = |key: &str, count: i32| {
        node(key, "EQUALS", count).but("_checkFromUnoverridableBuffCount", true.into())
    };
    let within =
        |key: &str, count: i32| node(key, "EQUALS", count).but("_checkSnapshotBuff", true.into());
    let by = |node: Act, source: &str| {
        let node = node.but("_checkBuffSource", true.into());
        node.but("_sourceType", source.into())
    };
    let entry = |count: i32| node("stack", "EQUALS", count).but("_stackCountKey", "cnt".into());
    for (node, expected) in [
        (node("own", "EQUALS", 1), true),
        (node("none", "EQUALS", 0), true),
        (node("", "EQUALS", 0), false),
        (
            node("none", "EQUALS", 0).but("_targetType", NOBODY.into()),
            false,
        ),
        // 32D89EC adds the offset to the limit.
        (
            node("stack", "EQUALS", 7).but("_stackCountPeeling", (-2).into()),
            true,
        ),
        (buffs("own", 3), true),
        (buffs("stack", 1), true),
        (by(buffs("own", 1), OWN), true),
        (by(node("stack", "EQUALS", 5), OWN), true),
        (by(node("own", "EQUALS", 0), NOBODY), false),
        // The key does not count, nor need there be one.
        (within("own", 5), true),
        (within("", 5), true),
        // Without the entry the limit is zero, whatever `_stackCount` says (32D88C0).
        (entry(5), false),
        (entry(0).with("cnt", 5.), true),
    ] {
        assert_eq!(holds(node.clone()), expected, "{node:?}");
    }
    let host = node("own", "EQUALS", 1).but("_checkTargetHost", true.into());
    assert!(!holds(host)); // 32D88C0: no stack comparison without a target host.
}

/// Changes the cost by the entry `x` of the board.
fn pay() -> Act {
    cost(0).but("_blackboardKey", "x".into())
}

/// 31985B4.
#[test]
fn a_node_writes_how_many_buffs_there_are() {
    let node = |key: &str, first: bool, valid: bool| {
        let fields = json!({
            "_targetType": OWN,
            "_buffKey": key,
            "_stackCountKey": "X",
            "_stackCountPeeling": 0,
            "_getStackCountFromFirstBuff": first,
            "_showOverrideWarning": true,
            "_checkBuffSource": false,
            "_sourceType": OWN,
            "_useValidStackCount": valid,
        });
        act("AssignBuffCountIntoBlackboard", fields)
    };
    let written = |node: Act| {
        let (mut b, rangers, [first, ..]) = counted();
        costs(&mut b, |b| {
            run(b, rangers, first, &[node.with("x", 9.), pay()]);
        })
    };
    let by = |node: Act, source: &str| {
        let node = node.but("_checkBuffSource", true.into());
        node.but("_sourceType", source.into())
    };
    for (node, expected) in [
        (node("stack", true, false), vec![5]),
        (node("stack", true, true), vec![2]),
        (node("stack", false, true), vec![1]),
        (node("own", false, false), vec![3]),
        (
            node("own", false, false).but("_stackCountPeeling", 4.into()),
            vec![7],
        ),
        (by(node("own", false, false), OWN), vec![1]),
        (by(node("stack", true, true), OWN), vec![2]),
        // It fails, and the next node does not run.
        (by(node("own", false, false), NOBODY), vec![]),
        (node("", false, false), vec![]),
        (
            node("own", false, false).but("_targetType", NOBODY.into()),
            vec![],
        ),
    ] {
        assert_eq!(written(node.clone()), expected, "{node:?}");
    }
}

/// 319B154-924: what one board has goes to that of the list, or to those of the buffs with the key.
#[test]
fn a_node_writes_to_the_board_of_a_buff() {
    let node = || {
        let fields = json!({
            "_targetType": OWN,
            "_blackboardKey": "x",
            "_valueKey": "y",
            "_buffKey": "own",
            "_useBlackboardBuffKey": false,
            "_buffKeyAssignFrom": null,
            "_useCurBuffBB": false,
            "_assignString": false,
            "_defaultValue": 7.0,
            "_assignFirstBuff": true,
            "_checkAssignToBuffSource": false,
            "_assignToBuffSourceType": "TARGET",
            "_assignMode": "OVERRIDE",
            "_assignToMainBuff": false,
            "_includeDisableBuffs": false,
        });
        act("AssignBuffBlackboard", fields)
    };
    let is = |field: &str| node().but(field, true.into());
    let every = || node().but("_assignFirstBuff", false.into());
    // The entry of the buffs from Croissant, from Rangers and of the one that does not act.
    let written = |node: Act| {
        let (mut b, croissant, rangers) = neighbours();
        let own = |x: f32, y: f32| {
            let mut own = alone("own");
            let entries = [("x", x), ("y", y)];
            let entries = entries.map(|(key, x)| (key.to_owned(), BlackboardValue::Number(x)));
            own.board = Arc::new(entries.into_iter().collect());
            own
        };
        let first = b.put(rangers, Some(croissant), own(1., 10.));
        let second = b.put(rangers, Some(rangers), own(2., 20.));
        let mut last = own(3., 30.);
        (last.edit().alone, last.edit().named) = (false, Some("group".into()));
        let mut before = last.clone();
        before.edit().key = "before".into();
        b.put(rangers, None, before);
        let last = b.put(rangers, None, last);
        let mut succeeds = false;
        let paid = costs(&mut b, |b| {
            let mut snapshot = Snapshot {
                buff: Some(BuffId {
                    target: rangers,
                    uid: second,
                }),
                source: Some(rangers),
                target: Some(rangers),
                main_buff: Some(BuffId {
                    target: rangers,
                    uid: last,
                }),
                ..b.snapshot()
            };
            succeeds = run_as(b, &[node, pay()], BUFF, &mut snapshot);
        });
        let value = |uid| {
            let board = b.unit(rangers).buffs.board(uid);
            match b.board(board).entries() {
                [(key, BlackboardValue::Number(x)), _] if key == "x" => *x,
                [(key, BlackboardValue::String(text)), _] if key == "x" => -(text.len() as f32),
                other => panic!("{other:?}"),
            }
        };
        (succeeds, [first, second, last].map(value), paid)
    };
    let succeeds = |values: [f32; 3]| (true, values, vec![0]);
    let fails = (false, [1., 2., 3.], vec![]);
    for (node, expected) in [
        (node(), succeeds([7., 2., 3.])),
        (node().with("y", 5.), succeeds([5., 2., 3.])),
        (every(), succeeds([7., 7., 3.])),
        // Only here the one that does not act counts.
        (
            every().but("_includeDisableBuffs", true.into()),
            succeeds([7.; 3]),
        ),
        (is("_checkAssignToBuffSource"), succeeds([1., 7., 3.])),
        (
            is("_checkAssignToBuffSource").but("_assignToBuffSourceType", NOBODY.into()),
            fails.clone(),
        ),
        // 319B35C: the value comes from the first buff with this key, here the last one for its group.
        (
            node().but("_buffKeyAssignFrom", "before".into()),
            succeeds([30., 2., 3.]),
        ),
        (
            node().but("_buffKeyAssignFrom", "none".into()),
            fails.clone(),
        ),
        (
            node().but("_assignMode", "MAX".into()).with("y", 0.),
            succeeds([1., 2., 3.]),
        ),
        (
            node().but("_assignMode", "MIN".into()).with("y", 0.),
            succeeds([0., 2., 3.]),
        ),
        (
            is("_assignString").says("y", "four"),
            succeeds([-4., 2., 3.]),
        ),
        // An empty string is no string (4351CA0).
        (is("_assignString").with("y", 5.), succeeds([0., 2., 3.])),
        // The main buff comes first, but the node succeeds only with another one (319B388-464).
        (is("_assignToMainBuff"), succeeds([7., 2., 7.])),
        (
            is("_assignToMainBuff").but("_buffKey", "".into()),
            (false, [1., 2., 7.], vec![]),
        ),
        // The board of the list, which needs no key.
        (
            is("_useCurBuffBB").but("_buffKey", "".into()),
            (true, [1., 2., 3.], vec![7]),
        ),
        (
            is("_useBlackboardBuffKey").says("buff_key", "none"),
            fails.clone(),
        ),
        (node().but("_buffKey", "".into()), fails.clone()),
        (node().but("_blackboardKey", "".into()), fails.clone()),
        (node().but("_targetType", NOBODY.into()), fails.clone()),
    ] {
        assert_eq!(written(node.clone()), expected, "{node:?}");
    }
    for key in ["Mode", "ability_name", "element_type"] {
        let (mut b, id, _) = neighbours();
        let uid = b.put(id, Some(id), alone("own"));
        let mut snapshot = Snapshot {
            buff: Some(BuffId { target: id, uid }),
            source: Some(id),
            target: Some(id),
            ..b.snapshot()
        };
        assert!(run_as(
            &mut b,
            &[node().but("_blackboardKey", key.into())],
            BUFF,
            &mut snapshot
        ));
        assert_eq!(b.board(b.unit(id).buffs.board(uid)).number(key), Some(7.));
    }
}

/// 31BD308, 2753B24 and 274174C: the first one that can trigger does, or each of them. One that has no trigger
/// left needs `_forceTrigger`, and one that does not act never triggers.
#[test]
fn a_node_triggers_buffs() {
    let node = |keys: &[&str]| {
        let fields = json!({
            "_targetType": OWN,
            "_buffKeys": keys,
            "_forceTrigger": false,
            "_excludeThisBuff": false,
            "_triggerAllBuffs": false,
            "_excludeInTriggerAll": false,
        });
        act("TriggerBuffsByKeys", fields)
    };
    let with = |node: Act, fields: &[&str]| {
        let set = |node: Act, field: &&str| node.but(field, true.into());
        fields.iter().fold(node, set)
    };
    let (mut b, _, rangers) = neighbours();
    let triggers = |key: &str, pay: i32, count: i32| {
        let mut own = pays(key, &[(BuffEvent::BuffTrigger, pay)]);
        own.edit().trigger = Some(Trigger {
            count,
            interval: Fp::from(9),
            first: Fp::from(-1),
            waits: true,
        });
        own
    };
    let first = b.put(rangers, None, triggers("own", 1, 0));
    b.put(rangers, None, triggers("own", 2, 1));
    b.put(rangers, None, triggers("other", 4, -1));
    let mut hidden = triggers("own", 8, -1);
    (hidden.edit().alone, hidden.edit().named) = (false, Some("group".into()));
    let mut before = hidden.clone();
    before.edit().key = "before".into();
    b.put(rangers, None, before);
    b.put(rangers, None, hidden);
    let base = b;
    let (all, force) = ("_triggerAllBuffs", "_forceTrigger");
    let own = || node(&["own"]);
    for (node, expected) in [
        (own(), vec![2]),
        (with(own(), &[force]), vec![1]),
        (with(own(), &[all]), vec![2]),
        (with(own(), &[all, force]), vec![1, 2]),
        (with(node(&["other", "own"]), &[all]), vec![2, 4]),
        // The first one runs the node. `_excludeThisBuff` leaves the other two flags without effect.
        (with(own(), &["_excludeThisBuff", force, all]), vec![2]),
        (with(own(), &["_excludeInTriggerAll", force]), vec![1]),
        (with(own(), &["_excludeInTriggerAll", force, all]), vec![2]),
        (node(&["none"]), vec![]),
        (node(&[]), vec![]),
        (own().but("_targetType", NOBODY.into()), vec![]),
    ] {
        let mut b = base.clone();
        let mut succeeds = false;
        let paid = costs(&mut b, |b| {
            succeeds = run(b, rangers, first, &[node.clone()]);
        });
        assert_eq!(paid, expected, "{node:?}");
        assert_eq!(succeeds, !expected.is_empty(), "{node:?}");
    }
    // It has triggered once, which was all.
    let mut b = base;
    for expected in [true, false] {
        assert_eq!(run(&mut b, rangers, first, &[own()]), expected);
    }
}

/// 27416A4: a timer that is reset is ready in the next update, which counts for the next interval.
#[test]
fn a_node_resets_the_triggers_of_a_unit() {
    let updates = |resets: bool, target: &str| {
        let (mut b, _, rangers) = neighbours();
        let mut own = pays("own", &[(BuffEvent::BuffTrigger, 1)]);
        own.edit().trigger = Some(Trigger {
            count: -1,
            interval: FIXED_DELTA_TIME_FP * Fp::from(5),
            first: Fp::from(-1),
            waits: true,
        });
        let uid = b.put(rangers, None, own);
        run_for(&mut b, 1);
        if resets {
            let node = act(
                "ResetAllBuffsTriggerTimer",
                json!({ "_targetType": target }),
            );
            assert_eq!(run(&mut b, rangers, uid, &[node]), target == OWN);
        }
        let paid = (1..=9).filter(|_| costs(&mut b, |b| run_for(b, 1)) == [1]);
        paid.collect::<Vec<_>>()
    };
    assert_eq!(updates(false, OWN), [4, 9]);
    assert_eq!(updates(true, OWN), [1, 5]);
    assert_eq!(updates(true, NOBODY), [4, 9]);
}

/// 333A808 and 2743E60.
#[test]
fn a_node_sets_the_time_of_a_buff() {
    let (base, _, rangers) = neighbours();
    let node = |main: bool| {
        let buff = if main { "MAIN_BUFF" } else { "BUFF" };
        let fields = json!({ "_buffType": buff, "_lifeTimeKey": "x" });
        act("SetBuffLifeTimeAndRemainingTime", fields)
    };
    let time = |node: Act, main: bool, lasts: Option<f32>| {
        let mut b = base.clone();
        let own = alone("own");
        let own = lasts.map_or(own.clone(), |seconds| own.lasts(seconds));
        let uid = b.put(rangers, None, own);
        run_for(&mut b, 15);
        let own = BuffId {
            target: rangers,
            uid,
        };
        let mut snapshot = Snapshot {
            buff: (!main).then_some(own),
            main_buff: main.then_some(own),
            ..b.snapshot()
        };
        let succeeds = run_as(&mut b, &[node], BUFF, &mut snapshot);
        let mut buffs = b.unit(rangers).buffs.iter();
        let own = buffs.find(|buff| buff.uid == uid).unwrap();
        (succeeds, own.lifetime.as_float(), own.remaining.as_float())
    };
    let half = Fp::from(1) - FIXED_DELTA_TIME_FP * Fp::from(15);
    let kept = |succeeds: bool| (succeeds, 1., half.as_float());
    for main in [false, true] {
        let limited = |node: Act| time(node, main, Some(1.));
        assert_eq!(limited(node(main).with("x", 3.)), (true, 3., 3.));
        assert_eq!(limited(node(main)), kept(false));
        assert_eq!(limited(node(main).with("x", -3.)), kept(false));
        assert_eq!(limited(node(!main).with("x", 3.)), kept(false));
        // One without an end only has a message in the log (2743F4C).
        let endless = time(node(main).with("x", 3.), main, None);
        assert_eq!(endless, (true, -1., -1.));
    }
}

/// 31B0F84 and 274CE4C: the group of the buff takes more from now on, but loses none.
#[test]
fn a_node_sets_how_much_a_stack_takes() {
    let (base, _, rangers) = neighbours();
    let node = |entry: Option<f32>| {
        let fields = json!({
            "_buffOwner": OWN,
            "_maxStackCntKey": "most",
            "_defaultMaxStackCnt": 1,
        });
        let node = act("UpdateStackBuffMaxStackCnt", fields);
        entry.map_or(node.clone(), |most| node.with("most", most))
    };
    let own = || {
        let mut own = stacking("own");
        own.edit().limits.most = 2;
        own
    };
    for (entry, expected) in [(Some(4.), 4), (None, 2), (Some(-1.), 6)] {
        let mut b = base.clone();
        let first = b.put(rangers, None, own());
        assert_eq!(b.put(rangers, None, own()), 0);
        assert!(run(&mut b, rangers, first, &[node(entry)]));
        (0..4).for_each(|_| assert_eq!(b.put(rangers, None, own()), 0));
        let stack = b.unit(rangers).buffs.stack(first, false);
        assert_eq!(stack, Some(expected), "{entry:?}");
    }
    let mut b = base;
    // Another group has no limit (274CEA4), and one without any fails.
    let mut each = alone("each");
    each.edit().alone = false;
    let first = b.put(rangers, None, each.clone());
    assert!(run(&mut b, rangers, first, &[node(Some(1.))]));
    assert_eq!(b.put(rangers, None, each), first + 1);
    let alone = b.put(rangers, None, alone("own"));
    assert!(!run(&mut b, rangers, alone, &[node(Some(4.))]));
    let nobody = node(Some(4.)).but("_buffOwner", NOBODY.into());
    assert!(!run(&mut b, rangers, first, &[nobody]));
}

/// 2742B24 and 274CCE4: with new entries a buff has another priority, and another one of its group can act.
#[test]
fn a_node_sets_the_priority_of_a_buff() {
    let (mut b, _, rangers) = neighbours();
    let own = |x: f32| {
        let mut own = alone("own");
        (own.edit().alone, own.edit().priority_keys) = (false, vec!["x".into()]);
        let entry = ("x".to_owned(), BlackboardValue::Number(x));
        own.board = Arc::new([entry].into_iter().collect());
        own
    };
    let [one, two, three] = [3., 2., 1.].map(|x| b.put(rangers, None, own(x)));
    let acts = |b: &BattleController| [one, two, three].map(|uid| b.unit(rangers).buffs.acts(uid));
    let node = |keys: &[&str]| {
        let fields = json!({ "_blackboardKeys": keys });
        act("UpdateBuffPriorityBlackboardValues", fields)
    };
    assert_eq!(acts(&b), [true, false, false]);
    assert!(run(&mut b, rangers, three, &[node(&["x"]).with("x", 5.)]));
    assert_eq!(acts(&b), [false, false, true]);
    // An equal one goes by the UID.
    assert!(run(&mut b, rangers, three, &[node(&["x"]).with("x", 2.)]));
    assert_eq!(acts(&b), [true, false, false]);
    assert!(run(&mut b, rangers, one, &[node(&["x"]).with("x", 2.)]));
    assert_eq!(acts(&b), [true, false, false]);
    assert!(run(&mut b, rangers, one, &[node(&["x"]).with("x", 0.)]));
    assert_eq!(acts(&b), [false, true, false]);
    // Without a number for each of them nothing changes (2742C58), yet only no key at all fails.
    let lacks = node(&["x", "y"]).with("x", 9.);
    assert!(run(&mut b, rangers, one, &[lacks]));
    assert!(!run(&mut b, rangers, one, &[node(&[])]));
    assert_eq!(acts(&b), [false, true, false]);
    // One that is marked keeps its place (2742BF8).
    b.end_buff(rangers, one);
    assert!(run(&mut b, rangers, one, &[node(&["x"]).with("x", 9.)]));
    assert_eq!(b.unit(rangers).buffs.queued("own", 2), Some(one));
}

/// 274327C, 2742598 and 274248C: the new value takes the place of the old one, whatever the stack, until the
/// stack changes.
#[test]
fn a_node_sets_a_modifier_of_a_buff() {
    let (mut b, _, rangers) = neighbours();
    let node = |attribute: &str, formula: &str, value: f32, from_board: bool| {
        let fields = json!({
            "_attributeType": attribute,
            "_formulaType": formula,
            "_value": value,
            "_useBlackboard": from_board,
        });
        act("UpdateBuffAttributeModifier", fields)
    };
    let atk = |value: f32, from_board: bool| node("ATK", "ADDITION", value, from_board);
    let own = || {
        let modifiers = [(Attribute::Atk, Operation::Addition, 10.)];
        let mut own = stacking("own").like(buff("own", &modifiers));
        let data = own.edit();
        data.alone = false;
        data.limits.kind = OverrideType::Stack;
        data.limits.most = -1;
        own
    };
    let plain = b.unit(rangers).atk();
    let defence = b.unit(rangers).get(Attribute::Def).raw_value();
    let first = b.put(rangers, None, own());
    b.put(rangers, None, own());
    let added = |b: &BattleController| b.unit(rangers).atk() - plain;
    assert_eq!(added(&b), Fp::from(20));
    let set = |b: &mut BattleController, node: Act| {
        assert!(run(b, rangers, first, &[node]));
        added(b)
    };
    assert_eq!(set(&mut b, atk(50., false)), Fp::from(50));
    assert_eq!(set(&mut b, atk(7., true)), Fp::from(7));
    assert_eq!(set(&mut b, atk(7., true).with("atk", 9.)), Fp::from(9));
    // Another way beside it, and an attribute that the data do not have.
    let last = node("ATK", "FINAL_ADDITION", 100., false);
    assert_eq!(set(&mut b, last), Fp::from(109));
    set(&mut b, node("DEF", "ADDITION", 5., false));
    let now = b.unit(rangers).get(Attribute::Def);
    assert_eq!(now, Fp::from_raw(defence) + Fp::from(5));
    // 27402D0-7C: a new stack reads the data again.
    b.put(rangers, None, own());
    assert_eq!(added(&b), Fp::from(30));

    // One that does not act keeps it for later.
    let mut better = alone("better");
    let data = better.edit();
    (data.alone, data.named, data.priority) = (false, Some("mixed".into()), Some(1));
    let mut last = alone("last");
    (last.edit().alone, last.edit().named) = (false, Some("mixed".into()));
    let better = b.put(rangers, None, better);
    let last = b.put(rangers, None, last);
    assert!(run(&mut b, rangers, last, &[atk(1000., false)]));
    assert_eq!(added(&b), Fp::from(30));
    b.end_buff(rangers, better);
    assert_eq!(added(&b), Fp::from(1030));

    // 2742680: a scaler is a factor here, and -0.25 is not 1 - 0.25.
    assert!(run(
        &mut b,
        rangers,
        last,
        &[node("ATK", "FINAL_SCALER", -0.25, false)]
    ));
    assert_eq!(b.unit(rangers).atk(), Fp::from(0));

    let speed = b.unit(rangers).get(Attribute::AttackSpeed);
    set(&mut b, node("ATTACK_SPEED", "ADDITION", 1., false));
    assert_eq!(
        b.unit(rangers).get(Attribute::AttackSpeed),
        speed + Fp::from(1)
    );
}
