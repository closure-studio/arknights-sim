//! Chapter 12: a host and its two stands with their shipped abilities.
use super::b6_nodes::another;
use super::*;
use crate::engine::RangeOptions;
use crate::entity::{AbilityRef, Assignment, Family};
use crate::parts::ability::stand;
use crate::stage::{AssetKind, prefab::shipped::Shipped};
use std::sync::Arc;

const LIST: &str = "standRegisterList";
const REGISTER: &str = "enemy_wdslmSTD[registerSelf]";

/// The ability of one of the prefabs, whose `_isHost` differs.
fn give(b: &mut Battle, id: InstanceId, key: &str) -> AbilityRef {
    static SHIPPED: LazyLock<Shipped> = LazyLock::new(Shipped::open);
    let found = SHIPPED.ability(AssetKind::Enemy, key, "WdslmsStandAbility");
    let found = found.unwrap();
    let a = b.make_abilities(id, &found.specs).pop().unwrap();
    let data = Assignment {
        family: Family::General,
        signal: None,
        board: Arc::default(),
        range: RangeOptions {
            id: None,
            radius: -1.,
        },
    };
    b.give_ability(&a, id, &data);
    b.attach_ability(&a, id, false);
    a
}
fn uid(b: &Battle, id: InstanceId) -> u32 {
    b.instance_uid(id)
}
/// An enemy with the ability of `host` and two that name it as theirs, and the snapshot of a buff on each.
fn group(host: &str) -> (Battle, [InstanceId; 3], [Snapshot; 3]) {
    let (mut b, ..) = owner();
    let first = moving_enemy(&mut b);
    let ids = [first, another(&mut b, first), another(&mut b, first)];
    for (id, key) in ids
        .into_iter()
        .zip([host, "enemy_1542_wdslm_2", "enemy_1542_wdslm_2"])
    {
        give(&mut b, id, key);
    }
    let own = uid(&b, ids[0]);
    let snapshots = ids.map(|id| {
        if id != ids[0] {
            b.enemy_mut(id).host_uid = own;
        }
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, id, id));
        s
    });
    (b, ids, snapshots)
}
fn own(b: &Battle, id: InstanceId) -> AbilityRef {
    stand::of(b, id, Some(LIST)).unwrap()
}
fn registered(host: &str) -> (Battle, [InstanceId; 3], [Snapshot; 3]) {
    let (mut b, ids, mut s) = group(host);
    let list = node(REGISTER, "RegisterAsStand", "_hostAbilityName");
    // It succeeds with a stand, whether or not one has taken it.
    for s in &mut s[1..] {
        assert!(b.run_actions(&list, None, BUFF, s));
    }
    (b, ids, s)
}

#[test]
fn every_stand_gets_the_whole_list_and_only_the_host_stays_one() {
    let (b, ids, _) = registered("enemy_1542_wdslm");
    let seen = ids.map(|id| {
        let a = own(&b, id);
        (
            stand::is_host(&b, &a),
            stand::host(&b, &a),
            stand::count(&b, &a),
        )
    });
    let host = Some(ids[0]);
    assert_eq!(seen, [(true, None, 2), (false, host, 2), (false, host, 2)]);
    // The same three, but the first is a stand by its own data.
    let (b, ids, _) = registered("enemy_1542_wdslm_2");
    let counts = ids.map(|id| stand::count(&b, &own(&b, id)));
    assert_eq!(counts, [0; 3]);
}

#[test]
fn the_nodes_ask_for_the_host_and_for_stands() {
    let has = node(
        "enemy_wdslm[trayAddReduceDamageFx]",
        "CheckHasStands",
        "_abilityName",
    );
    let host = node("enemy_wdslm[killAll]", "IsHostML12", "_abilityName");
    let (mut b, _, mut s) = group("enemy_1542_wdslm");
    let ask = |b: &mut Battle, s: &mut [Snapshot; 3]| {
        let mut run = |list| [0, 1].map(|i| b.run_actions(list, None, BUFF, &mut s[i]));
        (run(&has), run(&host))
    };
    assert_eq!(ask(&mut b, &mut s), ([false; 2], [true, false]));
    let (mut b, ids, mut s) = registered("enemy_1542_wdslm");
    assert_eq!(ask(&mut b, &mut s), ([true; 2], [true, false]));
    // Whoever has no such ability is neither.
    let a = own(&b, ids[0]);
    Arc::make_mut(&mut b.ability_mut(&a).meta).name = "other".into();
    assert_eq!(ask(&mut b, &mut s), ([false, true], [false; 2]));
}

#[test]
fn a_blackboard_takes_the_number_of_stands_or_a_stack_of_the_host() {
    let (mut b, ids, mut s) = registered("enemy_1542_wdslm");
    let by_stands = node(
        "enemy_wdslm[reduceDamage]",
        "ModifyBlackboardMainline12",
        "_rewriteBlackboardKey",
    );
    for i in [0, 1] {
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "damage_resistance_base", V::Number(0.25));
        assert!(b.run_actions(&by_stands, Some(&h), BUFF, &mut s[i]));
        assert_eq!(b.board(Some(&h)).number("damage_resistance"), Some(0.5));
        assert_eq!(
            b.board(Some(&h)).number("damage_resistance_base"),
            Some(0.25)
        );
    }
    let by_host = node(
        "enemy_wdslmSTD[updateInvincibleStack]",
        "ModifyBlackboardMainline12",
        "_hostBuffID",
    );
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "buffStackCount", V::Number(7.));
    assert!(!b.run_actions(&by_host, Some(&h), BUFF, &mut s[1]));
    assert_eq!(b.board(Some(&h)).number("buffStackCount"), Some(7.));
    let mark = crate::engine::Buff {
        key: "enemy_wdslm[invincibleStack]".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    b.add_buff(ids[0], None, mark).unwrap().unwrap();
    assert!(b.run_actions(&by_host, Some(&h), BUFF, &mut s[1]));
    assert_eq!(b.board(Some(&h)).number("buffStackCount"), Some(1.));
    // A host has no host.
    assert!(!b.run_actions(&by_host, Some(&h), BUFF, &mut s[0]));
}

/// The list takes its own snapshots, so the buff is that of the event around it.
fn act(b: &mut Battle, list: &ActionList, s: &Snapshot) -> bool {
    b.within(
        |top| top.buff = s.buff,
        |b| {
            let mut s = b.snapshot();
            b.run_actions(list, None, BUFF, &mut s)
        },
    )
}

#[test]
fn a_list_runs_for_the_members_that_it_names() {
    let real = row("enemy_wdslm[splitDamage]", "RunActionsToWdslmAbilityTarget");
    assert_eq!(real["_actionTargetType"], "STANDS_EXCEPT_SELF");
    let (mut b, ids, s) = registered("enemy_1542_wdslm");
    for id in ids {
        b.unit_mut(id).hp = b.unit(id).max_hp();
    }
    b.unit_mut(ids[1]).hp = b.unit(ids[1]).max_hp() / Fp::from(2);
    let hurt = |b: &Battle| ids.map(|id| b.unit(id).hp < b.unit(id).max_hp());
    for (members, expected) in [
        ("STANDS_EXCEPT_SELF", [false, true, true]),
        ("STANDS", [false, true, true]),
        ("HOST", [true, true, false]),
        ("SELF_WITH_HOST_AS_SOURCE", [false, true, false]),
    ] {
        let mut raw = real.clone();
        raw["_actionTargetType"] = json!(members);
        let list = load(json!([raw])).unwrap();
        let mut b = b.clone();
        assert!(act(&mut b, &list, &s[1]));
        assert_eq!(hurt(&b), expected, "{members}");
    }
    // The dead ones stay in the list, but nothing runs for them.
    b.finish_me(ids[2], crate::engine::Reason::HpZero);
    let list = load(json!([real])).unwrap();
    assert!(act(&mut b, &list, &s[1]));
    assert_eq!(stand::count(&b, &own(&b, ids[0])), 2);
}
