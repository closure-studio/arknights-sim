use super::*;
use crate::engine::{Buff, BuffEvent, Spawn, SpawnResult};
use crate::stage::{AssetKind, GridPosition};

pub(in crate::parts::node) fn prefab_node(kind: AssetKind, key: &str, name: &str) -> Value {
    let rows: Vec<Value> =
        serde_json::from_str(LEVEL_INPUTS.asset_record(kind, key).unwrap()).unwrap();
    let raw = rows
        .iter()
        .flat_map(|r| r[2].as_array().unwrap())
        .find_map(|v| v[0].as_str().filter(|s| s.contains(name)))
        .unwrap();
    pick(&serde_json::from_str(raw).unwrap(), name)
        .unwrap()
        .clone()
}

#[test]
fn r4_b6_dhele_requires_the_projectile_tile_even_with_a_source() {
    let raw = prefab_node(
        AssetKind::Projectile,
        "projectile_enemy_dhele_enhance",
        "Act31SideAddAreaPollute",
    );
    let list = checked_node(raw, "_useSnapshotTile");
    let (mut b, _, wall) = crate::parts::env::pollute::tests::polluted(|_| {});
    let h = b.boards.insert(Blackboard::default());
    let mut s = b.snapshot();
    s.source = Some(wall);
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    let road = GridPosition { row: 3, col: 5 };
    s.tile = Some(road);
    let before = b.water_value(road, true).unwrap();
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    for _ in 0..100 {
        b.on_tick(|_, _| {});
    }
    assert_eq!(b.water_value(road, true), Some(before + 10));
}

#[test]
fn a4_peacok_rolls_once_and_returns_the_selected_action_result() {
    let raw = prefab_node(AssetKind::Skill, "skchr_peacok_2", "RandomAction");
    let list = checked_node(raw, "_probKey");
    let (mut base, owner, mut s) = w3_r3::deployed("char_159_peacok", 1, 3);
    // Leave only Success attached so the two real TriggerAbilityUseSelector calls differ.
    let failure = base.named_ability(owner, "Failure").unwrap();
    base.detach_ability(&failure);
    assert!(base.named_ability(owner, "Success").is_some());
    for prob in [0., 1.] {
        let mut b = base.clone();
        let mut expected = b.random_imp().clone();
        let hit = expected.dice(prob).hit;
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "prob", V::Number(prob));
        assert_eq!(
            b.run_actions(&list, Some(&h), crate::engine::action::FROM_ABILITY, &mut s),
            hit
        );
        assert_eq!(b.random_imp().next(), expected.next());
    }
}

pub(in crate::parts) fn deploy(character: &str, skill: i32) -> (Battle, InstanceId, Spawn) {
    use crate::stage::{GameData, Input, Member, Run};
    let input = Input {
        squad: vec![Member {
            card: 0x8000_0003,
            character: character.into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        ..Input::default()
    };
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.record_trace();
    b.start_game(run.into());
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let card = b
        .find_card(crate::engine::PlayerSide::Default, input.squad[0].card)
        .unwrap();
    let SpawnResult::Succeeded(Some(owner)) =
        b.spawn_card(card, GridPosition { row: 4, col: 5 }, 2, how)
    else {
        panic!("host did not deploy");
    };
    (b, owner, how)
}

fn crab(skill: i32) -> (Battle, InstanceId, InstanceId, Snapshot) {
    let (mut b, owner, how) = deploy("char_452_bstalk", skill);
    let card = b.token_card(owner).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("rally point did not deploy");
    };
    for _ in 0..45 {
        b.on_tick(|_, _| {});
    }
    assert!(b.is_rally(token));
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.buff = Some(attach(&mut b, owner, owner));
    (b, owner, token, s)
}

#[test]
fn a6_necras_counts_only_the_sources_linked_non_predefined_tokens() {
    let list = node("necras_t_1", "AssignTokenCntToBB", "_useTargetHost");
    let (mut b, _, token, mut s) = crab(0);
    let board = b.boards.insert(Blackboard::default());
    for (predefined, expected) in [(false, 1.), (true, 0.)] {
        b.character_mut(token).predefined = predefined;
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(
            b.board(Some(&board)).number("current_token_cnt"),
            Some(expected)
        );
    }
}

#[test]
fn a6_dorothy_token_triggers_the_hosts_attack_stack_only_while_linked() {
    let list = node(
        "doroth_token[withdraw]",
        "TriggerHostsBuffsByKeys",
        "_isEnemy",
    );
    let (mut b, host, how) = deploy("char_4048_doroth", 1);
    let card = b.token_card(host).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("mine did not deploy");
    };
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, token, host));
    let has_stack = |b: &Battle| {
        b.enabled_buffs(host, "doroth_t_2[atk]", By::Anyone)
            .next()
            .is_some()
    };
    assert!(!has_stack(&b));
    let mut unlinked = b.clone();
    unlinked.character_mut(token).card_uid = u32::MAX;
    assert!(!unlinked.run_actions(&list, None, BUFF, &mut s));
    assert!(!has_stack(&unlinked));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(has_stack(&b));
}

#[test]
fn a4_bstalk_heal_token_rejects_reentry_from_the_modifier_not_the_event_target() {
    let list = node("bstalk_s_1", "HealToken", "_ignoreHealFree");
    let (mut b, owner, token, mut s) = crab(0);
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "effect", V::String("common_heal_hit_01".into()));
    b.unit_mut(token).hp = Fp::from(1);
    s.target = Some(token);
    s.modifier = Modifier::heal(Fp::from(1), None, ObjectPtr::new(&b, token));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(token).hp, Fp::from(1));
    s.modifier.target = Some(ObjectPtr::new(&b, owner));
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(token).hp, b.unit(token).max_hp());
}

#[test]
fn a4_bstalk_finish_buff_only_reaches_linked_tokens() {
    let key = "bstalk_s_2[finish]";
    let loaded = templates(&[key, "bstalk_s_2_token[finish]"], &Blackboard::default()).unwrap();
    let list = loaded[key].lists[&BuffEvent::BuffFinish].clone();
    let (mut base, owner, token, mut s) = crab(1);
    std::sync::Arc::make_mut(&mut base.running_game().run)
        .templates
        .extend(loaded);
    let grant = base
        .add_buff(
            token,
            Some(owner),
            Buff {
                key: "bstalk_s_2[def_up]".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap();
    let h = base.boards.insert(Blackboard::default());
    for predefined in [false, true] {
        let mut b = base.clone();
        b.character_mut(token).predefined = predefined;
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(
            b.enabled_buffs(token, "bstalk_s_2[def_up]", By::Anyone)
                .next()
                == Some(grant),
            predefined
        );
    }
}

#[test]
fn a4_bstalk_selector_shuffles_only_orthogonal_neighbours_of_own_rally() {
    let (mut b, owner, token, _) = crab(1);
    let sel = b
        .unit(owner)
        .selectors
        .iter()
        .find(|r| b.selector(r).class.finds_tiles())
        .unwrap()
        .clone();
    let pick = |b: &mut Battle| {
        let mut tiles = [(3, 4), (2, 4), (2, 3), (3, 3), (3, 5)]
            .map(|(row, col)| GridPosition { row, col })
            .to_vec();
        b.selector(&sel)
            .class
            .clone()
            .post_filter_tiles(b, &sel, &mut tiles);
        tiles
    };
    let mut expected = [(2, 4), (3, 3), (3, 5)].map(|(row, col)| GridPosition { row, col });
    let mut rng = b.random_imp().clone();
    rng.shuffle(&mut expected, 3);
    assert_eq!(pick(&mut b), expected);
    assert_eq!(b.random_imp().next(), rng.next());
    b.character_mut(token).card_uid += 1;
    assert!(pick(&mut b).is_empty());
}

#[test]
fn a4_hdbell_tile_selector_keeps_the_farthest_strictly_forward_tile() {
    let (mut b, owner, _) = deploy("char_4170_hdbell", 0);
    let s = b
        .unit(owner)
        .selectors
        .iter()
        .find(|s| b.selector(s).class.finds_tiles())
        .unwrap()
        .clone();
    let pick = |b: &mut Battle| {
        let mut tiles = [(4, 5), (3, 5), (2, 5), (1, 4), (5, 5)]
            .map(|(row, col)| GridPosition { row, col })
            .to_vec();
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(b, &s, &mut tiles);
        tiles
    };
    assert_eq!(pick(&mut b), [GridPosition { row: 2, col: 5 }]);
    b.set_direction(owner, 0);
    assert_eq!(pick(&mut b), [GridPosition { row: 5, col: 5 }]);
}

#[test]
fn a4_hdbell_born_copies_values_and_stop_checks_the_board_direction() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::{Aim, ProjectileEvent};
    use crate::stage::prefab::shipped::Shipped;
    let key = "projectile_chr_hdbell_s2_logic";
    // A one-draw effect makes success observable separately from the node result.
    let mut shipped = Shipped::open();
    shipped.effects(&["hdbell_skill_trail_01_end"]);
    let data = shipped.projectile(key).unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    b.face_to(owner, (1., 0.), true, false);
    assert_eq!(b.unit(owner).direction, 3);
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: Aim::Fixed([5., 3., 0.]),
            target: Aim::Fixed([1., 3., 0.]),
        })
        .unwrap();
    let board = b.shot(shot).payload.board.clone();
    assert_eq!(b.board(Some(&board)).int("direction"), Some(1));
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.projectile = Some(shot);
    let mut copy = prefab_node(AssetKind::Projectile, key, "AssignBBForProjectile");
    copy["_blackboardKeys"] = json!(["direction", "missing", "text"]);
    let copy = checked_node(copy, "_blackboardKeys");
    let input = b.boards.insert(Blackboard::default());
    b.write(Some(&input), "text", V::String("kept".into()));
    b.write(Some(&input), "direction", V::Number(3.));
    assert!(b.run_actions(&copy, Some(&input), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).text("text"), Some("kept"));
    assert_eq!(b.board(Some(&board)).int("direction"), Some(3));
    let end = b.shot(shot).payload.actions[ProjectileEvent::Stop as usize].clone();
    let mut rng = b.random_trivial().clone();
    assert!(b.run_actions(&end, Some(&board), BUFF, &mut s));
    rng.range_float(0., 1.);
    b.write(Some(&board), "direction", V::Number(4.));
    assert!(!b.run_actions(&end, Some(&board), BUFF, &mut s));
    assert_eq!(b.random_trivial().next(), rng.next());
    s.projectile = None;
    assert!(!b.run_actions(&copy, Some(&input), BUFF, &mut s));
    let mut assign = prefab_node(AssetKind::Projectile, key, "AssignDirectionToBB");
    assign["_useFaceLOrR"] = json!(false);
    let assign = checked_node(assign, "_useFaceLOrR");
    assert!(b.run_actions(&assign, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).int("direction"), Some(3));
}

#[test]
fn a4_hdbell_sweeps_before_arrival_and_updates_scale_on_stop() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_hdbell_s2_logic")
        .unwrap();
    let (base, owner, _) = edited_neighbours(|_| {});
    let attack = base.unit(owner).modes[0].attack.clone().unwrap();
    let original = base.ability(&attack).board.clone();
    for (delta, cap) in [(0.5, 1.75), (-0.5, 0.25)] {
        let mut b = base.clone();
        for (key, n) in [
            ("init_atk_scale", 1.),
            ("delta_atk_scale", delta),
            ("max_atk_scale", cap),
        ] {
            b.write(Some(&original), key, V::Number(n));
        }
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed([5., 3., 0.]),
                target: Aim::Fixed([1., 3., 0.]),
            })
            .unwrap();
        let board = b.shot(shot).payload.board.clone();
        let scale = |b: &Battle| b.board(Some(&board)).number("append_atk_scale");
        assert_eq!(scale(&b), Some(1.));
        assert_eq!(b.board(Some(&original)).number("append_atk_scale"), None);
        for col in [4, 3] {
            let tile = b.tile_mut(GridPosition { row: 3, col });
            tile.passable |= MotionMode::Walk.bit();
            tile.highland = false;
        }
        let mut blocked = b.clone();
        blocked.tile_mut(GridPosition { row: 3, col: 4 }).highland = true;
        blocked.common_tick_shot(shot, Fp::from(1));
        assert_eq!(blocked.instance_uid(shot), 0);
        assert_eq!(scale(&blocked), Some(1. + delta));
        b.common_tick_shot(shot, Fp::from(1));
        assert_ne!(b.instance_uid(shot), 0);
        assert_eq!(scale(&b), Some(cap));
    }
}

#[test]
fn blizzard_pushes_the_snapshot_enemy_in_the_selected_cardinal_direction() {
    let mut raw = row("blizzard_s[knockback_right]", "KnockBackWithDirection");
    let right = checked_node(raw.clone(), "_direction");
    let (mut base, source, _, mut s) = owner();
    let enemy = moving_enemy(&mut base);
    s.target = Some(enemy);
    let board = base.boards.insert(Blackboard::default());
    let run = |list: &ActionList, force, direction| {
        let mut b = base.clone();
        b.write(Some(&board), "force", V::Number(force));
        b.write(Some(&board), "direction", V::Number(direction));
        let ok = b.run_actions(list, Some(&board), BUFF, &mut s.clone());
        (ok, b.enemy(enemy).forced.velocity)
    };
    let (ok, (x, y)) = run(&right, 3., 2.);
    assert!(ok && x > 0. && y == 0.);
    assert_eq!(run(&right, -10., 2.), (false, (0., 0.)));
    raw["_useDirectionFromBlackboard"] = json!(true);
    let from_board = checked_node(raw, "_directionKey");
    assert_eq!(run(&from_board, 3., 2.), (true, (0., -x)));
    assert_eq!(run(&from_board, 3., 4.), (false, (0., 0.)));
    s.target = Some(source);
    assert!(!base.run_actions(&right, Some(&board), BUFF, &mut s));
}

#[test]
fn a4_hdbell_knockback_uses_current_direction_and_optional_turn() {
    let mut raw = row(
        "char_hdbell_s1_knock_back",
        "KnockBackWithCharacterDirection",
    );
    let (mut base, source, _, mut s) = owner();
    let enemy = moving_enemy(&mut base);
    s.buff = Some(attach(&mut base, enemy, source));
    base.unit_mut(source).direction = 1;
    base.face_to(enemy, (1., 0.), true, false);
    let board = base.boards.insert(Blackboard::default());
    base.write(Some(&board), "force", V::Number(3.));
    for keep in [false, true] {
        raw["_dontChangeFaceByDirection"] = json!(keep);
        let list = checked_node(raw.clone(), "_dontChangeFaceByDirection");
        let mut b = base.clone();
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        let (x, y) = b.enemy(enemy).forced.velocity;
        assert!(x > 0. && y == 0.);
        assert_eq!(b.unit(enemy).left, !keep);
        let mut b = base.clone();
        b.write(Some(&board), "force", V::Number(-10.));
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.enemy(enemy).forced.velocity, (0., 0.));
    }
}
