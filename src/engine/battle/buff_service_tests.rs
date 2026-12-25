//! What the nodes ask of the buffs of a unit and do to them, each by its own filters. Loading refused every
//! node here as a missing part, and none of these services was there.
use super::BattleController;
use super::buff_tests::{flagged, run_for, struck, stunning};
use super::event_tests::pays;
use super::node_tests::{Act, act, derive, new, refused, run};
use super::talent_tests::{keyed, neighbours, passive, uids};
use crate::engine::{BuffEvent, Fp, InstanceId};
use crate::entity::{AbilityBuff, DamageType, Flag, Limits, OverrideType};
use serde_json::{Value, json};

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
