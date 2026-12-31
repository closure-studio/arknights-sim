use super::super::tests::{DATA, neighbours, node, run};
use super::*;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{Arg, By, FIXED_DELTA_TIME_FP, action::BUFF};
use crate::entity::{Aim, PartRef};
use crate::read::Log;
use crate::stage::prefab::shipped::{LEVEL_INPUTS, Shipped};

const LIT: &str = "env_act43side[shooting]";

/// An operator on (3, 5) that looks left and one on (4, 5) that looks down.
fn battle(board: &[(&str, f32)]) -> (B, Id, Id) {
    let mut effects = Effects::default();
    let mut input = Blackboard::default();
    for &(key, value) in board {
        input.put(key, BlackboardValue::Number(value));
    }
    let env =
        Log::load(|log| Env::read((&DATA, &LEVEL_INPUTS, &mut effects), log, FILM, input)).unwrap();
    // The effects of the cells and the line around them only show.
    assert_eq!((env.managers.len(), env.executors.len()), (1, 3));
    neighbours((env, effects), |_| {})
}
fn at(row: i32, col: i32) -> Grid {
    Grid { row, col }
}
fn way(b: &B, row: i32, col: i32) -> Option<u8> {
    area(b).unwrap().direction(at(row, col))
}
fn has(b: &B, id: Id, key: &str) -> bool {
    b.enabled_buffs(id, key, By::Anyone).next().is_some()
}
fn enemy(b: &mut B) -> Id {
    while b.fixed_frame_cnt() < 1500 {
        if let Some((id, _)) = b.enemies().find(|(id, _)| b.moves_by_itself(*id)) {
            return id;
        }
        b.on_tick(|_, _| {});
    }
    panic!("no enemy walks")
}

#[test]
fn a_camera_lights_three_lines_before_it_up_to_the_margin_or_a_blocker() {
    let (mut b, a, _) = battle(&[]);
    assert!(area(&b).unwrap().cells.iter().all(|&cell| cell == DARK));
    let on = node(
        "trap_crfilm[core]",
        "Act43SideUpdateShootingArea",
        &[("_isShooting", true.into())],
    )
    .unwrap();
    assert!(run(&mut b, a, &on, &[]).0);
    for (row, col, want) in [
        (3, 4, Some(3)),
        (2, 4, Some(3)),
        (4, 4, Some(3)),
        (3, -5, Some(3)),
        (3, -6, None),
        (3, 5, None),
        (4, 5, None),
        (3, 6, None),
        (5, 4, None),
        (1, 4, None),
    ] {
        assert_eq!(way(&b, row, col), want, "{row} {col}");
    }
    assert!(block(&mut b, at(3, 2), true));
    assert_eq!([3, 2, 1].map(|col| way(&b, 3, col)), [Some(3), None, None]);
    assert_eq!(way(&b, 4, 1), Some(3));
    // The blocker outlives a refresh, and its end lights the line again.
    assert!(film(&mut b, a, true));
    assert_eq!(way(&b, 3, 2), None);
    assert!(block(&mut b, at(3, 2), false));
    assert_eq!([2, 1].map(|col| way(&b, 3, col)), [Some(3); 2]);
    b.emit(BattleEvent::GameOver, a, Arg::Nothing);
    assert!(area(&b).unwrap().cameras.is_empty());
}

#[test]
fn the_last_camera_wins_a_cell_and_filming_again_makes_it_the_last() {
    let (mut b, a, other) = battle(&[]);
    assert!(film(&mut b, a, true) && film(&mut b, other, true));
    assert_eq!(
        [way(&b, 3, 4), way(&b, 3, 5), way(&b, 4, 4)],
        [Some(2), Some(2), Some(3)]
    );
    assert!(film(&mut b, a, true));
    assert_eq!(area(&b).unwrap().cameras.len(), 2);
    assert_eq!([way(&b, 3, 4), way(&b, 3, 5)], [Some(3), Some(2)]);
    let off = node(
        "trap_crfilm[core]",
        "Act43SideUpdateShootingArea",
        &[("_isShooting", false.into())],
    )
    .unwrap();
    assert!(run(&mut b, a, &off, &[]).0);
    assert_eq!([way(&b, 3, 4), way(&b, 4, 4)], [Some(2), None]);
}

#[test]
fn the_board_sets_the_speed_and_widens_the_lines() {
    let (mut b, a, _) = battle(&[("speed_scale", 0.1), ("extra_shooting_width_delta", 1.)]);
    assert_eq!(area(&b).unwrap().speed, Fp::from_float(0.1));
    film(&mut b, a, true);
    assert_eq!(
        [way(&b, 5, 4), way(&b, 1, 4), way(&b, 0, 4)],
        [Some(3), Some(3), None]
    );
    let (b, ..) = battle(&[]);
    assert_eq!(area(&b).unwrap().speed, Fp::from_float(0.3));
}

#[test]
fn units_hear_when_they_are_in_the_light_and_rally_events_ask_again() {
    let (mut b, a, other) = battle(&[]);
    let e = enemy(&mut b);
    assert!(has(&b, e, "env_act43side[common]"));
    assert!(!has(&b, a, "env_act43side[common]") && !has(&b, a, LIT));
    film(&mut b, other, true);
    assert!(has(&b, a, LIT) && !has(&b, other, LIT));
    let home = b.character(a).tile;
    b.character_mut(a).tile = at(3, 8);
    b.emit(BattleEvent::RallypointDead, a, Arg::Nothing);
    assert!(!has(&b, a, LIT));
    b.character_mut(a).tile = home;
    let mut trap = b.clone();
    b.emit(BattleEvent::RallypointReborn, a, Arg::Nothing);
    assert!(has(&b, a, LIT));
    let data = trap.character(a).data;
    Arc::make_mut(&mut trap.running_game().run).squad[data].profession = 256;
    trap.emit(BattleEvent::RallypointReborn, a, Arg::Nothing);
    assert!(!has(&trap, a, LIT));
    // 288C63C asks nobody for the profession.
    film(&mut trap, other, true);
    assert!(has(&trap, a, LIT));
    film(&mut b, other, false);
    assert!(!has(&b, a, LIT));
}

#[test]
fn a_refresh_visits_the_side_of_the_characters_from_its_last_entry() {
    let (mut b, a, other) = battle(&[]);
    b.unit_mut(a).direction = 1;
    b.unit_mut(other).direction = 3;
    b.character_mut(other).tile = at(0, 6);
    assert!(film(&mut b, a, true) && film(&mut b, other, true));
    assert!(!has(&b, a, LIT) && !has(&b, other, LIT));
    // Now each stands in the light of the other.
    b.character_mut(other).tile = at(3, 6);
    let mut neutral = b.clone();
    refresh(&mut b);
    let given = |b: &B, id| b.enabled_buffs(id, LIT, By::Anyone).next().unwrap().uid;
    assert_eq!(b.tables().of_side(BattleSide::Ally), [a, other]);
    assert!(given(&b, other) < given(&b, a));
    neutral.unregister_unit(a);
    neutral.unit_mut(a).side = BattleSide::Neutral;
    neutral.register_unit(a);
    refresh(&mut neutral);
    assert!(has(&neutral, other, LIT) && !has(&neutral, a, LIT));
}

#[test]
fn an_enemy_on_another_tile_enters_or_leaves_by_the_nodes_of_its_buff() {
    let (mut b, a, _) = battle(&[]);
    let e = enemy(&mut b);
    let key = "env_act43side[common]";
    let inside = node(key, "Act43SideIsInShootingArea", &[]).unwrap();
    let act = "Act43SideOnEnemyInteractWithShootingArea";
    let enter = node(key, act, &[("_isEnter", true.into())]).unwrap();
    let leave = node(key, act, &[("_isEnter", false.into())]).unwrap();
    film(&mut b, a, true);
    b.set_position(e, (6., 3.));
    assert!(!run(&mut b, e, &inside, &[]).0);
    b.set_position(e, (2., 3.));
    assert!(run(&mut b, e, &inside, &[]).0);
    assert!(run(&mut b, e, &leave, &[]).0 && !has(&b, e, LIT));
    assert!(run(&mut b, e, &enter, &[]).0 && has(&b, e, LIT));
    assert!(run(&mut b, e, &leave, &[]).0 && !has(&b, e, LIT));
    b.remove_env(FILM);
    assert!(!run(&mut b, e, &enter, &[]).0 && !has(&b, e, LIT));
}

#[test]
fn a_prop_blocks_its_cell_and_its_end_opens_it() {
    let (mut b, a, other) = battle(&[]);
    film(&mut b, other, true);
    assert_eq!([way(&b, 3, 5), way(&b, 2, 5)], [Some(2); 2]);
    let set = |on: bool| {
        let fields = [("_isActivate", on.into())];
        node("trap_crprop[block]", "Act43SideOnBlockChanged", &fields).unwrap()
    };
    assert!(run(&mut b, a, &set(true), &[]).0);
    assert_eq!([way(&b, 3, 5), way(&b, 2, 5)], [None; 2]);
    assert!(run(&mut b, a, &set(false), &[]).0);
    assert_eq!([way(&b, 3, 5), way(&b, 2, 5)], [Some(2); 2]);
}

#[test]
fn a_character_is_filmed_only_when_it_looks_straight_at_the_camera() {
    let (mut b, a, other) = battle(&[]);
    let ask = node(
        "trap_crfilm[check]",
        "Act43SideCheckIsCharacterShooting",
        &[],
    )
    .unwrap();
    let mut s = b.snapshot();
    let buff = crate::engine::Buff {
        key: "test".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.add_buff(a, Some(other), buff).unwrap();
    // The camera is on (4, 5), above the character on (3, 5).
    for (direction, want) in [(3, false), (0, true), (2, false)] {
        b.unit_mut(a).direction = direction;
        assert_eq!(b.run_actions(&ask, None, BUFF, &mut s), want, "{direction}");
    }
    b.unit_mut(a).direction = 0;
    b.character_mut(other).tile = at(4, 6);
    assert!(!b.run_actions(&ask, None, BUFF, &mut s));
    b.character_mut(other).tile = at(3, 7);
    b.unit_mut(a).direction = 1;
    assert!(b.run_actions(&ask, None, BUFF, &mut s));
    b.remove_env(FILM);
    assert!(!b.run_actions(&ask, None, BUFF, &mut s));
}

#[test]
fn only_a_sideways_light_against_its_face_turns_an_enemy() {
    let (mut b, a, other) = battle(&[]);
    let e = enemy(&mut b);
    let key = "enemy_crshd_a[direction_listener]";
    let turn = node(key, "Act43SideFaceToLOrRViaShootingArea", &[]).unwrap();
    film(&mut b, a, true);
    b.set_position(e, (2., 3.));
    b.face_to(e, (1., 0.), true, false);
    assert!(!b.unit(e).left);
    assert!(run(&mut b, e, &turn, &[]).0);
    assert!(b.unit(e).left && b.unit(e).direction == 3);
    assert!(!run(&mut b, e, &turn, &[]).0);
    film(&mut b, a, false);
    film(&mut b, other, true);
    b.set_position(e, (5., 2.));
    assert!(!run(&mut b, e, &turn, &[]).0 && b.unit(e).left);
}

#[test]
fn a_projectile_is_slow_only_while_it_is_in_the_light() {
    let (mut b, a, _) = battle(&[("speed_scale", 0.1)]);
    let data = Shipped::open()
        .projectile("projectile_enemy_crgun")
        .unwrap();
    let index = data
        .parts
        .iter()
        .position(|(name, _)| *name == "Act43sideMoveScaleBehaviour")
        .unwrap();
    film(&mut b, a, true);
    let attack = b.unit(a).modes[0].attack.clone().unwrap();
    let launch = |b: &mut B| {
        b.launch(Launch {
            data: &data,
            from: Origin::Ability(attack.clone()),
            start: Aim::Fixed([8., 3., 0.]),
            target: Aim::Fixed([0., 3., 0.]),
        })
        .unwrap()
    };
    let id = launch(&mut b);
    let part = b.shot(id).parts[index].class.clone();
    let me = PartRef {
        projectile: id,
        index,
    };
    let slow = Fp::from_float(0.1);
    for (x, want) in [(8., 0), (4., 1), (3., 1), (6., 0), (4., 1)] {
        b.shot_mut(id).position = [x, 3., 0.];
        part.tick(&mut b, me, FIXED_DELTA_TIME_FP);
        assert_eq!(b.shot(id).scales, vec![slow; want], "{x}");
    }
    part.stopped(&mut b, me);
    assert!(b.shot(id).scales.is_empty());
    let mut plain = b.clone();
    plain.remove_env(FILM);
    let id = launch(&mut plain);
    let me = PartRef {
        projectile: id,
        index,
    };
    plain.shot_mut(id).position = [4., 3., 0.];
    part.tick(&mut plain, me, FIXED_DELTA_TIME_FP);
    assert!(plain.shot(id).scales.is_empty());
}

/// Each stage with its cameras, props and enemies, as the loader reads them.
#[test]
fn the_shipped_stages_with_cameras_load() {
    let input = crate::stage::Input {
        squad: vec![],
        operations: vec![],
    };
    let errors: Vec<_> = ["02", "03", "05", "06", "07", "08", "ex04", "ex06"]
        .into_iter()
        .filter_map(|stage| {
            let stage = format!("act43side_{stage}");
            let error = crate::stage::Run::load(&DATA, &stage, &LEVEL_INPUTS, &input).err()?;
            Some(format!("{stage}: {error}"))
        })
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}
