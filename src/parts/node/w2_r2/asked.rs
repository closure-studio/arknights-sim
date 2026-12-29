//! Nodes that only the recordings asked for.
use super::*;
use crate::engine::{BlackboardValue as V, BoardRef, action::ActionList};
use crate::entity::Attribute;

fn board(b: &mut Battle, entries: &[(&str, V)]) -> BoardRef {
    let entries = entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone()));
    b.boards.insert(entries.collect())
}

fn plain(b: &mut Battle, id: Id, source: Id) -> BuffId {
    let own = Buff {
        key: "own".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    b.add_buff(id, Some(source), own).unwrap().unwrap()
}

/// 3219C8C: sora S2 gives a share of her attack again only once that share is another one.
#[test]
fn a_share_of_an_attribute_is_given_again_only_when_it_is_another() {
    let (key, event) = ("atk_to_atk[final_addition]", Event::BuffTrigger);
    let loaded = read(key, event, &["empty"], |_| {}).unwrap();
    let list = loaded[key].lists[&event].clone();
    let own = read(key, event, &["empty"], |l| {
        l[0]["_useFirstDerivedBuff"] = json!(false);
        only(l, 0);
    })
    .unwrap()[key]
        .lists[&event]
        .clone();
    let (mut b, id, from) = edited_neighbours(|r| r.templates.extend(loaded));
    let share = board(&mut b, &[("atk", V::Number(0.5))]);
    let buff = attach(&mut b, id, from, key, Blackboard::default());
    let mut s = b.snapshot();
    (s.buff, s.source, s.target) = (Some(buff), Some(from), Some(id));
    let given = |b: &Battle| {
        let buffs = &b.unit(id).buffs;
        let new = buffs.derived(buff.uid, 0)?;
        assert_eq!(buffs.derived(buff.uid, 1), None);
        let terms = buffs.raw_terms(new.uid, Attribute::Atk)?;
        Some((new.uid, terms.final_addition))
    };
    let half = |b: &Battle| b.unit(from).atk() * Fp::from_float(0.5);
    // Nothing to compare with yet, then the same, and then another.
    assert!(b.run_actions(&list, Some(&share), BUFF, &mut s));
    let first = given(&b).unwrap();
    assert_eq!(first.1, half(&b));
    assert!(!b.run_actions(&list, Some(&share), BUFF, &mut s));
    assert_eq!(given(&b), Some(first));
    let raw = b.unit(from).atk() + Fp::from(10);
    b.overwrite_raw(from, Attribute::Atk, raw, true);
    assert!(b.run_actions(&list, Some(&share), BUFF, &mut s));
    let second = given(&b).unwrap();
    assert_ne!(second.0, first.0);
    assert_eq!(second.1, half(&b));
    // Its own terms: it leaves the attack alone, which is a share of nothing.
    let none = board(&mut b, &[]);
    assert!(!b.run_actions(&own, Some(&none), BUFF, &mut s));
    assert!(b.run_actions(&own, Some(&share), BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&own, Some(&share), BUFF, &mut s));
    for field in ["_sourceType", "_buffAttributeType", "_formulaType"] {
        reject(key, event, field, |l| l[0][field] = json!("UNKNOWN"));
    }
}

/// 319C70C: the ability has the value, the buff keeps it.
#[test]
fn a_buff_copies_an_entry_of_a_named_ability() {
    let (key, event) = ("oxi_t_1_attack_completed", Event::BuffStart);
    let copy = |name: &'static str| {
        let isolate = move |l: &mut Value| {
            only(l, 1);
            l[0]["_abilityName"] = json!(name);
        };
        read(key, event, &[], isolate).unwrap()[key].lists[&event].clone()
    };
    let (list, missing) = (copy("Attack"), copy("oxi_arcane"));
    let (mut b, id, _) = edited_neighbours(|_| {});
    let a = b.named_ability(id, "Attack").unwrap();
    let (from, entry) = (b.ability(&a).board.clone(), "arcane_idle_delay");
    let mut s = b.snapshot();
    let own = plain(&mut b, id, id);
    s.buff = Some(own);
    let to = b.unit(id).buffs.board(own.uid).unwrap().clone();
    assert!(!b.run_actions(&missing, None, BUFF, &mut s));
    assert!(!b.board(Some(&to)).has(entry));
    // A missing entry is a zero; a string stays one.
    for (value, copied) in [
        (None, V::Number(0.)),
        (Some(V::Number(1.5)), V::Number(1.5)),
        (Some(V::String("on".into())), V::String("on".into())),
    ] {
        if let Some(value) = value {
            b.write(Some(&from), entry, value);
        }
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.board(Some(&to)).get(entry), Some(&copied));
    }
    reject(key, event, "_assignedBlackboardKey", |l| {
        l[1]["_assignedBlackboardKey"] = json!(1)
    });
}

/// 3277E98: a hit counts as deadly at what is left of HP and shield, not below.
#[test]
fn a_hit_is_compared_with_the_hp_and_the_shield_that_are_left() {
    let (key, event) = ("enemy_sggem_t[polluted]", Event::TakeDamage);
    let gate = |edit: fn(&mut Value)| {
        let isolate = move |l: &mut Value| {
            *l = l[1]["_succeedNodes"].take();
            only(l, 0);
            edit(&mut l[0]);
        };
        read(key, event, &[], isolate).unwrap()[key].lists[&event].clone()
    };
    let shipped = gate(|_| {});
    let bare = gate(|n| n["_ignoreEs"] = json!(true));
    let ratio = gate(|n| n["_useMaxRatio"] = json!(true));
    let (mut b, id, from) = edited_neighbours(|_| {});
    let unit = b.unit_mut(id);
    (unit.hp, unit.es) = (Fp::from(100), Fp::from(20));
    let most = b.unit(id).max_hp();
    let half = board(&mut b, &[("ratio", V::Number(0.5))]);
    let mut s = b.snapshot();
    s.buff = Some(plain(&mut b, id, from));
    s.target = Some(id);
    let mut hits = |value: Fp, list: &ActionList| {
        s.modifier = damage(&b, from, id, value);
        b.run_actions(list, Some(&half), BUFF, &mut s)
    };
    for (list, limit) in [
        (&shipped, Fp::from(120)),
        (&bare, Fp::from(100)),
        (&ratio, most * Fp::from_float(0.5)),
    ] {
        assert!(hits(limit, list));
        assert!(!hits(limit - Fp::from(1), list));
    }
    // A cancelled one is never deadly.
    s.modifier = damage(&b, from, id, Fp::from(120));
    s.modifier.cancel(CancelReason::None);
    assert!(!b.run_actions(&shipped, Some(&half), BUFF, &mut s));
    reject(key, event, "_targetType", |l| {
        l[1]["_succeedNodes"][0]["_targetType"] = json!("LIFE_POINT")
    });
}

/// 32E5294: as many turns as the board says, each of which has to go on.
#[test]
fn a_counted_loop_gives_one_buff_a_turn_and_none_for_zero() {
    let (key, event) = ("enemy_sgcat[gems]", Event::BuffTrigger);
    let isolate = |l: &mut Value| *l = l[4]["_succeedNodes"].take();
    let loaded = read(key, event, &["empty"], isolate).unwrap();
    let list = loaded[key].lists[&event].clone();
    let stops = read(key, event, &["empty"], |l| {
        isolate(l);
        l[0]["_stopWhenPreviousSucceed"] = json!(true);
    })
    .unwrap()[key]
        .lists[&event]
        .clone();
    let (mut b, id, from) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut turns = |list: &ActionList, diff: Option<f32>| {
        let buff = attach(&mut b, id, from, key, Blackboard::default());
        let entries: Vec<_> = diff.map(|n| ("diff", V::Number(n))).into_iter().collect();
        let h = board(&mut b, &entries);
        let mut s = b.snapshot();
        (s.buff, s.source, s.target) = (Some(buff), Some(from), Some(id));
        let passed = b.run_actions(list, Some(&h), BUFF, &mut s);
        let buffs = &b.unit(id).buffs;
        let given = (0..).map_while(|i| buffs.derived(buff.uid, i)).count();
        (passed, given)
    };
    assert_eq!(turns(&list, Some(3.)), (true, 3));
    assert_eq!(turns(&list, Some(0.)), (true, 0));
    // `_loopCnt` without the entry.
    assert_eq!(turns(&list, None), (true, 0));
    assert_eq!(turns(&stops, Some(3.)), (false, 1));
}

/// 32E53BC: each turn first copies its pairs, and a pair without its source leaves what was there.
#[test]
fn a_mapped_loop_stops_at_the_pair_that_the_body_accepts() {
    let (key, event) = ("enemy_cnvlap[blink_check]", Event::BuffStart);
    let isolate = |l: &mut Value| {
        *l = l[2]["_succeedNodes"].take();
        only(l, 3);
    };
    let list = read(key, event, &[], isolate).unwrap()[key].lists[&event].clone();
    let (mut b, id, _) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    s.buff = Some(plain(&mut b, id, id));
    for (end, result, location) in [(1., false, "b"), (2., false, "b"), (9., true, "b")] {
        let h = board(
            &mut b,
            &[
                ("end", V::Number(end)),
                ("k0", V::Number(0.)),
                ("l0", V::String("a".into())),
                ("k1", V::Number(1.)),
                ("l1", V::String("b".into())),
                ("k2", V::Number(2.)),
            ],
        );
        assert_eq!(
            b.run_actions(&list, Some(&h), BUFF, &mut s),
            result,
            "{end}"
        );
        let out = b.board(Some(&h));
        assert_eq!(out.text("location"), Some(location));
        assert_eq!(out.number("index"), Some(end.min(2.)));
    }
    reject(key, event, "source", |l| {
        isolate(l);
        l[0]["_keyMappingList"][0]["mapping"][0]["source"] = json!(1);
    });
}

/// 333B4EC: only a source, or the leave to have none, lets the list go on.
#[test]
fn a_shake_without_a_source_ends_the_list() {
    let (key, event) = ("dslily_shake", Event::BuffStart);
    let shipped = read(key, event, &[], |_| {}).unwrap()[key].lists[&event].clone();
    let free = read(key, event, &[], |l| l[0]["_allowNoSource"] = json!(true)).unwrap()[key].lists
        [&event]
        .clone();
    let (mut b, id, _) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    for (source, passes) in [(Some(id), true), (None, false)] {
        s.source = source;
        assert_eq!(b.run_actions(&shipped, None, BUFF, &mut s), passes);
        assert!(b.run_actions(&free, None, BUFF, &mut s));
    }
    reject(key, event, "_allowNoSource", |l| {
        l[0]["_allowNoSource"] = json!("no")
    });
}
