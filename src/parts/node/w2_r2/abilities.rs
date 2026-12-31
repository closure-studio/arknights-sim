use super::*;
use crate::engine::{BlackboardValue as V, RangeOptions, ability::Channel};
use crate::entity::{AbilityRef, Assignment, Family, FinishReason};
use crate::stage::{AssetKind, prefab::shipped::Shipped};

fn mounted(
    b: &mut Battle,
    owner: Id,
    kind: AssetKind,
    key: &str,
    class: &str,
    board: Blackboard,
) -> AbilityRef {
    static SHIPPED: LazyLock<Shipped> = LazyLock::new(Shipped::open);
    let mut found = SHIPPED.ability_on(kind, key, class, &board).unwrap();
    b.unit_mut(owner).searches = Arc::new(found.searches);
    b.set_up_searches(owner);
    for spec in &mut found.specs {
        spec.active = true;
    }
    let a = b.make_abilities(owner, &found.specs).pop().unwrap();
    b.give_ability(
        &a,
        owner,
        &Assignment {
            family: Family::General,
            signal: None,
            board: Arc::new(board),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    b.attach_ability(&a, owner, false);
    a
}

mod a6;
mod b4;
mod b5;

#[path = "w2_r3.rs"]
mod w2_r3;

#[test]
fn trigger_ability_uses_the_fire_field_source_and_target() {
    let (key, event) = ("burn_s_2", Event::BuffStart);
    let loaded = read(key, event, &[], |_| {}).unwrap();
    let normal = loaded[key].lists[&event].clone();
    let checked = read(key, event, &[], |l| l[0]["_useCastResult"] = json!(true)).unwrap();
    for (field, invalid) in [
        ("_ownerType", json!("MISSING")),
        ("_targetType", json!("MISSING")),
        ("_castDirectly", json!(1)),
        ("_triggerHostAbility", json!(1)),
        ("_useFirstActiveAbility", json!(1)),
    ] {
        reject(key, event, field, |l| l[0][field] = invalid);
    }

    let (mut b, owner, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let skill_key = "skchr_firwhl_2";
    let board = skill(skill_key);
    let emit = mounted(
        &mut b,
        owner,
        AssetKind::Skill,
        skill_key,
        "RangedAttack",
        board.clone(),
    );
    let ranged = mounted(
        &mut b,
        owner,
        AssetKind::Character,
        "char_493_firwhl",
        "RangedAttackWithExtraActions",
        board.project("attack@"),
    );
    let find = |b: &Battle, key: &str| {
        b.shots()
            .into_iter()
            .filter_map(|p| p.lock(b))
            .find(|&id| &*b.shot(id).data.key == key)
    };
    let field = "projectile_chr_firwhl_s2_burn";
    for missile in [false, true] {
        let mut b = b.clone();
        if missile {
            b.cast_on_target(&ranged, Some(target), &b.ability_effects(&ranged));
            let shot = find(&b, "projectile_chr_firwhl_s2").unwrap();
            assert!(find(&b, field).is_none());
            b.reach(shot);
        } else {
            attach(&mut b, target, owner, key, board.clone());
        }
        assert_eq!(b.input_target(&emit), Some(target));
        assert!(find(&b, field).is_none());
        b.on_tick(|_, _| {});
        let shot = find(&b, field).expect("burn field after the cast pre-delay");
        assert_eq!(b.shot_source(shot), Some(owner));
        assert_eq!(
            b.shot(shot).life,
            Fp::from_float(board.number("projectile_life_time").unwrap())
        );
        assert_eq!(
            b.shot(shot).position,
            b.tile_point(b.root_tile(target).unwrap())
        );
    }

    let board = b.boards.insert(board);
    let mut s = b.snapshot();
    s.target = Some(target);
    assert!(!b.run_actions(&normal, Some(&board), BUFF, &mut s));
    s.source = Some(owner);
    b.ability_mut(&emit).cooldown.remaining = Fp::from(1);
    assert!(b.run_actions(&normal, Some(&board), BUFF, &mut s));
    assert!(!b.run_actions(&checked[key].lists[&event], Some(&board), BUFF, &mut s));
    assert_eq!(b.input_target(&emit), None);
    b.on_tick(|_, _| {});
    assert!(find(&b, field).is_none());
}

#[test]
fn mubow_resets_attack_without_casting_and_flame_can_keep_elapsed_time() {
    let key = "enemy_mubow_switch_back";
    for wait in [true, false] {
        let loaded = read(key, Event::BuffStart, &[], |l| {
            only(l, 1);
            l[0]["_waitFirstPeriod"] = json!(wait);
        })
        .unwrap();
        let (mut b, owner, _) = edited_neighbours(|r| r.templates.extend(loaded));
        let a = b.named_ability(owner, "Attack").unwrap();
        let active = b.ability(&a).cast.active;
        let period = b.cooldown(&a);
        assert!(period > Fp::default());
        b.ability_mut(&a).cooldown.remaining = period / Fp::from(2);
        attach(&mut b, owner, owner, key, Blackboard::default());
        assert_eq!(b.ability(&a).cast.active, active);
        assert_eq!(
            b.ability(&a).cooldown.remaining,
            if wait { period } else { Fp::default() }
        );
    }
    reject(key, Event::BuffStart, "_ownerType", |l| {
        only(l, 1);
        l[0]["_ownerType"] = json!("MISSING");
    });

    let key = "enemy_duspfr_flame[cd]";
    for (keep, left) in [(true, 2), (false, 4)] {
        let loaded = read(key, Event::BuffTrigger, &[], |l| {
            l[0]["_abilityName"] = json!("Attack");
            l[0]["_keepPassedTime"] = json!(keep);
        })
        .unwrap();
        let (mut b, owner, _) = edited_neighbours(|r| r.templates.extend(loaded));
        let a = b.named_ability(owner, "Attack").unwrap();
        let mut bb = Blackboard::default();
        bb.put("cooldown", V::Number(4.));
        attach(&mut b, owner, owner, key, bb);
        b.update_cooldown(&a, Fp::from(5), true, false);
        b.ability_mut(&a).cooldown.update(Fp::from(2));
        assert!(b.trigger_buffs(owner, &[key.into()], None, (false, true)));
        let timer = &b.ability(&a).cooldown;
        assert_eq!(
            (timer.period, timer.remaining),
            (Fp::from(4), Fp::from(left))
        );
    }
}

#[test]
fn ltsmer_interrupts_the_enemy_source_even_in_the_other_slot() {
    let key = "enemy_ltsmer_s_1[modify_sp]";
    let loaded = read(key, Event::BuffStart, &[], |l| only(l, 3)).unwrap();
    let list = loaded[key].lists[&Event::BuffStart].clone();
    let (base, owner, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let enemy = base.enemies().find(|&(id, _)| base.alive(id)).unwrap().0;
    let a = base
        .channel(enemy, Channel::Combat)
        .or_else(|| base.channel(enemy, Channel::Attack))
        .unwrap();
    for slot in [Channel::Attack, Channel::Combat] {
        for source in [enemy, owner] {
            let mut b = base.clone();
            b.enemy_mut(enemy).last_abilities = [None, None];
            b.enemy_mut(enemy).last_abilities[slot as usize] = Some(a.clone());
            b.start_casting(&a);
            let parent = attach(&mut b, owner, source, key, Blackboard::default());
            assert_eq!(b.ability(&a).cast.active, source != enemy);
            let mut s = b.snapshot();
            s.buff = Some(parent);
            assert_eq!(b.run_actions(&list, None, BUFF, &mut s), source == enemy);
        }
    }
    reject(key, Event::BuffStart, "_enemyFrom", |l| {
        only(l, 3);
        l[0]["_enemyFrom"] = json!("UNKNOWN");
    });
}

#[test]
fn duholy_interrupts_the_wrapper_once_and_releases_both_children() {
    let key = "enemy_dushdo_duholy_trigger";
    let event = Event::BuffFinish;
    let loaded = read(key, event, &[], |l| {
        *l = json!([l[0]["_succeedNodes"][2].take()])
    })
    .unwrap();
    let list = loaded[key].lists[&event].clone();
    let (mut b, owner, _) = edited_neighbours(|r| {
        r.templates.entry("empty".into()).or_default();
    });
    let a = mounted(
        &mut b,
        owner,
        AssetKind::Enemy,
        "enemy_1174_duholy",
        "ActiveAbilityWrapper",
        Blackboard::default(),
    );
    let parent = attach(&mut b, owner, owner, "empty", Blackboard::default());
    let mut s = b.snapshot();
    s.buff = Some(parent);
    b.start_casting(&a);
    assert!(b.spell_start(&a));
    let children = b.ability(&a).children.clone();
    assert_eq!(children.len(), 2);
    assert!(children.iter().all(|(c, _)| b.ability(c).attached));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.ability(&a).cast.reason, Some(FinishReason::Interrupted));
    assert!(children.iter().all(|(c, _)| !b.ability(c).attached));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    reject(key, event, "_useBlackboardCardUidAsOwner", |l| {
        l[0]["_succeedNodes"][2]["_useBlackboardCardUidAsOwner"] = json!(true)
    });
}

#[test]
fn bibeak_excludes_through_the_cast_and_clears_after_an_empty_search() {
    let event = Event::AbilityCastOnTarget;
    let key = "bibeak_s_1_throw_knif";
    let loaded = read(key, event, &[], |l| only(l, 0)).unwrap();
    let list = &loaded[key].lists[&event];
    let (mut base, owner, _) = edited_neighbours(|_| {});
    let enemies = |b: &Battle| {
        b.enemies()
            .map(|(id, _)| id)
            .filter(|&id| b.alive(id))
            .collect::<Vec<_>>()
    };
    while enemies(&base).len() < 2 {
        assert!(base.fixed_frame_cnt() < 3000);
        base.on_tick(|_, _| {});
    }
    let all = enemies(&base);
    let (main, other) = (all[0], all[1]);
    let at = base.ability_position(owner);
    let away = (at.0 + 5., at.1);
    for &id in &all {
        base.set_position(id, if id == main { at } else { away });
    }
    let a = mounted(
        &mut base,
        owner,
        AssetKind::Skill,
        "skchr_bibeak_1",
        "RangedAttack",
        skill("skchr_bibeak_1").project("ranged@"),
    );
    let selector = base.ability_selector(&a).unwrap();
    let mut bb = Blackboard::default();
    bb.put("ability_name", V::String("Ability_Throw_Knif".into()));
    let board = base.boards.insert(bb);
    base.ability_mut(&a).cooldown.make_ready();
    let check = selector.clone();
    base.ability_mut(&a).on_start = Some(Arc::new(move |b, a| {
        assert!(!b.validates(&check, main));
        assert_eq!(b.input_target(a), Some(other));
    }));
    for extra in [true, false] {
        let mut b = base.clone();
        if extra {
            b.set_position(other, at);
        }
        let mut s = b.snapshot();
        s.source = Some(owner);
        s.target = Some(main);
        assert!(b.run_actions(list, Some(&board), BUFF, &mut s));
        assert_eq!(b.input_target(&a), extra.then_some(other));
        assert!(b.validates(&selector, main));
    }
    reject(key, event, "_excludeTargetType", |l| {
        l[0]["_excludeTargetType"] = json!("OTHER")
    });
}
