use super::*;
use crate::engine::{Buff, BuffId, Flag, ObjectPtr};

fn mark(b: &mut Battle, id: InstanceId, key: &str, flags: Vec<Flag>) -> BuffId {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            flags,
            lifetime: None,
            modifiers: vec![],
        },
    )
    .unwrap()
    .unwrap()
}

#[test]
fn dsshell_clears_the_targets_build_slot_only_with_a_tile() {
    let kill = gate(
        "trap_156_dsshell_passive",
        "KillCharacterOnTileIfExists",
        "_targetType",
    );
    let (mut b, id, mut s) = owner();
    let tile = b.root_tile(id).unwrap();
    s.target = None;
    passes(&mut b, &mut s, &kill, false);
    assert_eq!(b.bottom(tile), Some(id));
    s.target = Some(id);
    passes(&mut b, &mut s, &kill, true);
    assert!(!b.alive(id));
}

#[test]
fn bouncy_collision_requires_rigidbody_speed_strictly_over_threshold() {
    let moving = gate(
        "enemy_bouncy2_suicide[collision]",
        "IfEnemyIsMoving",
        "_targetType",
    );
    let (mut b, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    s.buff = Some(mark(&mut b, id, "collision", vec![]));
    for (x, expected) in [(0., false), (0.01, true)] {
        b.enemy_mut(id).forced.velocity = (x, 0.1);
        passes(&mut b, &mut s, &moving, expected);
    }
}

/// 2994B48: the shell raises the live tile but not the height read by isHighland.
#[test]
fn a_raised_trap_still_blocks_on_original_ground() {
    use crate::stage::{GameData, GridPosition, Input, Run};
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act34side_04", &LEVEL_INPUTS, &Input::default()).unwrap();
    let at = GridPosition { row: 3, col: 3 };
    assert!(!run.stage.map.tile(at).highland);
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let enemy = moving_enemy(&mut b);
    let shell = b.bottom(at).unwrap();
    assert_eq!(b.unit_key(shell), "trap_156_dsshell");
    assert!(b.tile(at).highland);
    b.set_position(enemy, at.center());
    b.update_current_tile(enemy, true);
    b.search_blockee_at_once(shell);
    assert_eq!(b.blocker(enemy), Some(shell));
}

#[test]
fn dsshel_uses_the_shipped_tile_options_and_blacklist_before_spawning() {
    use crate::engine::BuffEvent;
    use crate::stage::{GameData, GridPosition, Input, Run};
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act34side_04", &LEVEL_INPUTS, &Input::default()).unwrap();
    let list = run.templates["dsshel_t_1"].lists[&BuffEvent::OwnerKilled].clone();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let enemy = moving_enemy(&mut b);
    let at = GridPosition { row: 2, col: 3 };
    b.set_position(enemy, at.center());
    b.update_current_tile(enemy, true);
    let mut s = b.snapshot();
    s.source = Some(enemy);
    s.buff = b.enabled_buffs(enemy, "dsshel_t_1", By::Anyone).next();
    let board = buff_board(&b, &s);
    let key = b.tile(at).key.clone();
    b.tile_mut(at).key = "tile_start".into();
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(b.bottom(at).is_none());
    b.tile_mut(at).key = key;
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    let token = b.bottom(at).unwrap();
    assert_eq!(b.unit_key(token), "trap_156_dsshell");
    assert_eq!(b.unit(token).direction, 3);
}

#[test]
fn gractrl_uses_adjacent_tiles_moves_once_and_checks_the_second_checkpoint() {
    use crate::parts::unit::ristar::Hits;
    use crate::stage::{GridPosition, prefab::shipped::enemy_class};
    let class = enemy_class("enemy/enemy_1334_ristar");
    let (mut b, owner, _) = edited_neighbours(|run| {
        for enemy in &mut run.enemies {
            enemy.class = class.clone();
        }
    });
    let id = moving_enemy(&mut b);
    let zero = GridPosition { row: 0, col: 0 };
    b.leave_character_tiles(owner);
    b.character_mut(owner).tile = zero;
    b.common_locate_on_tile(owner, false, true);
    let start = GridPosition { row: 1, col: 3 };
    let end = GridPosition { row: 3, col: 3 };
    for row in 2..=3 {
        b.tile_mut(GridPosition { row, col: 3 }).key = "tile_ristar_road".into();
    }
    let mut route = (*b.cursor(b.main_cursor(id)).data).clone();
    route.checkpoints.clear();
    route.move_and_wait(0.);
    b.reconstruct_route(id, route.end, route.checkpoints);
    b.set_position(id, start.center());
    let mut s = b.snapshot();
    s.target = Some(id);
    s.buff = Some(mark(&mut b, id, "enemy_ristar_hit_counter", vec![]));
    let counter_board = buff_board(&b, &s);
    let adjacent = gate("gractrl_s_ristar", "HasTileAlongDirection", "_tileKeyList");
    let movement = gate("gractrl_s_ristar", "RistarMove", "_tileKeyList");
    let vertical = gate(
        "enemy_ristar_gractrl_slow_start",
        "RistarInVerticalMovement",
        "_source",
    );
    assert_eq!(b.bottom(zero), Some(owner));
    b.unit_mut(owner).direction = 1;
    passes(&mut b, &mut s, &adjacent, false);
    b.unit_mut(owner).direction = 0;
    passes(&mut b, &mut s, &adjacent, true);
    b.write(Some(&counter_board), "hit_count", V::Number(3.));
    passes(&mut b, &mut s, &movement, true);
    let data = &b.cursor(b.main_cursor(id)).data;
    assert_eq!(data.end, zero);
    assert_eq!(data.checkpoints[0].position, end);
    assert_eq!(data.checkpoints[1].position, end);
    assert_eq!(data.checkpoints[1].time, 99999.);
    assert_eq!(b.board(Some(&counter_board)).int("hit_count"), Some(0));
    assert_eq!(b.unit(id).own.get::<Hits>().count, 0);
    b.write(Some(&counter_board), "hit_count", V::Number(3.));
    passes(&mut b, &mut s, &movement, false);
    assert_eq!(b.board(Some(&counter_board)).int("hit_count"), Some(3));
    passes(&mut b, &mut s, &vertical, true);
    b.set_position(id, end.center());
    passes(&mut b, &mut s, &vertical, false);
}

#[test]
fn dsfull_copies_the_current_string_not_a_number() {
    let copy = row("dsfull_tr_1", "ModifyBlackboardStr");
    let from = copy["_fromBlackboardKeys"].as_str().unwrap().to_owned();
    let list = load(&[copy]).unwrap();
    let (mut b, _, mut s) = owner();
    for (v, expected) in [(V::String("enemy".into()), "enemy"), (V::Number(1.), "")] {
        let board = b.boards.insert(Blackboard::default());
        let h = Some(&board);
        b.write(h, &from, v);
        assert!(b.run_actions(&list, h, BUFF, &mut s));
        assert_eq!(b.board(h).text("enemy_key"), Some(expected));
    }
}

#[test]
fn dslntf_checks_the_blocker_not_the_blocked_enemy() {
    let check = gate("dslntf_tr_1", "CheckBlockerContainsBuff", "_targetType");
    let (mut b, id, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let key = "trap_156_dsshell[core]";
    s.buff = Some(mark(&mut b, enemy, key, vec![]));
    b.enemy_mut(enemy).blocker = ObjectPtr::new(&b, id);
    passes(&mut b, &mut s, &check, false);
    mark(&mut b, id, key, vec![]);
    passes(&mut b, &mut s, &check, true);
}

#[test]
fn lmlee_bounce_only_finishes_a_matching_main_buff() {
    let check = gate(
        "lmlee_t_2[bounce]",
        "CheckAndBlockBuffByAbnormalFlags",
        "_abnormalFlags",
    );
    for (flag, expected) in [(Flag::ForceDisarmed, false), (Flag::Frozen, true)] {
        let (mut b, id, mut s) = owner();
        let main = mark(&mut b, id, "incoming", vec![flag]);
        s.main_buff = Some(main);
        passes(&mut b, &mut s, &check, expected);
        assert_eq!(b.unit(id).buffs.is_finished(main.uid), expected);
    }
}

#[test]
fn lmlee_only_removes_from_current_blockees() {
    let finish = gate("lmlee_t_1", "FinishBuffsByIdFromBlockee", "_targetType");
    let (mut b, id, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let buff = mark(&mut b, enemy, "lmlee_t_1[enemy]", vec![]);
    b.hold(id, &[]);
    passes(&mut b, &mut s, &finish, true);
    assert!(!b.unit(enemy).buffs.is_finished(buff.uid));
    b.hold(id, &[enemy]);
    passes(&mut b, &mut s, &finish, true);
    assert!(b.unit(enemy).buffs.is_finished(buff.uid));
}
