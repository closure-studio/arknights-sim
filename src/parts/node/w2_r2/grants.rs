use super::*;
use crate::engine::{Arg, BattleEvent, BlackboardValue as V, By, Listener};
use crate::entity::{Flag, Provider};
use std::sync::Mutex;

#[test]
fn wintim_only_finishes_on_real_hp_damage() {
    let key = "wintim_t_1";
    let event = Event::AppliedModifier;
    let loaded = read(key, event, &[], |_| {}).unwrap();
    let (mut base, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let buff = attach(&mut base, to, to, key, talent("char_4208_wintim", 2));
    let amount = Fp::from(10);
    for (is_damage, delta, ended) in [
        (true, -amount, true),
        (false, -amount, false),
        (true, -Fp::EN5, false),
    ] {
        let mut b = base.clone();
        let mut hit = if is_damage {
            damage(&b, from, to, amount)
        } else {
            Modifier::hp(-amount, ObjectPtr::new(&b, to))
        };
        hit.real_delta = delta;
        b.raise_modifier(event, to, &mut hit);
        assert_eq!(b.unit(to).buffs.is_marked(buff.uid), ended);
    }
    reject(key, event, "_damageType", |l| {
        l[0]["_damageType"] = json!("PURE")
    });
    reject(key, event, "_condType", |l| {
        l[1]["_condType"] = json!("NOT_ZERO")
    });
    reject(key, event, "_modifierTargetType", |l| {
        l[1]["_modifierTargetType"] = json!("ES")
    });
}

#[test]
fn cement_creates_the_requested_stack_then_loses_one_for_shield_damage() {
    let key = "cement_s_2";
    let def = "cement_s_2[def]";
    let mut loaded = read(key, Event::BuffStart, &["empty"], |l| only(l, 1)).unwrap();
    let after = read(key, Event::AppliedModifier, &[], |l| {
        l.as_array_mut().unwrap().truncate(2)
    })
    .unwrap();
    let list = after[key].lists[&Event::AppliedModifier].clone();
    Arc::make_mut(&mut loaded.get_mut(key).unwrap().lists).insert(Event::AppliedModifier, list);
    let (mut base, owner, attacker) = edited_neighbours(|r| r.templates.extend(loaded));
    base.remove_buff_by_key(owner, "moeshd_t_1[self]");
    let bb = skill("skchr_cement_2");
    let cnt = bb.int("cnt").unwrap();
    let stacks = |b: &Battle| b.stack_of(owner, def, By::Anyone, false);
    let mut zero = base.clone();
    let mut empty = bb.clone();
    empty.put("cnt", V::Number(0.));
    attach(&mut zero, owner, owner, key, empty);
    assert_eq!(stacks(&zero), 0);
    let parent = attach(&mut base, owner, owner, key, bb);
    assert_eq!(stacks(&base), cnt);
    for es in [0, 10] {
        let mut b = base.clone();
        b.unit_mut(owner).hp = Fp::from(1);
        b.unit_mut(owner).es = Fp::from(es);
        let mut hit = damage(&b, attacker, owner, Fp::from(10));
        hit.flags |= Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME;
        assert!(b.apply_modifier(owner, &mut hit, false));
        assert_eq!(b.unit(owner).hp, Fp::from(1));
        assert_eq!(stacks(&b), cnt - i32::from(es != 0));
        assert!(b.remove_buff(parent));
        assert_eq!(stacks(&b), 0);
    }
    reject(key, Event::BuffStart, "overrideType", |l| {
        only(l, 1);
        l[0]["_buff"]["overrideType"] = json!("MISSING");
    });
}

#[test]
fn cbagen_replaces_the_running_buffs_block_term() {
    let key = "enemy_cbagen_t_debuff_normal";
    let loaded = read(key, Event::BuffStart, &[], |_| {}).unwrap();
    let list = loaded[key].lists[&Event::BuffStart].clone();
    let (mut b, owner, from) = edited_neighbours(|r| r.templates.extend(loaded));
    let before = b.block_cnt(owner);
    let bb = enemy("enemy_1326_cbagen", "ReduceBlockCnt");
    let delta = bb.int("normal_block_cnt").unwrap();
    let buff = attach(&mut b, owner, from, key, bb);
    assert_eq!(b.block_cnt(owner), before + delta);
    let mut s = b.snapshot();
    s.buff = Some(buff);
    let board = b.unit(owner).buffs.board(buff.uid).unwrap().clone();
    for n in [delta, 0, delta] {
        b.write(Some(&board), "normal_block_cnt", V::Number(n as f32));
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.block_cnt(owner), before + n);
    }
    b.remove_buff(buff);
    assert_eq!(b.block_cnt(owner), before);
    reject(key, Event::BuffStart, "_formulaType", |l| {
        l[0]["_formulaType"] = json!("SCALE")
    });
}

#[test]
fn haak_draws_once_even_when_the_selected_stun_is_refused() {
    let key = "haak_t_1";
    let loaded = read(
        key,
        Event::BuffStart,
        &["empty", "haak_t_heal", "haak_t_atk"],
        |l| only(l, 1),
    )
    .unwrap();
    let (mut base, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    while base.random_imp().clone().range_int(0, 4) != 2 {
        base.random_imp().next();
    }
    let mut expected = base.random_imp().clone();
    expected.next();
    let next = expected.next();
    for immune in [false, true] {
        let mut b = base.clone();
        if immune {
            b.give_flags(to, Provider::Skill, &[Flag::AntiStatusResistable], true);
        }
        attach(&mut b, to, from, key, talent("char_225_haak", 0));
        assert_eq!(b.unit(to).stunned(), !immune);
        assert_eq!(b.random_imp().next(), next);
    }
    reject(key, Event::BuffStart, "_buffWithWeight", |l| {
        l[1]["_buffWithWeight"] = json!(true)
    });
}

#[test]
fn elysm_discounts_snipers_even_when_deployed() {
    let key = "modify_deck_cost_for_sniper";
    let bb = talent("char_401_elysm", 2);
    let delta = bb.int("value").unwrap();
    for sniper in [true, false] {
        let loaded = read(key, Event::BuffStart, &[], |l| {
            if !sniper {
                l[0]["_profession"] = json!("MEDIC");
            }
        })
        .unwrap();
        let (mut b, owner, ranger) = edited_neighbours(|r| r.templates.extend(loaded));
        let c = b.card_of(ranger).unwrap();
        assert!(!b.in_hand(c));
        let old = b.card_cost(c);
        let parent = attach(&mut b, owner, owner, key, bb.clone());
        assert_eq!(b.card_cost(c), old + if sniper { delta } else { 0 });
        b.remove_buff(parent);
        b.finish_buffs(owner);
        b.on_tick(|_, _| {});
        b.recompute_card(c);
        assert_eq!(b.card_cost(c), old);
    }
    reject(key, Event::BuffStart, "_profession", |l| {
        l[0]["_profession"] = json!("ASSASSIN")
    });
}

#[test]
fn muwork_finish_signals_a_token_only_without_the_target_mark() {
    let key = "multi_fortress_muwork[workg]";
    let loaded = read(key, Event::BuffFinish, &[], |_| {}).unwrap();
    let (base, owner, _) = edited_neighbours(|r| r.templates.extend(loaded));
    for marked in [false, true] {
        let mut b = base.clone();
        let mut bb = Blackboard::default();
        let token = "trap_202_muworkg";
        bb.put("token_key", V::String(token.into()));
        let buff = attach(&mut b, owner, owner, key, bb);
        if marked {
            b.add_buff(
                owner,
                Some(owner),
                Buff {
                    key: "multi_fortress_muwork[target]".into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                },
            )
            .unwrap()
            .unwrap();
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let listener: Listener = Arc::new(move |_, (_, arg)| log.lock().unwrap().push(arg));
        b.events
            .listen(BattleEvent::PredefinedLocation, false, &listener);
        b.remove_buff(buff);
        b.finish_buffs(owner);
        b.finish_buffs(owner);
        let expected = if marked {
            vec![]
        } else {
            vec![Arg::Location(token.into())]
        };
        assert_eq!(*seen.lock().unwrap(), expected);
    }
    reject(key, Event::BuffFinish, "_rechargeTiming", |l| {
        l[0]["_failNodes"][0]["_rechargeTiming"] = json!("LATER")
    });
}
