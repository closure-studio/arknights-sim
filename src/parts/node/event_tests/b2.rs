use super::*;
use crate::engine::{SelectorRef, ability::Channel};
use crate::stage::prefab::shipped::shipped_selector;

fn equip(b: &mut Battle, id: InstanceId) -> SelectorRef {
    let mut searches = crate::entity::Searches::default();
    let slot = shipped_selector(
        "enemy/enemy_10021_vtcar",
        2019701310075945276,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let sel = b.unit(id).selectors[slot.0].clone();
    let a = b.channel(id, Channel::Attack).unwrap();
    b.reset_selector(&sel, &b.targeting(&a), None);
    sel
}

#[test]
fn equipment_occupies_its_root_until_finish_and_blocks_a_second_pick() {
    let events = &template("enemy_vtmstr_equip_tr")["eventToActions"];
    let born = checked_node(events["ON_OWNER_POST_BORN"][0].clone(), "_addition");
    let finish = checked_node(events["ON_OWNER_FINISH"][0].clone(), "_blackboardKey");
    let (mut b, id, other, mut s) = owner();
    let sel = equip(&mut b, id);
    let at = b.grid(id);
    s.tile = Some(b.grid(other));
    let available = |b: &mut Battle| {
        let mut tiles = vec![at];
        b.selector(&sel)
            .class
            .clone()
            .post_filter_tiles(b, &sel, &mut tiles);
        !tiles.is_empty()
    };
    assert!(available(&mut b));
    let mut raised = b.clone();
    raised.tile_mut(at).highland = true;
    raised.tile_mut(at).buildable = 0;
    assert!(available(&mut raised));
    assert!(b.run_actions(&born, None, BUFF, &mut s));
    assert_eq!(b.tile(at).board.int("act37side_equip"), Some(1));
    assert!(!available(&mut b));
    assert!(b.run_actions(&finish, None, BUFF, &mut s));
    assert!(available(&mut b));
    s.buff = None;
    assert!(!b.run_actions(&born, None, BUFF, &mut s));
    assert_eq!(b.tile(at).board.int("act37side_equip"), Some(0));
    b.tile_mut(at).board.put("act37side_equip", V::Number(0.9));
    assert!(available(&mut b));
    b.add_buff(
        id,
        Some(id),
        crate::engine::Buff {
            key: "enemy_vtmstr_equip_char[mark]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    assert!(!available(&mut b));
}

#[test]
fn b2_excu2_uses_remaining_progress_at_the_zero_boundary() {
    let list = node("excu2_t_1", "CheckSkillRemainingProgress", "_condType");
    let (mut b, id, mut s) = values::with_skill();
    for (progress, pass) in [(1, false), (0, true)] {
        b.skill_mut(id).state.locked_progress = Some(Fp::from(progress));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), pass);
    }
}

#[test]
fn b2_parrot_and_cledub_count_from_the_last_checkpoint() {
    let name = "CheckEnemyWhetherReachedSomeCheckPoint";
    let parrot = node("parrot_m1_t[ThrowTrigger]", name, "_backToFront");
    let dead = node("cledub_m2_t[dead_tri]", name, "_indexBbKey");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let at = b.main_cursor(enemy);
    let mut data = (*b.cursor(at).data).clone();
    data.checkpoints.clear();
    data.move_and_wait(1.);
    b.reconstruct_route(enemy, data.end, data.checkpoints);
    let board = b.global_board(0);
    b.cursor_mut(at).index = 1;
    assert!(!b.run_actions(&parrot, None, BUFF, &mut s));
    b.cursor_mut(at).index = 2;
    assert!(b.run_actions(&parrot, None, BUFF, &mut s));
    assert!(!b.run_actions(&dead, Some(&board), BUFF, &mut s));
    b.write(Some(&board), "dead_index", V::Number(1.));
    assert!(b.run_actions(&dead, Some(&board), BUFF, &mut s));
}

#[test]
fn b2_lpeopl_only_recognizes_the_current_wait() {
    let list = node(
        "lpeopl_t[move_next_tri]",
        "CheckEnemyCurrentCheckpoint",
        "_checkpointTypes",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let at = b.main_cursor(enemy);
    let mut data = (*b.cursor(at).data).clone();
    data.checkpoints.clear();
    data.move_and_wait(1.);
    b.reconstruct_route(enemy, data.end, data.checkpoints);
    for (index, pass) in [(0, false), (1, true), (2, false)] {
        b.cursor_mut(at).index = index;
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), pass);
    }
}

#[test]
fn b2_frtuna_zeroes_scale_without_cancelling_damage() {
    let mut raw = row("frtuna_fire[atk_scale]", "SetAtkScaleZero");
    let list = checked_node(raw.clone(), "_filterApplyWay");
    raw["_filterApplyWay"] = json!(true);
    let filtered = load(json!([raw])).unwrap();
    let (mut b, _, victim, mut s) = owner();
    s.target = None;
    s.atk_info.atk_scale = Fp::from(2);
    s.modifier = Modifier::damage(Fp::from(7), &s.atk_info, None, ObjectPtr::new(&b, victim));
    assert!(!s.modifier.is_cancelled());
    assert!(!b.run_actions(&filtered, None, BUFF, &mut s));
    assert_eq!(s.atk_info.atk_scale, Fp::from(2));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(s.atk_info.atk_scale, Fp::from(0));
    assert!(!s.modifier.is_cancelled());
}

#[test]
fn b2_ltrock_only_rewrites_mode_zero_in_the_box() {
    let list = node(
        "ltrock_boom[tile]",
        "RewriteDynamicBuffTileOptionsInRangeWhenSpecialMode",
        "_modes",
    );
    let data = crate::stage::GameData::open(Path::new("data")).unwrap();
    let run =
        crate::stage::Run::load(&data, "act22side_02", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let enemy = moving_enemy(&mut b);
    let g = b
        .all_tiles()
        .find(|&g| &*b.tile(g).key == "tile_reedf")
        .unwrap();
    b.set_position(enemy, g.center());
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, enemy, enemy));
    for mode in [0, 2] {
        let mut copy = b.clone();
        if mode != 0 {
            assert!(copy.switch_tile(g, mode));
        }
        let pass = copy.tile(g).passable;
        assert!(copy.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(copy.tile(g).conditions == 32, mode == 0);
        assert_eq!(copy.tile(g).passable, pass);
    }
}

#[test]
fn b2_rockfl_stops_before_a_wall_and_replaces_only_the_last_offset() {
    let list = node("rockfl_t[summon]", "TrapRockflSummonLtrock", "_motionMode");
    let (mut b, host, _, mut s) = owner();
    let board = b.global_board(0);
    b.write(
        Some(&board),
        "enemy_key",
        V::String("enemy_1000_gopro_2".into()),
    );
    b.unit_mut(host).direction = 3;
    let start = b.grid(host);
    let west = |n| crate::stage::GridPosition {
        col: start.col - n,
        ..start
    };
    b.tile_mut(west(1)).passable = 1;
    if b.on_map(west(3)) {
        b.tile_mut(west(3)).passable = 0;
    }
    for (pass, n) in [(0, 1), (1, 2)] {
        let mut copy = b.clone();
        copy.tile_mut(west(2)).passable = pass;
        let before = copy.tables().of_type(true).len();
        assert!(copy.run_actions(&list, Some(&board), BUFF, &mut s));
        let id = copy.tables().of_type(true)[before];
        let route = &copy.cursor(copy.main_cursor(id)).data;
        assert_eq!(route.end, west(n));
        assert_eq!(route.checkpoints.len(), n as usize);
        assert_eq!(route.checkpoints.last().unwrap().reach_offset, (-0.5, 0.));
        if n == 2 {
            assert_eq!(route.checkpoints[0].reach_offset, (-0.2, 0.));
        }
    }
}

#[test]
fn b2_cledub_inserts_a_random_move_before_its_cleared_wait() {
    let raw = &template("cledub_s3[ridicule_lpeopl]")["eventToActions"]["ON_BUFF_START"];
    let wait = checked_node(raw[0].clone(), "_clearRouteBeforeInsert");
    let walk = checked_node(raw[1].clone(), "_type");
    let (mut b, host, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, host));
    let at = b.main_cursor(enemy);
    assert!(b.run_actions(&wait, None, BUFF, &mut s));
    assert_eq!(b.cursor(at).data.checkpoints.len(), 1);
    s.source = None;
    assert!(!b.run_actions(&walk, None, BUFF, &mut s));
    assert_eq!(b.cursor(at).data.checkpoints.len(), 1);
    s.source = Some(host);
    assert!(b.run_actions(&walk, None, BUFF, &mut s));
    let points = &b.cursor(at).data.checkpoints;
    assert_eq!(points.len(), 2);
    assert_eq!((points[0].kind, points[1].kind), (0, 1));
    assert_eq!(points[0].position, b.grid(host));
    assert!(points[0].random_offset);
    assert_eq!(points[0].reach_offset, (0.3, 0.3));
    assert_eq!(points[1].time, 1_000_000.);
}

#[test]
fn b2_vtarsn_only_draws_after_a_tile_hit_and_spawns_without_a_host() {
    let raw = row("enemy_vtarsn_die", "SummonRandomEnemyWithRuntimeRoute");
    let keys = raw["_randomEnemys"].as_array().unwrap();
    let list = checked_node(raw.clone(), "_randomEnemys");
    let data = crate::stage::GameData::open(Path::new("data")).unwrap();
    let run =
        crate::stage::Run::load(&data, "act37side_05", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let host = moving_enemy(&mut b);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, host, host));
    let before = b.random_imp().drawn;
    let expected = b
        .random_imp()
        .clone()
        .uniform(keys)
        .unwrap()
        .as_str()
        .unwrap();
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.random_imp().drawn, before);
    s.tile = Some(b.grid(host));
    let index = b.tables().of_type(true).len();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let id = b.tables().of_type(true)[index];
    assert_eq!(b.enemy(id).prefab_key(), expected);
    assert_ne!(b.enemy(id).host_uid, b.instance_uid(host));
    let route = &b.cursor(b.main_cursor(id)).data;
    assert_eq!(route.start, s.tile.unwrap());
    assert_eq!(route.end.center(), (0., 0.));
}

#[test]
fn vtarsn_discards_checkpoints_only_with_a_buff_source() {
    let list = node(
        "trap_vtarsn_s_changeRoute[work]",
        "EnemyChangeRouteToTarget",
        "_enemy",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let at = b.main_cursor(enemy);
    let old = b.cursor(at).data.end;
    assert_ne!(old, b.grid(id));
    let mut data = (*b.cursor(at).data).clone();
    data.move_and_wait(1.);
    b.reconstruct_route(enemy, old, data.checkpoints);
    let event = || crate::engine::Buff {
        key: "event".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.add_buff(enemy, None, event()).unwrap();
    assert!(s.buff.is_some());
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert!(!b.cursor(at).data.checkpoints.is_empty());
    s.buff = b.add_buff(enemy, Some(id), event()).unwrap();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.cursor(at).data.end, b.grid(id));
    assert!(b.cursor(at).data.checkpoints.is_empty());
}

#[test]
fn vtcar_cannot_change_character_range_but_a_character_needs_the_named_selector() {
    let list = node(
        "enemy_vtcar_stun",
        "ModifyCharacterAbilityRange",
        "_allowNoRangeSelector",
    );
    let (mut b, id, _, mut s) = owner();
    let sel = equip(&mut b, id);
    let r = b.selector(&sel).range.clone().unwrap();
    let a = b.channel(id, Channel::Attack).unwrap();
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "equip".into();
    b.ability_mut(&a).selector = Some(sel);
    let mut board = Blackboard::default();
    board.put("range_id", V::String("x-4".into()));
    let board = b.boards.insert(board);
    let character = s.buff;
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, enemy));
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    s.buff = character;
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.ability(&a).range.id.as_deref(), Some("x-4"));
    assert_eq!(b.grid_range(&r).loaded.as_deref(), Some("x-4"));
    b.ability_mut(&a).selector = None;
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
}
