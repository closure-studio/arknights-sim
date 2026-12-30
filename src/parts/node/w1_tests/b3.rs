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
