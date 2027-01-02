use super::*;
use crate::entity::Element;

#[test]
fn ascln_only_passes_a_cancelled_modifier_of_the_requested_reason() {
    let (key, e) = ("ascln_s_3[self]", Event::TakeDamage);
    let loaded = read(key, e, &[], |l| only(l, 0)).unwrap();
    let check = loaded[key].lists[&e].node(0);
    let (mut b, from, to) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    for why in [CancelReason::Miss, CancelReason::HitFailed] {
        s.modifier = damage(&b, from, to, Fp::from(1));
        assert!(s.modifier.cancel(why));
        assert_eq!(
            check.execute(&mut b, None, BUFF, &mut s),
            why == CancelReason::HitFailed
        );
        assert_eq!(s.modifier.cancel_reason(), why);
    }
    let none = read(key, e, &[], |l| {
        only(l, 0);
        l[0]["_reason"] = json!("NONE");
    })
    .unwrap();
    let gate = none[key].lists[&e].node(0);
    s.modifier = damage(&b, from, to, Fp::from(1));
    assert!(!gate.execute(&mut b, None, BUFF, &mut s));
    s.modifier.set_value(Fp::from(0));
    assert!(gate.execute(&mut b, None, BUFF, &mut s));
    reject(key, e, "_reason", |l| {
        only(l, 0);
        l[0]["_reason"] = json!("INVALID");
    });
}

#[test]
fn agoat2_heals_each_element_from_the_live_stack_without_a_source() {
    let (key, e) = ("agoat2_t_1", Event::BuffTrigger);
    let loaded = read(key, e, &[], |l| only(l, 1)).unwrap();
    let list = loaded[key].lists[&e].clone();
    assert_eq!(list.purpose(), 8);
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut bb = talent("char_1016_agoat2", 1);
    bb.put("ep_heal_ratio", V::Number(0.5));
    bb.put("dynamic", V::Number(400.));
    let buff = attach(&mut b, to, from, key, bb.clone());
    let board = b.boards.insert(bb.clone());
    let mut s = b.snapshot();
    s.source = None;
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    s.buff = Some(buff);
    let hp = b.unit(to).hp;
    let scale = Fp::from_float(bb.number("heal_scale").unwrap());
    for (count, expected) in [(2., Fp::from(400) * scale), (-2., Fp::from(0))] {
        b.write(Some(&board), "stack_cnt", V::Number(count));
        let before = Fp::from(100);
        for kind in [Element::Water, Element::Fire] {
            b.unit_mut(to).ep.set(kind, before);
        }
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), count > 0.);
        for kind in [Element::Water, Element::Fire] {
            assert_eq!(b.unit(to).ep.left(kind), before + expected);
        }
        assert_eq!(b.unit(to).hp, hp);
    }
    reject(key, e, "_scaleUpKeys", |l| {
        only(l, 1);
        l[0]["_scaleUpKeys"][1] = json!(1);
    });
}

#[test]
fn apply_element_heal_also_advertises_the_ep_heal_purpose() {
    let key = "ep_heal_when_trigger";
    let mut bb = Blackboard::default();
    bb.put("ep_heal_ratio", V::Number(1.));
    let loaded = crate::parts::node::w2_tests::templates(&[key], &bb).unwrap();
    assert_eq!(loaded[key].lists[&Event::BuffTrigger].purpose(), 8);
}

#[test]
fn anger_ticks_use_the_accumulator_not_elapsed_time() {
    let (key, e) = ("ep_break_anger_enemy", Event::BuffTrigger);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let data = Log::load(|log| {
        BuffTable::new(Path::new("data/gamedata")).entry(
            User {
                log,
                file: Path::new("data/gamedata/buff_table.json"),
                path: key,
            },
            key,
            &Blackboard::default(),
            |_, _| {},
        )
    })
    .unwrap();
    let (mut b, from, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let to = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let mut bb = data.join(&Blackboard::default());
    bb.put("anger_damage_accum", V::Number(0.));
    let buff = b
        .create_buff((to, Some(from)), &data, bb, None, None)
        .unwrap();
    let board = b.unit(to).buffs.board(buff.uid).unwrap().clone();
    b.overwrite_raw(to, crate::engine::Attribute::MaxHp, Fp::from(4000), true);
    b.unit_mut(to).hp = Fp::from(4000);
    for value in [290, 420] {
        let hp = b.unit(to).hp;
        b.trigger_buff(buff);
        let attack = AttackInfo::new(Fp::from(value), DamageType::Element, Fp::from(1));
        assert_eq!(hp - b.unit(to).hp, b.unit(to).calculate(&attack, None));
        assert_eq!(b.board(Some(&board)).int("dynamic"), Some(0));
    }
    reject(key, e, "_elementDamageType", |l| {
        l[1]["_elementDamageType"] = json!("FIRE")
    });
}

#[test]
fn dslily_and_acelem_select_static_and_live_elements() {
    let (key, e) = ("dslily_attack[damage]", Event::BuffTrigger);
    let loaded = read(key, e, &[], |l| only(l, 2)).unwrap();
    let dynamic = "enemy_acelem[parasitic][ep]";
    let other = read(dynamic, Event::BuffStart, &[], |_| {}).unwrap();
    let list = other[dynamic].lists[&Event::BuffStart].clone();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut bb = Blackboard::default();
    bb.put("ep_damage_ratio", V::Number(0.25));
    let buff = attach(&mut b, to, from, key, bb.clone());
    let board = b.boards.insert(bb);
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    s.buff = Some(buff);
    let before = b.unit(to).ep.left(Element::Sanity);
    b.unit_mut(to).ep.set(Element::Sanity, before);
    let l = b.running_game().run.templates[key].lists[&e].clone();
    assert!(b.run_actions(&l, Some(&board), BUFF, &mut s));
    assert_eq!(
        before - b.unit(to).ep.left(Element::Sanity),
        b.unit(from).atk() * Fp::from_float(0.25)
    );
    b.overwrite_raw(
        to,
        crate::engine::Attribute::EpResistance,
        Fp::from(50),
        true,
    );
    for element in [Element::Water, Element::Dark] {
        b.write(
            Some(&board),
            "element_type",
            V::Number(element as u8 as f32),
        );
        b.unit_mut(to).ep.set(element, before);
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(
            before - b.unit(to).ep.left(element),
            b.unit(to).resisted_element(Fp::from(1000))
        );
    }
    s.target = None;
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    reject(key, e, "_elementDamageType", |l| {
        only(l, 2);
        l[0]["_elementDamageType"] = json!("INVALID");
    });
}

#[test]
fn dslily_bound_cache_uses_the_launch_side_only_after_the_source_is_gone() {
    let (key, e) = ("dslily_attack[damage]", Event::BuffTrigger);
    let templates = read(key, e, &[], |l| only(l, 2)).unwrap();
    let list = &templates[key].lists[&e];
    let (mut b, from, to) = edited_neighbours(|_| {});
    let mut slot = None;
    let node = list.shared(0);
    let bound = list.with(&node, node.bind_hit(&mut b, &mut slot).unwrap());
    b.preprocess_actions(&bound, Some(from));
    let atk = b.unit(from).atk();
    let before = b.unit(to).ep.left(Element::Sanity);
    let mut s = b.snapshot();
    s.target = Some(to);
    let mut bb = Blackboard::default();
    bb.put("ep_damage_ratio", V::Number(0.25));
    let bb = b.boards.insert(bb);
    b.unit_mut(from).side = crate::entity::BattleSide::Enemy;
    assert!(!b.run_actions(&bound, Some(&bb), BUFF, &mut s));
    b.unit_mut(to).side = crate::entity::BattleSide::Enemy;
    assert!(b.run_actions(&bound, Some(&bb), BUFF, &mut s));
    assert_eq!(
        before - b.unit(to).ep.left(Element::Sanity),
        atk * Fp::from_float(0.25)
    );
    let mut other = b.clone();
    other.preprocess_actions(&bound, None);
    assert!(!other.run_actions(&bound, Some(&bb), BUFF, &mut s));
    assert!(b.run_actions(&bound, Some(&bb), BUFF, &mut s));
}

#[test]
fn dsuply_uses_the_first_active_stack_and_keeps_zero_on_reentry() {
    let (key, e) = ("enemy_dsuply_t[aura]", Event::CalculateDamage);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut bb = Blackboard::default();
    bb.put("ep_damage_ratio", V::Number(0.25));
    let board = b.boards.insert(bb.clone());
    let mut s = b.snapshot();
    s.target = Some(to);
    s.buff = Some(attach(&mut b, from, from, key, bb));
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    b.add_buff(
        from,
        Some(from),
        Buff {
            key: "enemy_dsuply_t[attr_buff]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    b.remove_board_key(&board, "ep_damage_ratio");
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    let before = b.unit(to).ep.left(Element::Dark);
    b.write(Some(&board), "ep_damage_ratio", V::Number(0.25));
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(
        before - b.unit(to).ep.left(Element::Dark),
        b.unit(from).atk() * Fp::from_float(0.25)
    );
}

#[test]
fn aegiret_uses_damage_value_and_mberry_reduces_the_ep_hit() {
    let (key, e) = ("aegiret_s_1[ally]", Event::AfterOutputDamage);
    let loaded = read(key, e, &[], |l| only(l, 1)).unwrap();
    let (resist, event) = ("mberry_s_2", Event::ApplyingModifier);
    let other = read(resist, event, &[], |l| only(l, 1)).unwrap();
    let (mut b, from, to) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    s.modifier = damage(&b, from, to, Fp::from(100));
    s.modifier.real_delta = Fp::from(60);
    let mut bb = Blackboard::default();
    bb.put("ep_damage_ratio", V::Number(0.25));
    bb.put("ep_damage_resistance", V::Number(0.5));
    let bb = b.boards.insert(bb);
    let before = b.unit(to).ep.left(Element::Fire);
    assert!(b.run_actions(&loaded[key].lists[&e], Some(&bb), BUFF, &mut s));
    assert_eq!(before - b.unit(to).ep.left(Element::Fire), Fp::from(25));
    assert_eq!(s.modifier.value(), Fp::from(100));
    s.modifier.set_value(Fp::from(0));
    assert!(!b.run_actions(&loaded[key].lists[&e], Some(&bb), BUFF, &mut s));
    s.modifier = b.element_damage(Fp::from(100), Element::Dark, Some(from), to);
    assert!(b.run_actions(&other[resist].lists[&event], Some(&bb), BUFF, &mut s));
    assert_eq!(s.modifier.value(), Fp::from(50));
    s.modifier.set_value(Fp::from(0));
    assert!(!b.run_actions(&other[resist].lists[&event], Some(&bb), BUFF, &mut s));
    reject(key, e, "_elementType", |l| {
        l[1]["_elementType"] = json!("INVALID")
    });
    reject(resist, event, "_elementType", |l| {
        l[1]["_filterElementType"] = json!(true)
    });
}

#[test]
fn glaze_scales_between_min_and_max_and_crow_replaces_damage() {
    let (key, e) = ("glaze_e_trait", Event::OutputDamage);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let other = read("crow_s_2", e, &[], |l| only(l, 1)).unwrap();
    let (mut b, from, to) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    s.modifier = damage(&b, from, to, Fp::from(100));
    let mut bb = Blackboard::default();
    bb.put("damage_scale", V::Number(0.5));
    bb.put("max_dist", V::Number(2.));
    let bb = b.boards.insert(bb);
    let list = &loaded[key].lists[&e];
    assert!(b.run_actions(list, Some(&bb), BUFF, &mut s));
    assert_eq!(s.modifier.value(), Fp::from(125));
    b.write(Some(&bb), "min_dist", V::Number(1.));
    assert!(b.run_actions(list, Some(&bb), BUFF, &mut s));
    assert_eq!(s.modifier.value(), Fp::from(125));
    s.modifier.apply_way = 2;
    s.modifier.attack_type = 4;
    let list = &other["crow_s_2"].lists[&e];
    assert!(b.run_actions(list, None, BUFF, &mut s));
    assert_eq!(s.modifier.origin_atk(), b.unit(from).atk());
    assert_eq!((s.modifier.apply_way, s.modifier.attack_type), (2, 4));
    s.modifier.source = None;
    assert!(!b.run_actions(list, None, BUFF, &mut s));
    reject(key, e, "_sourceType", |l| {
        l[0]["_sourceType"] = json!("MISSING")
    });
}

#[test]
fn rupture_updates_the_baseline_even_on_a_jump_and_never_charges_twice() {
    let key = "rupture";
    let loaded = crate::parts::node::w2_tests::templates(&[key], &Blackboard::default()).unwrap();
    let list = loaded[key].lists[&Event::BuffTrigger].clone();
    let (mut b, from, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let to = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.enemy_mut(to).travel.distance = 10.;
    let mut bb = Blackboard::default();
    bb.put("value", V::Number(10.));
    let buff = attach(&mut b, to, from, key, bb);
    let board = b.unit(to).buffs.board(buff.uid).unwrap().clone();
    let mut s = b.snapshot();
    s.buff = Some(buff);
    let hp = b.unit(to).hp;
    for (distance, cost) in [(15., 0), (19., 40), (19., 40)] {
        b.enemy_mut(to).travel.distance = distance;
        b.run_actions(&list, Some(&board), BUFF, &mut s);
        assert_eq!(hp - b.unit(to).hp, Fp::from(cost));
    }
    b.remove_buff(buff);
    b.finish_buffs(to);
    assert_eq!(hp - b.unit(to).hp, Fp::from(40));
    reject(key, Event::BuffStart, "_attackType", |l| {
        l[0]["_attackType"] = json!("INVALID")
    });
}

#[test]
fn bgarmn_sets_the_fraction_not_the_absolute_hp() {
    let (key, e) = ("trap_bgarmn[sync_hp_from_trap]", Event::BuffStart);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let (mut b, from, to) = edited_neighbours(|_| {});
    b.unit_mut(from).hp = b.unit(from).max_hp() / Fp::from(2);
    let mut s = b.snapshot();
    s.target = Some(to);
    let list = &loaded[key].lists[&e];
    assert!(!b.run_actions(list, None, BUFF, &mut s));
    s.source = Some(from);
    assert!(b.run_actions(list, None, BUFF, &mut s));
    assert_eq!(b.unit(to).hp, b.unit(to).max_hp() / Fp::from(2));
    reject(key, e, "_source", |l| l[0]["_source"] = json!("INVALID"));
}

#[test]
fn sensi_aoe_heal_requires_an_indexed_effect() {
    let (key, e) = ("sensi_s_2[tick_heal]", Event::BuffTrigger);
    let loaded = read(key, e, &[], |l| {
        l[0]["_healEffectKey"] = json!("sensi_skill_02_emoji_01")
    })
    .unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut bb = Blackboard::default();
    bb.put("tick_heal_scale", V::Number(0.25));
    let buff = attach(&mut b, to, from, key, bb.clone());
    b.unit_mut(to).hp = Fp::from(10);
    let mut s = b.snapshot();
    s.buff = Some(buff);
    let bb = b.boards.insert(bb);
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert!(b.unit(to).hp > Fp::from(10));
    reject(key, e, "_createEffect", |l| {
        l[0]["_healEffectKey"] = json!("MISSING")
    });
}
