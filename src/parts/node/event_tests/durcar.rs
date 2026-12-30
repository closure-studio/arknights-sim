use super::*;
use crate::stage::GridPosition as Grid;

#[test]
fn durcar_turn_requires_a_directional_character_and_visits_its_tile_before_the_end() {
    let name = "EnemyDurcarChangeDirection";
    let car = node(
        "enemy_durcar_change_direction",
        name,
        "_endPosOffsetAlongDirection",
    );
    let fish = node("fish_normal_direction_exec", name, "_routeCanFallInHole");
    let (mut b, owner, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, owner, enemy));
    let start = b.grid(owner);
    let hole = Grid {
        col: start.col - 1,
        ..start
    };
    let end = Grid {
        col: start.col - 2,
        ..start
    };
    b.unit_mut(owner).direction = 3;
    b.tile_mut(hole).kinds |= 2;
    b.tile_mut(Grid {
        col: start.col - 3,
        ..start
    })
    .passable = 0;
    assert!(b.character(owner).build_condition.need_specify_direction);
    let mut no_turn = b.clone();
    no_turn
        .character_mut(owner)
        .build_condition
        .need_specify_direction = false;
    assert!(!no_turn.run_actions(&car, None, BUFF, &mut s));
    for (list, target) in [(&car, end), (&fish, hole)] {
        let mut copy = b.clone();
        assert!(copy.run_actions(list, None, BUFF, &mut s));
        let route = &copy.cursor(copy.main_cursor(enemy)).data;
        assert_eq!(route.end, target);
        assert_eq!(route.checkpoints.len(), 2);
        assert_eq!(route.checkpoints[0].position, start);
        assert_eq!(route.checkpoints[0].reach_offset, (0., 0.));
        assert_eq!(route.checkpoints[1].position, target);
        assert_eq!(route.checkpoints[1].reach_offset, (-0.5, 0.));
    }
    b.tile_mut(start).passable = 0;
    assert!(b.run_actions(&car, None, BUFF, &mut s));
    assert_eq!(b.cursor(b.main_cursor(enemy)).data.end, start);
}

#[test]
fn durcar_board_turn_uses_the_enemy_origin_and_case_sensitive_direction() {
    let list = node(
        "enemy_arctxi_direct",
        "EnemyDurcarChangeDirection",
        "_setDirectByBB",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let board = b.boards.insert(Blackboard::default());
    let board = Some(&board);
    b.write(board, "direction", V::String("up".into()));
    assert!(!b.run_actions(&list, board, BUFF, &mut s));
    b.write(board, "direction", V::String("UP".into()));
    assert!(b.run_actions(&list, board, BUFF, &mut s));
    let steps = &b.cursor(b.main_cursor(enemy)).data.checkpoints;
    assert_eq!(steps[0].position, b.grid(enemy));
    assert_eq!(steps[1].reach_offset, (0., 0.5));
}

#[test]
fn garage_dispatches_the_source_direction_to_the_shipped_mark_list() {
    let mut defs = templates(&["garage_mark_direction", "empty"], &Blackboard::default()).unwrap();
    let actions = defs["garage_mark_direction"].lists[&crate::engine::BuffEvent::BuffStart].clone();
    let (mut b, source, owner) = edited_neighbours(|run| run.templates.append(&mut defs));
    let board = b.boards.insert(Blackboard::default());
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, owner, source));
    for (dir, key) in ["up", "right", "down", "left"].iter().enumerate() {
        let mut copy = b.clone();
        copy.unit_mut(source).direction = dir as u8;
        assert!(copy.run_actions(&actions, Some(&board), BUFF, &mut s));
        let name = format!("enemy_durcar_mark[{key}]");
        assert!(
            copy.enabled_buffs(owner, &name, By::Anyone)
                .next()
                .is_some()
        );
    }
    let switch = actions.node(2);
    s.buff = None;
    assert!(!switch.execute(&mut b, Some(&board), BUFF, &mut s));
}

#[test]
fn garage_scans_from_the_next_tile_and_summons_on_a_single_offset_move() {
    let raw = token_projectile::prefab_node(
        crate::stage::AssetKind::Token,
        "trap_080_garage",
        "TrapGarageSummonEnemy",
    );
    let list = checked_node(raw, "_motionMode");
    let (mut b, host, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let board = Some(&board);
    b.write(board, "enemy_key", V::String("enemy_1000_gopro_2".into()));
    s.target = None;
    assert!(!b.run_actions(&list, board, BUFF, &mut s));
    s.target = Some(host);
    b.unit_mut(host).direction = 3;
    let start = b.grid(host);
    let next = Grid {
        col: start.col - 1,
        ..start
    };
    let beyond = Grid {
        col: start.col - 2,
        ..start
    };
    b.tile_mut(start).passable = 0;
    b.tile_mut(next).cost = 1;
    b.tile_mut(beyond).passable = 0;
    for (pass, end) in [(0, start), (1, next)] {
        let mut copy = b.clone();
        copy.tile_mut(next).passable = pass;
        let before = copy.tables().of_type(true).len();
        assert!(copy.run_actions(&list, board, BUFF, &mut s));
        let id = copy.tables().of_type(true)[before];
        assert_eq!(copy.enemy(id).host_uid, copy.instance_uid(host));
        let route = &copy.cursor(copy.main_cursor(id)).data;
        assert_eq!((route.start, route.end), (start, end));
        assert!(route.every_checkpoint);
        assert_eq!(route.checkpoints.len(), 1);
        assert_eq!(route.checkpoints[0].position, end);
        assert_eq!(route.checkpoints[0].reach_offset, (-0.5, 0.));
    }
}

#[test]
fn minima_draws_before_testing_the_selected_key_but_not_without_a_target() {
    let mut raw = row("enemy_minima_dot", "CreateRandomEffect");
    let list = checked_node(raw.clone(), "_effectKeys");
    let (mut b, _, _, mut s) = owner();
    let mut expected = b.random_imp().clone();
    let choice = expected.range_int(0, 4) as usize;
    let next = expected.next();
    let mut copy = b.clone();
    assert!(copy.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(copy.random_imp().next(), next);
    raw["_effectKeys"][choice] = json!("");
    let empty = load(json!([raw])).unwrap();
    let mut copy = b.clone();
    assert!(!copy.run_actions(&empty, None, BUFF, &mut s));
    assert_eq!(copy.random_imp().next(), next);
    raw["_effectKeys"][choice] = json!("not_indexed");
    assert!(
        load(json!([raw]))
            .unwrap_err()
            .to_string()
            .contains("_effectKeys")
    );
    s.buff = None;
    let before = b.random_imp().drawn;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.random_imp().drawn, before);
}

#[test]
fn ltrock_tests_enemy_body_direction_with_optional_board_override() {
    let mut raw =
        template("ltrock_effect_large")["eventToActions"]["ON_BUFF_FINISH"][0]["_conditionNode"]
            .clone();
    let up = checked_node(raw.clone(), "_direction");
    raw["_useBB"] = json!(true);
    let board_dir = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let board = b.boards.insert(Blackboard::default());
    let board = Some(&board);
    b.unit_mut(enemy).direction = 0;
    assert!(b.run_actions(&up, board, BUFF, &mut s));
    assert!(b.run_actions(&board_dir, board, BUFF, &mut s));
    b.unit_mut(enemy).direction = 1;
    assert!(!b.run_actions(&up, board, BUFF, &mut s));
    b.write(board, "direction", V::Number(1.));
    assert!(b.run_actions(&board_dir, board, BUFF, &mut s));
    assert!(!b.run_actions(&up, board, BUFF, &mut s));
}

#[test]
fn ltrock_requires_exact_live_mask_and_a_snapshot_tile() {
    let mut raw = row("ltrock_hit[tile]", "CheckTileOptions");
    let check = checked_node(raw.clone(), "_advancedBuildableMask");
    let repair = checked_node(
        token_projectile::prefab_node(
            crate::stage::AssetKind::Token,
            "trap_119_rdrepair",
            "CheckTileOptions",
        ),
        "_advancedBuildableMask",
    );
    raw["_ignoreAdvancedBuildableMask"] = json!(true);
    let ignore = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let at = b.grid(id);
    s.tile = Some(at);
    b.tile_mut(at).conditions = 1;
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    b.tile_mut(at).conditions |= 32;
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    assert!(!b.run_actions(&repair, None, BUFF, &mut s));
    b.tile_mut(at).conditions = 32;
    assert!(b.run_actions(&repair, None, BUFF, &mut s));
    assert!(b.run_actions(&ignore, None, BUFF, &mut s));
    s.tile = None;
    assert!(!b.run_actions(&ignore, None, BUFF, &mut s));
}

#[test]
fn durcar_checks_overlap_on_both_diagonal_axes_and_ltrock_exempts_only_exact_holes() {
    let name = "EnemyDurcarCheckOverlapWithHighland";
    let car = node("enemy_durcar_suicide", name, "_ignoreHole");
    let rock = node("ltrock_boom_trigger", name, "_ignoredAdvancedBuildMask");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    for row in 2..=3 {
        let tile = b.tile_mut(Grid { row, col: 3 });
        tile.passable = 3;
        tile.cost = 1;
    }
    let side = Grid { row: 2, col: 4 };
    let corner = Grid { row: 3, col: 4 };
    b.tile_mut(side).passable = 3;
    b.tile_mut(side).cost = 1;
    b.tile_mut(corner).passable = 0;
    b.tile_mut(corner).conditions = 32;
    b.set_position(enemy, (3.36, 2.34));
    assert!(!b.run_actions(&car, None, BUFF, &mut s));
    b.set_position(enemy, (3.36, 2.36));
    assert!(b.run_actions(&car, None, BUFF, &mut s));
    assert!(!b.run_actions(&rock, None, BUFF, &mut s));
    b.tile_mut(corner).conditions |= 1;
    assert!(b.run_actions(&rock, None, BUFF, &mut s));
    b.set_position(enemy, (3.36, 2.));
    assert!(!b.run_actions(&car, None, BUFF, &mut s));
    b.tile_mut(side).passable = 0;
    assert!(b.run_actions(&car, None, BUFF, &mut s));
}
