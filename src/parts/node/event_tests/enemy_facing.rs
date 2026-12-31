use super::*;
use crate::engine::projectile::{Launch, Origin};
use crate::entity::{Aim, EnemyState};
use crate::stage::{GridPosition, prefab::shipped::Shipped};

fn at_enemy() -> (Battle, InstanceId, InstanceId, Snapshot) {
    let (mut b, id, _, mut s) = owner();
    let e = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, e, id));
    (b, e, id, s)
}

#[test]
fn crshd_keeps_its_face_and_then_turns_where_it_has_walked() {
    let key = "enemy_crshd_t[disable]";
    let events = &template(key)["eventToActions"];
    let keep = checked_node(events["ON_BUFF_START"][0].clone(), "_disabled");
    let free = checked_node(events["ON_BUFF_FINISH"][0].clone(), "_disabled");
    let assign = node(key, "AssignEnemyLastMoveDirectionToBB", "_blackboardKey");
    let (mut b, e, id, mut s) = at_enemy();
    b.face_to(e, (1., 0.), true, false);
    assert!(b.run_actions(&keep, None, BUFF, &mut s));
    b.look_where_it_goes(e, (-1., 0.), (1., 1.));
    assert!(!b.unit(e).left);
    assert!(b.run_actions(&free, None, BUFF, &mut s));
    b.look_where_it_goes(e, (-1., 0.), (1., 1.));
    assert!(b.unit(e).left);

    let h = b.boards.insert(Blackboard::default());
    for (last, want) in [
        ((0.8, 0.6), 1.),
        ((0.6, -0.8), 2.),
        ((-1., 0.), 3.),
        ((0., 1.), 0.),
    ] {
        b.enemy_mut(e).last_direction = last;
        assert!(b.run_actions(&assign, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).number("direction"), Some(want));
    }
    // A character has no last move.
    s.buff = Some(attach(&mut b, id, id));
    b.write(Some(&h), "direction", V::Number(9.));
    assert!(!b.run_actions(&assign, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("direction"), Some(9.));
    assert!(!b.run_actions(&keep, None, BUFF, &mut s));
}

#[test]
fn a_face_is_compared_with_the_last_move_only_while_it_is_kept() {
    let name = "CheckEnemyFaceAndMoveDir";
    let against = node("enemy_crshd_a[face_listener]", name, "_checkType");
    let along = node("dctles_a[back_listener]", name, "_checkType");
    let (mut b, e, _, mut s) = at_enemy();
    b.face_to(e, (1., 0.), true, false);
    for (kept, last, want) in [
        (true, (-1., 0.), [true, false]),
        (true, (1., 0.), [false, true]),
        (true, (-0.6, 0.8), [true, false]),
        (true, (-0.1, 0.995), [false, false]),
        (true, (0., 0.), [false, false]),
        (false, (-1., 0.), [false, false]),
    ] {
        let enemy = b.enemy_mut(e);
        (enemy.keeps_facing, enemy.last_direction) = (kept, last);
        for (list, want) in [&against, &along].into_iter().zip(want) {
            assert_eq!(
                b.run_actions(list, None, BUFF, &mut s),
                want,
                "{kept} {last:?}"
            );
        }
    }
    b.enemy_mut(e).keeps_facing = true;
    b.enemy_mut(e).last_direction = (-1., 0.);
    b.face_to(e, (-1., 0.), true, false);
    assert!(!b.run_actions(&against, None, BUFF, &mut s));
    assert!(b.run_actions(&along, None, BUFF, &mut s));
}

#[test]
fn the_combat_state_is_neither_a_walk_nor_a_missing_unit() {
    let name = "CheckUnitInCombatState";
    let ask = node("enemy_crblt[check]", name, "_isUnset");
    let unset = node("aceel[shield-provider]", name, "_isUnset");
    let (mut b, e, _, mut s) = at_enemy();
    assert!(!b.run_actions(&ask, None, BUFF, &mut s));
    assert!(b.run_actions(&unset, None, BUFF, &mut s));
    while b.enemy(e).state() != Some(EnemyState::Combat) {
        assert!(b.fixed_frame_cnt() < 3000);
        b.on_tick(|_, _| {});
    }
    assert!(b.run_actions(&ask, None, BUFF, &mut s));
    assert!(!b.run_actions(&unset, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&unset, None, BUFF, &mut s));
}

#[test]
fn a_character_is_sought_on_the_root_tile_and_can_have_to_be_an_operator() {
    let name = "CheckCharacterOnTile";
    let anyone = node("enemy_crprp[mode]", name, "_checkProfessionCategories");
    let operator = node("yrjump_log_achievement", name, "_checkProfessionCategories");
    let (mut b, e, id, mut s) = at_enemy();
    for (tile, want) in [
        (Some(b.grid(id)), true),
        (Some(GridPosition { row: 3, col: 1 }), false),
        (None, false),
    ] {
        b.enemy_mut(e).registered = tile;
        for list in [&anyone, &operator] {
            assert_eq!(b.run_actions(list, None, BUFF, &mut s), want);
        }
    }
    b.enemy_mut(e).registered = Some(b.grid(id));
    let data = b.character(id).data;
    for profession in [128, 256] {
        let run = std::sync::Arc::make_mut(&mut b.running_game().run);
        run.squad[data].profession = profession;
        assert!(b.run_actions(&anyone, None, BUFF, &mut s));
        assert!(!b.run_actions(&operator, None, BUFF, &mut s));
    }
}

#[test]
fn the_birth_and_the_defaults_of_attributes_go_to_the_board() {
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let key = "trap_crfilm[check]";
    let created = node(key, "AssignEntityCreateTimeToBB", "_blackboardKey");
    b.unit_mut(id).created = Fp::from_float(7.5);
    assert!(b.run_actions(&created, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("born_time"), Some(7.5));

    let mut raw = row(
        "attr_common_global_buff",
        "AssignAttributeDefaultValueToBlackboard",
    );
    raw["_atkValue"] = json!(2.);
    raw["_blockCnt"] = json!(3);
    let list = checked_node(raw, "_atkValue");
    b.write(Some(&h), "def", V::Number(0.5));
    let mut other = b.clone();
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    let read = |b: &Battle, key| b.board(Some(&h)).number(key);
    for (key, want) in [
        ("max_hp", 0.),
        ("atk", 2.),
        ("def", 0.5),
        ("attack_speed", 0.),
        ("magic_resistance", 0.),
        ("block_cnt", 3.),
    ] {
        assert_eq!(read(&b, key), Some(want), "{key}");
    }
    other.write(Some(&h), "block_cnt", V::Number(1.7));
    assert!(other.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(read(&other, "block_cnt"), Some(1.));
    s.buff = None;
    b.write(Some(&h), "born_time", V::Number(1.));
    b.write(Some(&h), "block_cnt", V::Number(1.7));
    assert!(!b.run_actions(&created, Some(&h), BUFF, &mut s));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(read(&b, "born_time"), Some(1.));
    assert_eq!(read(&b, "block_cnt"), Some(1.7));
}

#[test]
fn golden_chess_is_nobody_without_an_auto_chess_mode() {
    let chess = row("attr_common_global_buff", "AutoChessFilterChess");
    let zero = row("attr_common_global_buff", "IsBlackboardZero");
    let list = load(json!([zero, chess])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    // Its first node succeeds, and only the second one stops the list.
    assert_eq!(
        b.run_node(&list, 0, true, Some(&h), BUFF, &mut s),
        Some(true)
    );
    assert_eq!(
        b.run_node(&list, 1, true, Some(&h), BUFF, &mut s),
        Some(false)
    );
}

#[test]
fn dirctr_scales_only_the_hits_of_its_third_skill() {
    let key = "enemy_dirctr_t[p2mark]";
    let up = node(key, "AtkScaleUp", "_filterProjectileKey");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "scale_up", V::Number(1.5));
    let shipped = Shipped::open();
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    let mut shot = |key| {
        let data = shipped.projectile(key).unwrap();
        b.launch(Launch {
            data: &data,
            from: Origin::Ability(attack.clone()),
            start: Aim::Fixed([3., 3., 0.]),
            target: Aim::Fixed([5., 3., 0.]),
        })
    };
    let own = shot("projectile_enemy_dirctr_s3");
    let foreign = shot("projectile_enemy_crgun");
    assert!(own.is_some() && foreign.is_some());
    s.atk_info.atk_scale = Fp::from(2);
    for (projectile, scale) in [(None, 2), (foreign, 2), (own, 3)] {
        s.projectile = projectile;
        assert_eq!(b.run_actions(&up, Some(&h), BUFF, &mut s), scale == 3);
        assert_eq!(s.atk_info.atk_scale, Fp::from(scale));
    }
}
