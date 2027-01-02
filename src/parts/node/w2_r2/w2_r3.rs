use super::*;

#[path = "w2_r3_boards.rs"]
mod boards;
#[path = "w2_r3_grants.rs"]
mod grants;
#[path = "w2_r3_damage.rs"]
mod hits;

#[test]
fn duruin_checks_the_snapshot_grid_distance_at_finish() {
    let (key, e) = ("enemy_duruin[spawned]", Event::BuffFinish);
    let condition = |l: &mut Value| *l = json!([l[0]["_rightNodes"][0]["_conditionNode"]]);
    let loaded = read(key, e, &[], condition).unwrap();
    let list = &loaded[key].lists[&e];
    let (mut b, source, _) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let (x, y) = b.grid(source).center();
    let mut s = b.snapshot();
    b.enemy_mut(target).place((x + 1., y));
    s.source = Some(source);
    s.target = None;
    assert!(!b.run_actions(list, None, BUFF, &mut s));
    s.source = None;
    s.target = Some(target);
    assert!(!b.run_actions(list, None, BUFF, &mut s));
    s.source = Some(source);
    assert!(b.run_actions(list, None, BUFF, &mut s));
    for (dx, dy, want) in [
        (0., 0., false),
        (1., 0., true),
        (0., -1., true),
        (1., 1., false),
        (2., 0., false),
    ] {
        b.enemy_mut(target).place((x + dx, y + dy));
        assert_eq!(b.run_actions(list, None, BUFF, &mut s), want);
    }
    let unbounded = read(key, e, &[], |l| {
        condition(l);
        l[0]["_maxDist"] = json!(-1);
    })
    .unwrap();
    assert!(b.run_actions(&unbounded[key].lists[&e], None, BUFF, &mut s));
    reject(key, e, "_minDist", |l| {
        condition(l);
        l[0]["_minDist"] = json!(false);
    });
}

#[test]
fn duruin_finish_is_registered_for_all_four_directions() {
    let key = "enemy_duruin[spawned]";
    let loaded = read(key, Event::BuffFinish, &[], |_| {}).unwrap();
    assert_eq!(loaded[key].lists[&Event::BuffFinish].len(), 1);
}

#[test]
fn fthlgj_changes_the_route_and_an_explicit_board_mode_overrides_flight() {
    use crate::stage::map::MotionMode::{Fly, Walk};
    let (key, e) = ("enemy_fthlgj[passive_m2]", Event::BuffStart);
    let loaded = read(key, e, &[], |l| only(l, 1)).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, op, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    assert_eq!(b.enemy(enemy).path, Walk);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, enemy, enemy, key, Blackboard::default()));
    assert_eq!(b.enemy(enemy).path, Fly);
    let mut bb = Blackboard::default();
    bb.put("motion", V::Number(0.));
    let board = b.boards.insert(bb);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.enemy(enemy).path, Walk);
    s.buff = Some(attach(&mut b, op, op, key, Blackboard::default()));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    reject(key, e, "_motionMode", |l| {
        only(l, 1);
        l[0]["_motionMode"] = json!("OTHER")
    });
}

#[test]
fn override_effect_uses_the_parent_board_and_releases_the_child_effect() {
    use crate::engine::By;
    let (key, e) = ("override_effect", Event::BuffStart);
    let effect = "sensi_skill_02_emoji_01";
    let loaded = read(key, e, &["empty"], |l| {
        // 31B224C overwrites even a valid serialized key when the board is empty.
        l[0]["_buff"]["overrideEffectKey"] = json!(effect);
    })
    .unwrap();
    let (base, owner, from) = edited_neighbours(|r| r.templates.extend(loaded));
    for enabled in [true, false] {
        let mut b = base.clone();
        let mut bb = Blackboard::default();
        if enabled {
            bb.put("effect", V::String(effect.into()));
        }
        attach(&mut b, owner, from, key, bb);
        let child = b
            .enabled_buffs(owner, "buff_effect", By::Only(Some(from)))
            .next()
            .unwrap();
        assert_eq!(b.unit(owner).buffs.effects.contains_key(effect), enabled);
        b.remove_buff(child);
        b.finish_buffs(owner);
        assert!(b.unit(owner).buffs.effects.is_empty());
    }
    let err = read(key, e, &["empty"], |l| {
        l[0]["_effectKey"] = json!("not_indexed")
    })
    .err()
    .unwrap()
    .to_string();
    assert!(
        err.contains("_effectKey") && err.contains("effects/index.json"),
        "{err}"
    );
    // 31B21F8, 27A8720: a built-in skin has no pairs and keeps the key, the prefab of another is not read.
    let (key, e) = ("monstr_t_2[atk_spd_up][effect]", Event::BuffTrigger);
    let effect = "token_monstr_prosts_buff_01_2";
    let loaded = read(key, e, &["empty"], |l| {
        let node = crate::stage::prefab::shipped::pick(l, "CreateBuffWithOverrideEffect");
        let node = node.unwrap().clone();
        assert_eq!(node["_effectKey"], json!(effect));
        *l = json!([node]);
    })
    .unwrap();
    let list = loaded[key].lists[&e].clone();
    for (skin, kept) in [
        ("char_4179_monstr#2", true),
        ("char_4179_monstr@test#1", false),
    ] {
        let mut b = base.clone();
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, owner, from, "empty", Blackboard::default()));
        let mut bb = Blackboard::default();
        bb.put("skin_id", V::String(skin.into()));
        let board = b.boards.insert(bb);
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), kept);
        assert_eq!(b.unit(owner).buffs.effects.contains_key(effect), kept);
        assert_eq!(b.game().unwrap().checked_result().is_ok(), kept);
    }
}

#[test]
fn lemuen_trait_detaches_and_reattaches_once() {
    let key = "lemuen_mode_default";
    let loaded = crate::parts::node::w2_tests::templates(&[key], &Blackboard::default()).unwrap();
    let (mut b, owner, _) = edited_neighbours(|r| {
        let op = &mut r.squad[0];
        op.own_trait = vec![op.combat.modes[0].attack.unwrap()];
        r.templates.extend(loaded);
    });
    let a = b.unit(owner).parts[b.character_data(owner).own_trait[0].0].clone();
    for _ in 0..2 {
        let buff = attach(&mut b, owner, owner, key, Blackboard::default());
        assert!(b.ability(&a).attached);
        assert_eq!(
            b.unit(owner).attached.iter().filter(|x| **x == a).count(),
            1
        );
        b.remove_buff(buff);
        b.finish_buffs(owner);
        assert!(!b.ability(&a).attached);
    }
    reject(key, Event::BuffStart, "_targetType", |l| {
        l[0]["_targetType"] = json!("MISSING")
    });
}

#[test]
fn takila_searches_for_blockees_at_once_only_on_a_character() {
    let key = "takila_s_cast";
    let loaded = read(key, Event::BuffStart, &[], |_| {}).unwrap();
    let list = loaded[key].lists[&Event::BuffStart].clone();
    let (mut b, owner, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut s = b.snapshot();
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    // One call of two is over.
    let mut search = crate::engine::PeriodicTicker::waiting(2);
    assert!(!search.due());
    b.unit_mut(owner).block.search = search;
    let from = b.trace().unwrap().len();
    attach(&mut b, owner, owner, key, Blackboard::default());
    let rows = &b.trace().unwrap()[from..];
    let forced =
        |r: &crate::trace::Record| matches!(r.event, crate::trace::Event::Search { force: 1, .. });
    assert!(rows.iter().any(forced));
    // Next 3E6E8CC changes nothing while the period runs.
    assert!(b.unit_mut(owner).block.search.due());
    reject(key, Event::BuffStart, "_targetType", |l| {
        l[0]["_targetType"] = json!("MISSING")
    });
}

#[test]
fn toddi_casts_from_buff_source_onto_buff_owner() {
    let key = "toddi_s_2[damage]";
    let loaded = read(key, Event::BuffStart, &[], |l| only(l, 0)).unwrap();
    let list = loaded[key].lists[&Event::BuffStart].clone();
    let (mut b, owner, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let skill_key = "skchr_firwhl_2";
    let emit = mounted(
        &mut b,
        owner,
        AssetKind::Skill,
        skill_key,
        "RangedAttack",
        skill(skill_key),
    );
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.target = Some(target);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let mut bb = Blackboard::default();
    bb.put(
        "ability_name",
        V::String(b.ability(&emit).meta.name.to_string()),
    );
    attach(&mut b, target, owner, key, bb);
    assert_eq!(b.input_target(&emit), Some(target));
}

#[test]
fn miner_hook_assigns_only_selected_keys_before_cast() {
    let (key, event) = ("miner_archook_group_hook", Event::ProjectileHitTarget);
    let isolate = |l: &mut Value| *l = l[0]["_succeedNodes"].take();
    let loaded = read(key, event, &[], isolate).unwrap();
    let list = loaded[key].lists[&event].clone();
    let (mut b, owner, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let a = b.named_ability(owner, "Attack").unwrap();
    let mut bb = Blackboard::default();
    bb.put("ability_name", V::String("Attack".into()));
    bb.put("range_radius", V::Number(3.));
    bb.put("other", V::Number(9.));
    let bb = b.boards.insert(bb);
    let mut s = b.snapshot();
    s.target = Some(to);
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
    s.buff = Some(attach(&mut b, owner, owner, key, Blackboard::default()));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    let out = b.board(Some(&b.ability(&a).board));
    assert_eq!(out.number("range_radius"), Some(3.));
    assert!(!out.has("other"));
    reject(key, event, "_assignBBKeys", |l| {
        isolate(l);
        l[0]["_assignBBKeys"] = json!([1]);
    });
}

#[test]
fn nasti_switch_reads_the_live_board_and_resolves_source_independently() {
    let (key, e) = ("switch_mode_restart_fsm", Event::BuffStart);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let other = read(key, e, &[], |l| l[0]["_targetType"] = json!("BUFF_SOURCE")).unwrap();
    let (mut b, from, to) = edited_neighbours(|r| {
        for d in &mut r.squad {
            d.combat.modes.push(d.combat.modes[0].clone());
        }
        r.templates.extend(loaded);
    });
    let mut bb = Blackboard::default();
    bb.put("mode", V::Number(0.9));
    let buff = attach(&mut b, to, from, key, bb.clone());
    assert_eq!(b.unit(to).mode_index(), 0);
    let mut s = b.snapshot();
    s.target = Some(to);
    s.buff = Some(buff);
    bb.put("mode", V::Number(1.));
    let board = b.boards.insert(bb);
    assert!(b.run_actions(&other[key].lists[&e], Some(&board), BUFF, &mut s));
    assert_eq!((b.unit(from).mode_index(), b.unit(to).mode_index()), (1, 0));
    reject(key, e, "_targetType", |l| {
        l[0]["_targetType"] = json!("UNKNOWN")
    });
}

#[test]
fn mint_drags_an_enemy_towards_the_source_without_turning_it() {
    let (key, e) = ("mint_s_2[pull]", Event::BuffStart);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let dir = b.unit(enemy).direction;
    let [a, z] = [from, enemy].map(|id| b.root_position(id));
    let mut bb = Blackboard::default();
    bb.put("force", V::Number(3.));
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    attach(&mut b, enemy, from, key, bb);
    let (x, y) = b.enemy(enemy).forced.velocity;
    assert!(x * (a[0] - z[0]) + y * (a[1] - z[1]) > 0.);
    assert_eq!(b.unit(enemy).direction, dir);
    reject(key, e, "_source", |l| l[0]["_source"] = json!("MISSING"));
}

#[test]
fn mjcdog_finish_requires_a_card_uid_not_a_buff_owner() {
    let (key, e) = ("enemy_mjcdog_char[mark]", Event::BuffFinish);
    let loaded = read(key, e, &[], |l| only(l, 3)).unwrap();
    let list = &loaded[key].lists[&e];
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    let empty = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(list, Some(&empty), BUFF, &mut s));
    let mut bb = Blackboard::default();
    bb.put(
        "card_uid",
        V::String(b.character(owner).card_uid.to_string()),
    );
    let board = b.boards.insert(bb);
    assert!(b.run_actions(list, Some(&board), BUFF, &mut s));
    reject(key, e, "_readUIDFromInt", |l| {
        only(l, 3);
        l[0]["_readUIDFromInt"] = json!(1);
    });
}

#[test]
fn nasti_token_clears_linked_card_then_changes_only_its_category() {
    use crate::entity::card::{CardBuff, Lifetime, Policy, TokenData};
    let (key, e) = ("nasti_nstbld[refresh_deploy]", Event::OwnerFinish);
    let isolate = |l: &mut Value| *l = json!([l[0]["_succeedNodes"][1], l[0]["_succeedNodes"][2]]);
    let loaded = read(key, e, &[], isolate).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, host, token) = edited_neighbours(|r| r.templates.extend(loaded));
    let r = Arc::make_mut(&mut b.running_game().run);
    r.squad[1].linked = r.squad[0].member.card;
    r.squad[0].linked = r.squad[1].member.card;
    r.squad[1].token = Some(TokenData {
        no_tile_buff: false,
        policy: Policy::Default,
        side: crate::entity::BattleSide::Ally,
        infinite: false,
        recharge_once: false,
        hidden: false,
        ignore_excluded: false,
        initial: 1,
        rally: false,
        category: 1,
        rewrite: false,
        rewrite_all: false,
        height_only: false,
        height_by_self: false,
        allow_block: false,
        sync_sp: false,
        resource: false,
        trap: false,
        filter_tags: vec![],
        offset: crate::stage::GridPosition { row: 0, col: 0 },
    });
    let board = b.boards.insert(Blackboard::default());
    let c = b.card_of(host).unwrap();
    let owner = ObjectPtr::new(&b, token);
    b.card_mut(c).buffs.push(CardBuff {
        checker: None,
        key: "nasti_nstbld_m3456_exist".into(),
        board: Blackboard::default(),
        ratio: false,
        owner,
        stack_key: String::new(),
        advance: 0,
        uid: None,
        source: None,
        life: Lifetime::Permanent,
    });
    let mut s = b.snapshot();
    s.target = Some(host);
    assert!(!list.node(1).execute(&mut b, Some(&board), BUFF, &mut s));
    s.target = Some(token);
    s.buff = Some(attach(&mut b, token, host, key, Blackboard::default()));
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(b.card(c).buffs.is_empty());
    assert_eq!(b.character(token).category, 2);
    reject(key, e, "_category", |l| {
        isolate(l);
        l[1]["_category"] = json!("OTHER");
    });
}
