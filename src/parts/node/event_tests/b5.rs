use super::*;

#[test]
fn cliff_timer_only_reset_requires_the_active_skill() {
    use crate::stage::{GameData, PrefabData, Run};
    let action = node(
        "enemy_cliff_blink",
        "ReInitEnemySkillCoolDown",
        "_checkSkillActive",
    );
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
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
