//! StealAttributeAbility and BldskTalent_1.
use super::checks::changed;
use super::extras::plain;
use super::spells::refusal;
use super::*;

const SURFER: (AssetKind, &str, &str) = (Skill, "skchr_surfer_2", "StealAttributeAbility");
const TAKEN: &str = "steal_attr_target[def]";
const HELD: &str = "steal_attr_self[def]";

/// Nothing in the record names the entries of buff_table.json that the class asks for, by which their templates are
/// collected. So its owner also has a buff with each template. That of a target ends at once on its own source.
fn edited(fields: &[(&str, serde_json::Value)]) -> Shipped {
    let mut own = changed(SURFER, SURFER.2, fields);
    let mut target = plain("target");
    target[11] = json!("steal_attr_target");
    let buffs = json!([plain("self"), target]);
    own.set(SURFER.0, SURFER.1, (SURFER.2, "_passiveBuffs"), buffs);
    own
}
/// The thief and two others with 100 DEF each. A cast takes 30, and 50 is the most that anyone loses.
fn thief(shipped: &Shipped) -> (BattleController, AbilityRef, [InstanceId; 3]) {
    let (mut b, id, other) = two();
    let enemy = b.enemies().next().unwrap().0;
    for id in [id, other, enemy] {
        b.overwrite_raw(id, Attribute::Def, Fp::from(100), true);
    }
    let board = [("def_steal", 30.), ("def_steal_max", 50.)];
    let a = attach_of(shipped, &mut b, id, SURFER, &board);
    (b, a, [id, enemy, other])
}
fn defences(b: &BattleController, ids: [InstanceId; 3]) -> [Fp; 3] {
    ids.map(|id| b.unit(id).get(Attribute::Def))
}
fn steal(b: &mut BattleController, a: &AbilityRef, target: InstanceId) -> bool {
    b.cast_on(a, Some(target), None, false)
}

/// 3101D5C. From one that has lost the most already it takes nothing, and leaves the buff as it is (3101FA8).
#[test]
fn what_is_stolen_adds_up_to_a_limit_for_each_and_for_all() {
    let (mut b, a, ids @ [id, enemy, other]) = thief(&edited(&[]));
    assert_eq!(buffs(&b, id, HELD), 1);
    let copy = b.clone();
    for (target, takes, then) in [
        (enemy, true, [130, 70, 100]),
        (enemy, true, [150, 50, 100]),
        (enemy, false, [150, 50, 100]),
        // The sum is 80 now, of which the owner shows 50.
        (other, true, [150, 50, 70]),
    ] {
        let new = super::listeners::gives(&mut b, (target, TAKEN), |b| {
            assert_eq!(steal(b, &a, target), takes);
        });
        assert_eq!(new, usize::from(takes));
        assert_eq!(defences(&b, ids), then.map(Fp::from));
        frames(&mut b, 1);
        assert_eq!(defences(&b, ids), then.map(Fp::from));
        assert_eq!(buffs(&b, target, TAKEN), 1);
    }
    assert_eq!(defences(&copy, ids), [100; 3].map(Fp::from));
    // Without its owner's buff, those derived from it end too.
    b.detach_ability(&a);
    frames(&mut b, 1);
    assert_eq!(defences(&b, ids), [100; 3].map(Fp::from));
    assert_eq!([id, enemy, other].map(|id| buffs(&b, id, HELD)), [0; 3]);
}

/// 3101A34 through the template of the buff, 332B6CC, or through the next tick after a cast, 31024D0.
#[test]
fn an_owner_loses_the_share_of_a_lost_target_only_if_it_gives_back() {
    for (gives_back, left) in [(0, 150), (1, 130)] {
        let own = edited(&[("_finishOwnerBuffWhenTargetInvalid", json!(gives_back))]);
        for waits in [0, 3] {
            let (mut b, a, [id, enemy, other]) = thief(&own);
            for target in [enemy, enemy, other] {
                assert!(steal(&mut b, &a, target));
            }
            frames(&mut b, waits);
            b.finish_me(enemy, Reason::HpZero);
            assert!(!steal(&mut b, &a, enemy));
            frames(&mut b, 2);
            let has = b.unit(id).get(Attribute::Def);
            assert_eq!(has, Fp::from(left), "{gives_back} {waits}");
            assert_eq!(b.unit(other).get(Attribute::Def), Fp::from(70));
        }
    }
}

#[test]
fn a_steal_can_leave_one_and_can_leave_the_buff_behind() {
    let flags = |leaves_one, ends| {
        let fields = [
            (
                "_keepTargetAttributeAtLeastOneAfterSteal",
                json!(leaves_one),
            ),
            ("_finishTargetBuffWhenInvalid", json!(ends)),
        ];
        edited(&fields)
    };
    for (leaves_one, ends, own, left) in [(0, 1, 130, 0), (1, 0, 119, 1)] {
        let (mut b, a, [id, enemy, _]) = thief(&flags(leaves_one, ends));
        b.overwrite_raw(enemy, Attribute::Def, Fp::from(20), true);
        assert!(steal(&mut b, &a, enemy));
        assert_eq!(b.unit(id).get(Attribute::Def), Fp::from(own));
        assert_eq!(b.unit(enemy).get(Attribute::Def), Fp::from(left));
        b.detach_ability(&a);
        frames(&mut b, 1);
        assert_eq!(buffs(&b, enemy, TAKEN), 1 - ends as usize);
    }
}

/// 31016DC: the limit is a share of what the owner has without what it has stolen.
#[test]
fn a_limit_by_scale_is_asked_anew_before_each_cast() {
    let scale = [
        ("_stealMaxScaleBBKey", json!("scale")),
        ("_refreshStealValuesBeforeCast", json!(1)),
    ];
    let own = edited(&scale);
    let (mut b, id, _) = two();
    let enemy = b.enemies().next().unwrap().0;
    for id in [id, enemy] {
        b.overwrite_raw(id, Attribute::Def, Fp::from(100), true);
    }
    let board = [("def_steal", 30.), ("scale", 0.5)];
    let a = attach_of(&own, &mut b, id, SURFER, &board);
    let both = |b: &BattleController| [id, enemy].map(|id| b.unit(id).get(Attribute::Def));
    for (takes, then) in [(true, [130, 70]), (true, [150, 50]), (false, [150, 50])] {
        assert_eq!(steal(&mut b, &a, enemy), takes);
        assert_eq!(both(&b), then.map(Fp::from));
    }
    // One cast is more than the half of 40.
    b.overwrite_raw(id, Attribute::Def, Fp::from(40), true);
    assert!(!steal(&mut b, &a, enemy));
    assert_eq!(b.unit(enemy).get(Attribute::Def), Fp::from(50));
}

#[test]
fn a_steal_is_only_of_the_attributes_with_a_buff() {
    for (field, value) in [("_attributeType", 3), ("_formulaType", 4)] {
        refusal(SURFER, SURFER.2, field, json!(value));
    }
}

const BLDSK: (AssetKind, &str, &str) = (Character, "char_171_bldsk", "BldskTalent_1");

/// Bldsk's talent on the unit `id`, with this range.
fn bldsk(b: &mut BattleController, id: InstanceId, range: &str) -> AbilityRef {
    let board = [
        ("bldsk_t_1[self][no].sp", 2.),
        ("bldsk_t_1[self][ex].sp", 4.),
        ("bldsk_t_1[rand][no].sp", 1.),
        ("bldsk_t_1[rand][ex].sp", 3.),
    ];
    let a = attach(b, id, BLDSK, &board);
    b.detach_ability(&a);
    let mut own = data(&board);
    own.range.id = Some(range.into());
    b.give_ability(&a, id, &own);
    b.attach_ability(&a, id, false);
    a
}
/// Who has got a new buff with this key since the row `from`, by UID.
fn made(b: &BattleController, from: usize, key: &str) -> Vec<u32> {
    let rows = b.trace().unwrap()[from..].iter();
    let to = rows.filter_map(|r| match &r.event {
        Event::BuffNew { uid, key: own, .. } if own == key => Some(*uid),
        _ => None,
    });
    to.collect()
}
const KEYS: [&str; 2] = ["bldsk_t_1[self]", "bldsk_t_1[rand]"];

/// 30BD714 and 30BD128: nothing is drawn for the only other one.
#[test]
fn a_death_in_range_gives_to_the_owner_and_to_one_other() {
    let (mut start, id, other) = two();
    let enemy = start.enemies().next().unwrap().0;
    let near = |b: &mut BattleController| {
        let a = bldsk(b, id, "x-3");
        let selector = b.ability_selector(&a).unwrap();
        let near = b.selector_holds(&selector, enemy);
        b.detach_ability(&a);
        near
    };
    for _ in 0..600 {
        if near(&mut start) {
            break;
        }
        frames(&mut start, 1);
    }
    let mut alone = start.clone();
    alone.finish_me(other, Reason::Withdraw);
    bldsk(&mut alone, id, "x-3");
    let from = alone.trace().unwrap().len();
    alone.finish_me(enemy, Reason::HpZero);
    assert_eq!(made(&alone, from, KEYS[0]), [alone.instance_uid(id)]);
    assert!(made(&alone, from, KEYS[1]).is_empty());
    let rows = alone.take_trace().unwrap();
    assert!(
        !rows[from..]
            .iter()
            .any(|r| matches!(r.event, Event::Range { .. }))
    );

    for (range, gone, reason, count) in [
        ("x-3", enemy, Reason::HpZero, 1),
        ("x-3", enemy, Reason::ReachExit, 0),
        ("0-1", enemy, Reason::HpZero, 0),
        // It is no enemy.
        ("x-3", other, Reason::HpZero, 0),
    ] {
        for attached in [true, false] {
            let mut b = start.clone();
            let a = bldsk(&mut b, id, range);
            if !attached {
                b.detach_ability(&a);
            }
            let count = if attached { count } else { 0 };
            let (from, drawn) = (b.trace().unwrap().len(), b.random_imp().drawn);
            b.finish_me(gone, reason);
            let new = KEYS.map(|key| made(&b, from, key));
            let expected = [id, other].map(|id| vec![b.instance_uid(id); count]);
            assert_eq!(new, expected, "{range} {reason:?} {attached}");
            assert_eq!(b.random_imp().drawn, drawn);
            let own = b.board(Some(&b.ability(&a).board));
            let sp = KEYS.map(|key| own.number(&format!("{key}.sp")));
            assert_eq!(sp, [2., 1.].map(|sp| (count > 0).then_some(sp)));
        }
    }
}

/// The owner is among those that its selector finds, but not among those that randomImp draws from.
#[test]
fn a_death_draws_one_of_several_others() {
    let (mut start, _, all) = crowd();
    let (_, operator, _) = both();
    // Among those that the operator blocks.
    let found = |b: &BattleController, own| {
        let mut b = b.clone();
        let a = bldsk(&mut b, own, "x-8");
        let selector = b.ability_selector(&a).unwrap();
        let near = b.selector_holds(&selector, operator);
        let found = b.find_targets(&selector).unwrap_or_default();
        (near && found.contains(&own) && found.len() > 2).then_some(found)
    };
    let own = (0..100).find_map(|_| {
        frames(&mut start, 10);
        let own = all.into_iter().filter(|&id| start.alive(id));
        own.into_iter().find(|&own| found(&start, own).is_some())
    });
    let own = own.unwrap();
    let mut chosen = Vec::new();
    for draws in 0..8 {
        let mut b = start.clone();
        for _ in 0..draws {
            b.random_imp().next();
        }
        let mut others = found(&b, own).unwrap();
        bldsk(&mut b, own, "x-8");
        others.retain(|&id| id != own);
        let mut expected = b.random_imp().clone();
        let ally = others[expected.range_int(0, others.len() as i32) as usize];
        let from = b.trace().unwrap().len();
        b.finish_me(operator, Reason::HpZero);
        assert_eq!(b.random_imp().drawn, expected.drawn);
        let new = KEYS.map(|key| made(&b, from, key));
        assert_eq!(new, [own, ally].map(|id| vec![b.instance_uid(id)]));
        chosen.push(ally);
    }
    chosen.dedup();
    assert!(chosen.len() > 1);
}
