use super::*;

#[test]
fn erob_steal_keeps_negative_zero_unless_a_bound_replaces_it() {
    let t = template("enemy_erob_steal_energy");
    let raw = &t["eventToActions"]["ON_BUFF_START"][5]["_failNodes"][2];
    assert_eq!(raw["_inputKey"], "real_count");
    let (mut b, _, _, mut s) = owner();
    let h = b.global_board(0);
    b.write(Some(&h), "steal", V::Number(-1.));
    for (field, operand, input, expected) in [
        (None, 0., 0., -0.0_f32),
        (Some("_addParamKey"), 0., 0., -0.),
        (Some("_minusParamKey"), -0., 0., -0.),
        (Some("_addParamKey"), 3., 1., 2.),
        (Some("_minusParamKey"), 3., 1., -4.),
        (Some("_minValueKey"), 0., 0., 0.),
        (Some("_maxValueKey"), 0., 0., 0.),
        (Some("_dividedParamKey"), 2., 4., -2.),
        (Some("_dividedParamKey"), 0., 4., 4.),
    ] {
        let mut action = raw.clone();
        if let Some(key) = field {
            action[key] = json!("param");
        }
        let list = load(json!([action])).unwrap();
        b.write(Some(&h), "param", V::Number(operand));
        b.write(Some(&h), "real_count", V::Number(input));
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        let actual = b.board(Some(&h)).number("real_count").unwrap();
        assert_eq!(actual.to_bits(), expected.to_bits(), "{field:?} {operand}");
    }
}

#[test]
fn bbrain_split_needs_a_live_mark_source_and_does_not_change_the_original_hit() {
    use crate::entity::DamageType;
    let action = node(
        "enemy_bbrain[damage_split]",
        "DamageSplitToBuffKeySources",
        "_attackType",
    );
    let (mut b, id, first, mut s) = owner();
    let second = moving_enemy(&mut b);
    let h = b.global_board(0);
    b.write(Some(&h), "damage_resistance", V::Number(0.5));
    s.modifier = Modifier::hp(Fp::from(-40), ObjectPtr::new(&b, id));
    s.modifier.damage = Some(DamageType::Physical);
    assert!(!b.run_actions(&action, Some(&h), BUFF, &mut s));
    for from in [first, second, first] {
        b.add_buff(
            id,
            Some(from),
            crate::engine::Buff {
                key: "mark_bbrain[damage_split_target]".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    }
    let before = [first, second].map(|id| b.unit(id).hp);
    assert!(b.run_actions(&action, Some(&h), BUFF, &mut s));
    assert_eq!(s.modifier.value(), Fp::from(40));
    assert_eq!(
        [first, second].map(|id| b.unit(id).hp),
        before.map(|hp| hp - Fp::from(10))
    );
}

#[test]
fn etlchi_summons_on_the_named_selector_with_two_different_buff_sources() {
    use crate::engine::ability::Channel;
    use crate::stage::prefab::shipped::scheduler_nodes;
    let mut list = Vec::new();
    let (mut b, id, other) = edited_neighbours(|run| {
        list = scheduler_nodes(
            &[("SummonEnemiesOnAttackRange", "etlchi_s3[to_enemy]")],
            run,
        );
    });
    let a = b.channel(id, Channel::Attack).unwrap();
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, other, id));
    let h = b.global_board(0);
    b.write(
        Some(&h),
        "enemy_key",
        V::String("enemy_1000_gopro_2".into()),
    );
    let mut searches = crate::entity::Searches::default();
    let slot = crate::stage::prefab::shipped::shipped_selector(
        "enemy/enemy_10018_sgrobh",
        4076890490566790541,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let sel = b.unit(id).selectors[slot.0].clone();
    b.reset_selector(&sel, &b.targeting(&a), None);
    b.ability_mut(&a).selector = Some(sel);
    let before = b.tables().of_type(true).len();
    assert!(!b.run_actions(&list[0], Some(&h), BUFF, &mut s));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "SelectEnemy".into();
    // A global range always contains the source tile, even when the target is elsewhere.
    let expected = b.grid(other);
    assert_ne!(expected, b.grid(id));
    assert!(b.run_actions(&list[0], Some(&h), BUFF, &mut s));
    let summoned = b.tables().of_type(true)[before];
    assert_eq!(b.cursor(b.main_cursor(summoned)).data.start, expected);
    for (key, from) in [("entlec_a[life_manager]", other), ("entlec_effect", id)] {
        assert!(
            b.enabled_buffs(summoned, key, By::Only(Some(from)))
                .next()
                .is_some(),
            "{key}"
        );
    }
}

#[test]
fn etlchi_tests_the_modifier_targets_prop_class_and_current_mode() {
    let mut raw = row("etlchi_t_1[steal]", "IsPropLikeEnemy");
    let checked = checked_node(raw.clone(), "_CheckIsInPropLikeState");
    raw["_CheckIsInPropLikeState"] = json!(false);
    let class_only = load(json!([raw])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    s.modifier.target = Some(ObjectPtr::new(&b, id));
    assert!(!b.run_actions(&class_only, None, BUFF, &mut s));
    b.unit_mut(id).class = crate::stage::prefab::shipped::enemy_class("enemy/enemy_1292_duskld");
    for mode in [0, 1] {
        b.unit_mut(id).mode = mode;
        assert!(b.run_actions(&class_only, None, BUFF, &mut s));
        assert_eq!(b.run_actions(&checked, None, BUFF, &mut s), mode == 1);
    }
}

#[test]
fn cliff_timer_only_reset_requires_the_active_skill() {
    use crate::stage::{GameData, PrefabData, Run};
    let action = node(
        "enemy_cliff_blink",
        "ReInitEnemySkillCoolDown",
        "_checkSkillActive",
    );
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let run = Run::load(&data, "act28side_08", &prefabs, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let route = b
        .stage()
        .routes
        .level
        .iter()
        .flatten()
        .next()
        .unwrap()
        .clone();
    let id = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1546_cliff",
            route,
            &Default::default(),
        )
        .unwrap();
    let i = b.find_enemy_skill(id, "MarkStunAttack_S2", false).unwrap();
    if let Some(mode) = b.enemy(id).skills[i].spec.mode {
        b.unit_mut(id).mode = mode;
    }
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let h = b.global_board(0);
    for on in [false, true] {
        let skill = &mut b.enemy_mut(id).skills[i];
        skill.on = on;
        skill.timer.remaining = Fp::from(3);
        skill.used = 2;
        assert_eq!(b.run_actions(&action, Some(&h), BUFF, &mut s), on);
        assert_eq!(b.enemy(id).skills[i].timer.ready(), on);
        assert_eq!(b.enemy(id).skills[i].used, 2);
    }
    let mut raw = row("enemy_cliff_blink", "ReInitEnemySkillCoolDown");
    raw["_onlyResetCD"] = json!(false);
    let init = load(json!([raw])).unwrap();
    assert!(b.run_actions(&init, Some(&h), BUFF, &mut s));
    let skill = &b.enemy(id).skills[i];
    assert_eq!(skill.used, 0);
    assert_eq!(skill.timer.remaining, Fp::from_float(skill.spec.initial));
}

#[test]
fn ash_interrupt_finds_an_inactive_ability_and_ignores_interrupt_result() {
    let action = node(
        "ash_s_2[interrupt]",
        "InterruptCharacterAbility",
        "_charFrom",
    );
    let (mut b, owner, _, mut s) = owner();
    let a = b
        .unit(owner)
        .attached
        .iter()
        .find(|a| !b.ability(a).meta.name.is_empty())
        .unwrap()
        .clone();
    let name = b.ability(&a).meta.name.to_string();
    b.activate_ability(&a, false);
    let h = b.global_board(0);
    assert!(!b.run_actions(&action, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "ability_name", V::String(name));
    assert!(b.run_actions(&action, Some(&h), BUFF, &mut s));
    assert!(!b.ability(&a).cast.active);
}

#[test]
fn cjdoor_uses_the_registered_tile_then_sets_position_without_turning() {
    let read = node(
        "enemy_cjdoor_direction",
        "AssignRootTileToBB",
        "_targetType",
    );
    let jump = node(
        "enemy_cjdoor_teleport",
        "ForceSetToTilePosition",
        "_disableCurrentStillPull",
    );
    let (mut b, op, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    let at = b.grid(op);
    let h = b.global_board(0);
    s.buff = Some(attach(&mut b, id, op));
    let start = b.grid(id);
    assert_ne!(start, at);
    let face = b.unit(id).face_to;
    b.enemy_mut(id).registered = None;
    assert!(!b.run_actions(&read, Some(&h), BUFF, &mut s));
    b.enemy_mut(id).registered = Some(at);
    assert!(b.run_actions(&read, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("col"), Some(at.col));
    b.remove_board_key(&h, "row");
    assert!(!b.run_actions(&jump, Some(&h), BUFF, &mut s));
    assert_eq!(b.grid(id), start);
    b.write(Some(&h), "row", V::Number(at.row as f32));
    assert!(b.run_actions(&jump, Some(&h), BUFF, &mut s));
    assert_eq!(b.enemy(id).map_position(), at.center());
    assert_eq!(b.unit(id).face_to, face);
}

#[test]
fn roland_only_writes_a_cardinal_grid_difference() {
    let action = node(
        "roland_rabbtr_dir_set",
        "AssignRelativeDirectionToBB",
        "_sourceType",
    );
    let (mut b, id, _, mut s) = owner();
    let source = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, id, source));
    let h = b.boards.insert(Blackboard::default());
    let (x, y) = b.grid(id).center();
    for (dx, dy, want) in [
        (0., 2., Some(0)),
        (2., 0., Some(1)),
        (0., -2., Some(2)),
        (-2., 0., Some(3)),
        (-2., 1., None),
        (0., 0., None),
    ] {
        b.set_position(source, (x + dx, y + dy));
        b.write(Some(&h), "direction", V::Number(-1.));
        assert_eq!(
            b.run_actions(&action, Some(&h), BUFF, &mut s),
            want.is_some()
        );
        assert_eq!(b.board(Some(&h)).int("direction"), Some(want.unwrap_or(-1)));
    }
}

#[test]
fn roland_idle_reset_requires_a_character_not_a_turn() {
    let reset = node(
        "roland_rabbtr_dir_ctrl[reset]",
        "TryResetCharacterFaceIdleDirection",
        "_target",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    b.set_direction(id, 1);
    b.unit_mut(id).face_to = (-1., 0.);
    s.buff = Some(attach(&mut b, id, id));
    assert!(b.run_actions(&reset, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, (1., 0.));
    assert!(b.run_actions(&reset, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&reset, None, BUFF, &mut s));
}

#[test]
fn play_bgm_requires_the_snapshot_source_and_a_string() {
    let action = node(
        "play_bgm_when_buff_finish",
        "PlayBGM",
        "_needSourceStateRunning",
    );
    let (mut b, _, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "bgm", V::Number(1.));
    assert!(!b.run_actions(&action, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "bgm", V::String("1".into()));
    assert!(b.run_actions(&action, Some(&h), BUFF, &mut s));
    s.source = None;
    assert!(!b.run_actions(&action, Some(&h), BUFF, &mut s));
}
