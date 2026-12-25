//! What the nodes ask of the buffs of a unit and do to them, each by its own filters. Loading refused every
//! node here as a missing part, and none of these services was there.
use super::BattleController;
use super::buff_tests::{flagged, run_for, struck, stunning};
use super::event_tests::{costs, pays};
use super::node_tests::{Act, act, cost, derive, new, refused, run, run_as};
use super::talent_tests::{keyed, neighbours, passive, uids};
use crate::engine::action::BUFF;
use crate::engine::context::Snapshot;
use crate::engine::{BlackboardValue, BuffEvent, BuffId, Fp, InstanceId};
use crate::entity::{AbilityBuff, DamageType, Flag, Limits, OverrideType};
use serde_json::{Value, json};
use std::sync::Arc;

/// No unit in these tests.
const NOBODY: &str = "PROJECTILE_SOURCE";
/// Rangers, as [`run`] has it.
const OWN: &str = "BUFF_OWNER";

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
fn alone(key: &str) -> AbilityBuff {
    pays(key, &[])
}

/// A buff that takes any number of others into its stack.
fn stacking(key: &str) -> AbilityBuff {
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
    let refusal = refused(own().but("_finishHostBuff", true.into()));
    assert_eq!(refusal, ("_finishHostBuff".into(), "require false".into()));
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
        assert!(run(&mut b, rangers, own[0], &[node.clone()]));
        let host = refused(node.but("_useSourceHost", true.into()));
        assert_eq!(host.0, "_useSourceHost");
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
    let node = act(
        class,
        json!({ "_targetType": OWN, "_abnormalFlag": "DOZE" }),
    );
    let rule = "require a flag that a buff can give";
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
    assert_eq!(refused(host).0, "_checkSourceHost");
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
    assert_eq!(refused(host).0, "_checkTargetHost");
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
    // What loading has read by these entries would not be all that a node can mean.
    for key in ["Mode", "ability_name"] {
        let refusal = refused(node().but("_blackboardKey", key.into()));
        assert_eq!(refusal.0, "_blackboardKey");
    }
}
