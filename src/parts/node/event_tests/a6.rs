use super::*;
use crate::engine::BuffEvent;
use crate::entity::cursor::{At, Slot};

#[test]
fn a6_dsjsld_grants_on_occupied_root_and_finishes_the_child_with_its_parent() {
    let keys = ["enemy_dsjsld_passive", "enemy_dsjsld_ruin_trap_dsjhye"];
    let loaded = templates(&keys, &Blackboard::default()).unwrap();
    let list = loaded[keys[0]].lists[&BuffEvent::OwnerRootTileChanged].clone();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let from = moving_enemy(&mut b);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, from, from));
    let bb = b.boards.insert(Blackboard::default());
    let empty = b.all_tiles().find(|&at| b.bottom(at).is_none()).unwrap();
    for (at, hit) in [(empty, false), (b.grid(id), true)] {
        b.enemy_mut(from).registered = Some(at);
        assert_eq!(
            b.run_node(&list, 2, true, Some(&bb), BUFF, &mut s),
            Some(hit)
        );
    }
    let granted = |b: &Battle| {
        b.enabled_buffs(id, "enemy_dsjsld_ruin_trap", By::Only(Some(from)))
            .count()
    };
    assert_eq!(granted(&b), 1);
    b.mark_finish(s.buff.unwrap(), true);
    assert_eq!(granted(&b), 0);
}

#[test]
fn a6_dsjhye_refreshes_a_live_tile_grant_but_not_a_dead_owner() {
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};
    let list = node(
        "trap_dsjhye_tile_overlap[respawn]",
        "RefreshTileBuffsOnTarget",
        "_targetType",
    );
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let tile = GridPosition { row: 3, col: 2 };
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_284_spot".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: 0,
            op: 0,
            card: 1,
            tile,
            direction: 1,
        }],
    };
    let mut run = Run::load(&data, "act22side_06", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let id = b.bottom(tile).unwrap();
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let grant = |b: &Battle| {
        b.enabled_buffs(id, "buff_reed_extinct", By::Anyone)
            .next()
            .unwrap()
    };
    let before = grant(&b);
    let mut dead = b.clone();
    dead.unit_mut(id).hp = Fp::default();
    assert!(!dead.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(grant(&dead), before);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_ne!(grant(&b), before);
}

#[test]
fn a6_dsjccs_checks_marks_without_creating_a_cursor_and_restarts_the_trace() {
    let check = node(
        "enemy_dsjccs_check_target",
        "CheckEnemyIsTracingTarget",
        "_ownerType",
    );
    let stop = node(
        "enemy_dsjccs_check_stun",
        "StopEnemyForceTracePosition",
        "_target",
    );
    let force = node(
        "enemy_dsjccs_direction",
        "EnemyForceTracePosition",
        "_target",
    );
    let collide = node(
        "enemy_dsjccs_collide_char",
        "EnemyForceTracePosition",
        "_target",
    );
    let (mut b, owner, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    let at = At {
        id,
        slot: Slot::Trace,
    };
    assert!(!b.run_actions(&stop, None, BUFF, &mut s));
    assert!(!b.run_actions(&force, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, id, id));
    assert!(b.run_actions(&stop, None, BUFF, &mut s));
    assert!(!b.has_cursor(at));
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    let mut target = b.snapshot();
    target.buff = Some(attach(&mut b, owner, id));
    for (clear, explicit) in [(&stop, true), (&collide, false)] {
        assert!(b.run_actions(&force, None, BUFF, &mut target));
        assert_eq!(b.cursor(at).data.end, b.grid(owner));
        assert!(b.run_actions(&check, None, BUFF, &mut s));
        assert_eq!(b.run_actions(clear, None, BUFF, &mut s), explicit);
        assert!(b.cursor(at).marked);
        assert!(!b.run_actions(&check, None, BUFF, &mut s));
    }
}
