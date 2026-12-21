use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use arknights_sim::engine::PlayerSide::{Default, SideA, SideB};
use arknights_sim::engine::TickEvent::{LateTick, Phase, Tick};
use arknights_sim::engine::{
    BattleController, InstanceId, ObjectPtr, Phase as Boundary, PlayerSide, TickEvent,
};

#[derive(Debug, PartialEq)]
enum Call {
    M(u32),
    L(u32),
}
use Call::{L, M};

fn spawn(battle: &mut BattleController, side: PlayerSide) -> InstanceId {
    let id = battle.allocate(side, None);
    battle.born(id, |_, _| {});
    id
}

fn three() -> (BattleController, [InstanceId; 3]) {
    let mut battle = BattleController::new(0);
    let ids = [Default; 3].map(|side| spawn(&mut battle, side));
    (battle, ids)
}

fn frame(
    battle: &mut BattleController,
    mut act: impl FnMut(&mut BattleController, TickEvent),
) -> Vec<Call> {
    let mut calls = Vec::new();
    battle.on_tick(|battle, event| {
        match event {
            Tick(id) => calls.push(M(battle.instance_uid(id))),
            LateTick(id) => calls.push(L(battle.instance_uid(id))),
            Phase(_) => {}
        }
        act(battle, event);
    });
    calls
}

fn next_frame(battle: &mut BattleController) -> Vec<Call> {
    frame(battle, |_, _| {})
}

#[test]
fn registration_order_does_not_change_uids_or_dispatch_order() {
    let mut battle = BattleController::new(0);
    let ids = [Default; 3].map(|side| battle.allocate(side, None));
    let [a, b, c] = ids;
    for id in ids {
        battle.unregister_b_object(id);
        assert_eq!(ids.map(|id| battle.instance_uid(id)), [1, 2, 3]);
    }
    for id in [c, a, b] {
        battle.register_b_object(id);
        assert_eq!(ids.map(|id| battle.instance_uid(id)), [1, 2, 3]);
    }
    for id in ids {
        battle.born(id, |_, _| {});
    }
    assert_eq!(
        next_frame(&mut battle),
        [M(1), M(2), M(3), L(1), L(2), L(3)]
    );
}

#[test]
fn mixed_kinds_share_uid_order_so_movement_can_precede_range_sampling() {
    use Kind::*;
    #[derive(Clone, Copy)]
    enum Kind {
        Enemy,
        Character,
        Projectile,
        Token,
    }

    for (kinds, expected) in [
        ([Enemy, Character, Projectile, Token], [true, true]),
        ([Character, Enemy, Projectile, Token], [false, true]),
    ] {
        let mut battle = BattleController::new(0);
        let objects = kinds.map(|kind| (spawn(&mut battle, Default), kind));
        let mut in_range = false;
        let mut samples = Vec::new();
        for _ in 0..2 {
            let calls = frame(&mut battle, |battle, event| {
                if let Tick(id) | LateTick(id) = event {
                    let (receiver, kind) = objects[battle.instance_uid(id) as usize - 1];
                    assert_eq!(id, receiver);
                    match (event, kind) {
                        (Tick(_), Enemy) => in_range = true,
                        (Tick(_), Character) => samples.push(in_range),
                        _ => {}
                    }
                }
            });
            assert_eq!(calls, [M(1), M(2), M(3), M(4), L(1), L(2), L(3), L(4)]);
        }
        assert_eq!(samples, expected);
    }
}

#[test]
fn birth_during_main_joins_late_then_next_main() {
    let (mut battle, [_, b, _]) = three();
    let calls = frame(&mut battle, |battle, event| {
        if event == Tick(b) {
            spawn(battle, Default);
        }
    });
    assert_eq!(calls, [M(1), M(2), M(3), L(1), L(2), L(3), L(4)]);
    assert_eq!(
        next_frame(&mut battle),
        [M(1), M(2), M(3), M(4), L(1), L(2), L(3), L(4)]
    );
}

#[test]
fn registered_but_unborn_waits_until_birth_in_phase_seven() {
    let mut battle = BattleController::new(0);
    let a = battle.allocate(Default, None);
    spawn(&mut battle, Default);
    let calls = frame(&mut battle, |battle, event| {
        if event == Phase(Boundary::CoroutineSimulateTick) {
            battle.born(a, |_, _| {});
        }
    });
    assert_eq!(calls, [M(2), L(1), L(2)]);
    assert_eq!(next_frame(&mut battle), [M(1), M(2), L(1), L(2)]);
}

#[test]
fn wrap_skips_zero_in_both_rounds_and_orders_unsigned_uids() {
    let mut battle = BattleController::with_global_counter(0, u32::MAX - 1);
    let ids = [Default; 3].map(|side| spawn(&mut battle, side));
    assert_eq!(ids.map(|id| battle.instance_uid(id)), [u32::MAX, 0, 1]);
    assert!(battle.borned(ids[1]));
    assert_eq!(
        next_frame(&mut battle),
        [M(1), M(u32::MAX), L(1), L(u32::MAX)]
    );
    assert_eq!(battle.global_counter(), 1);
}

#[test]
fn player_activity_is_sampled_once_per_round() {
    let mut battle = BattleController::new(0);
    let [a, _, _] = [Default, SideA, SideB].map(|side| spawn(&mut battle, side));
    battle.mark_player_active(SideA, false);
    let calls = frame(&mut battle, |battle, event| {
        if event == Tick(a) {
            battle.mark_player_active(SideB, false);
            battle.mark_player_active(SideA, true);
        }
    });
    assert_eq!(calls, [M(1), M(3), L(1), L(2)]);
}

#[test]
fn dead_finished_receiver_still_runs_until_recycled() {
    let (mut battle, [a, b, _]) = three();
    let mut hp = 10;
    let mut finished = false;
    let mut observations = Vec::new();
    for number in 1..=2 {
        let calls = frame(&mut battle, |battle, event| match event {
            Tick(id) if number == 1 && id == a => {
                hp = 0;
                finished = true;
            }
            Tick(id) | LateTick(id) if id == b => observations.push((hp, finished)),
            Phase(Boundary::CoroutineSimulateTick) if number == 2 => battle.recycle(b),
            _ => {}
        });
        if number == 1 {
            assert_eq!(calls, [M(1), M(2), M(3), L(1), L(2), L(3)]);
        } else {
            assert_eq!(calls, [M(1), M(2), M(3), L(1), L(3)]);
        }
    }
    assert_eq!(observations, [(0, true); 3]);
}

#[test]
fn unregister_in_phase_five_keeps_identity_and_pointer() {
    let (mut battle, [_, b, _]) = three();
    let ptr = ObjectPtr::new(&battle, b);
    let calls = frame(&mut battle, |battle, event| {
        if event == Phase(Boundary::PlayerOrReplayInput) {
            battle.unregister_b_object(b);
        }
    });
    assert_eq!(calls, [M(1), M(2), M(3), L(1), L(3)]);
    assert_eq!(battle.instance_uid(b), 2);
    assert_eq!(ptr.lock(&battle), Some(b));
    assert_eq!(ptr.instance_uid(&battle), 2);
}

#[test]
fn pointer_tracks_allocation_not_reused_instance() {
    let mut battle = BattleController::with_global_counter(0, 100);
    let a = spawn(&mut battle, SideA);
    let old = ObjectPtr::new(&battle, a);
    assert_eq!(old.lock(&battle), Some(a));
    assert_eq!(old.instance_uid(&battle), 101);
    battle.recycle(a);
    assert_eq!(old.lock(&battle), None);
    assert_eq!(old.instance_uid(&battle), 0);
    for uid in 102..=204 {
        let id = battle.allocate(Default, None);
        assert_eq!(battle.instance_uid(id), uid);
        battle.recycle(id);
    }
    battle.mark_player_active(SideA, false);
    assert_eq!(battle.allocate(Default, Some(a)), a);
    assert_eq!(battle.instance_uid(a), 205);
    assert!(!battle.borned(a));
    assert_eq!(old.lock(&battle), None);
    assert_eq!(old.instance_uid(&battle), 0);
    let fresh = ObjectPtr::new(&battle, a);
    assert_eq!(fresh.lock(&battle), Some(a));
    assert_eq!(fresh.instance_uid(&battle), 205);
    battle.born(a, |_, _| {});
    assert_eq!(next_frame(&mut battle), [M(205), L(205)]);
}

#[test]
fn scripted_runs_preserve_receiver_order_across_counter_offsets() {
    fn run(counter: u32) -> Vec<Call> {
        let mut battle = BattleController::with_global_counter(42, counter);
        let a = spawn(&mut battle, Default);
        let b = spawn(&mut battle, Default);
        let mut c = None;
        let mut receivers = Vec::new();
        let calls = frame(&mut battle, |battle, event| {
            if !matches!(event, Phase(_)) {
                receivers.push(event);
            }
            if event == Tick(a) {
                battle.unregister_b_object(b);
                c = Some(spawn(battle, Default));
            }
        });
        let c = c.expect("A must create C during its tick");
        assert_eq!(receivers, [Tick(a), Tick(b), LateTick(a), LateTick(c)]);
        calls
    }
    let first = run(0);
    assert_eq!(first, run(0));
    assert_eq!(first, [M(1), M(2), L(1), L(3)]);
    assert_eq!(run(100), [M(101), M(102), L(101), L(103)]);
}

#[test]
fn completed_frame_clone_continues_then_mutates_independently() {
    let mut battle = BattleController::new(42);
    let a = spawn(&mut battle, Default);
    let ptr = ObjectPtr::new(&battle, a);
    spawn(&mut battle, SideA);
    battle.mark_player_active(SideA, false);
    assert_eq!(next_frame(&mut battle), [M(1), L(1)]);
    let mut saved = battle.clone();
    for state in [&mut battle, &mut saved] {
        assert_eq!(ptr.lock(state), Some(a));
        spawn(state, Default);
        assert_eq!(next_frame(state), [M(1), M(3), L(1), L(3)]);
    }
    battle.recycle(a);
    battle.mark_player_active(SideA, true);
    spawn(&mut battle, Default);
    assert_eq!(
        next_frame(&mut battle),
        [M(2), M(3), M(4), L(2), L(3), L(4)]
    );
    assert_eq!(saved.global_counter(), 3);
    assert_eq!(ptr.lock(&saved), Some(a));
    assert_eq!(next_frame(&mut saved), [M(1), M(3), L(1), L(3)]);
}

#[test]
fn birth_sets_flag_after_callback_and_repeated_birth_preserves_it() {
    let mut battle = BattleController::new(0);
    let a = battle.allocate(Default, None);
    let mut entries = Vec::new();
    for _ in 0..2 {
        battle.born(a, |battle, id| entries.push((id, battle.borned(id))));
        assert!(battle.borned(a));
    }
    assert_eq!(entries, [(a, false), (a, true)]);
    assert_eq!(battle.global_counter(), 1);
    assert_eq!(next_frame(&mut battle), [M(1), L(1)]);
}

#[test]
fn failed_creation_consumes_uid_before_birth() {
    let mut battle = BattleController::new(0);
    let failed = battle.allocate(Default, None);
    assert_eq!(battle.instance_uid(failed), 1);
    battle.recycle(failed);
    assert!(!battle.borned(failed));
    spawn(&mut battle, Default);
    assert_eq!(next_frame(&mut battle), [M(2), L(2)]);
}

#[test]
fn unregister_removes_one_occurrence_and_ignores_absent_members() {
    let (mut battle, [_, b, _]) = three();
    battle.register_b_object(b);
    let calls = frame(&mut battle, |battle, event| {
        if event == Phase(Boundary::PlayerOrReplayInput) {
            battle.unregister_b_object(b);
        }
    });
    assert_eq!(calls, [M(1), M(2), M(2), M(3), L(1), L(2), L(3)]);
    battle.unregister_b_object(b);
    assert_eq!(next_frame(&mut battle), [M(1), M(3), L(1), L(3)]);
    battle.unregister_b_object(b);
    assert_eq!(next_frame(&mut battle), [M(1), M(3), L(1), L(3)]);
}

#[test]
fn pending_receiver_observes_recycle_or_unborn_reallocation_at_entry() {
    for reuse in [false, true] {
        let (mut battle, [a, b, c]) = three();
        let mut entries = Vec::new();
        let calls = frame(&mut battle, |battle, event| {
            if let Tick(id) = event {
                entries.push((id, battle.instance_uid(id), battle.borned(id)));
                if id == a {
                    battle.recycle(b);
                    if reuse {
                        assert_eq!(battle.allocate(Default, Some(b)), b);
                    }
                }
            }
        });
        if reuse {
            assert_eq!(entries, [(a, 1, true), (b, 4, false), (c, 3, true)]);
            assert_eq!(calls, [M(1), M(4), M(3), L(1), L(3)]);
            battle.born(b, |_, _| {});
            assert_eq!(
                next_frame(&mut battle),
                [M(1), M(3), M(4), L(1), L(3), L(4)]
            );
        } else {
            assert_eq!(entries, [(a, 1, true), (b, 0, true), (c, 3, true)]);
            assert_eq!(calls, [M(1), M(0), M(3), L(1), L(3)]);
        }
    }
}

#[test]
fn frame_3123_shape_keeps_eight_recycled_projectiles_in_main_only() {
    let mut battle = BattleController::new(0);
    let first = spawn(&mut battle, Default);
    let pending = [Default; 8].map(|side| spawn(&mut battle, side));
    let mut receivers = Vec::new();
    let calls = frame(&mut battle, |battle, event| match event {
        Tick(id) if id == first => {
            for projectile in pending {
                battle.recycle(projectile);
            }
        }
        Tick(id) => {
            assert!(battle.borned(id));
            receivers.push(id);
        }
        _ => {}
    });
    assert_eq!(receivers, pending);
    assert_eq!(
        calls,
        [M(1), M(0), M(0), M(0), M(0), M(0), M(0), M(0), M(0), L(1)]
    );
}

#[test]
fn late_mutations_wait_for_the_next_snapshot() {
    let (mut battle, [a, b, _]) = three();
    let calls = frame(&mut battle, |battle, event| match event {
        LateTick(id) if id == a => {
            battle.recycle(b);
            assert_ne!(spawn(battle, Default), b);
        }
        LateTick(id) if battle.instance_uid(id) == 0 => {
            assert_eq!(id, b);
            assert!(battle.borned(id));
        }
        _ => {}
    });
    assert_eq!(calls, [M(1), M(2), M(3), L(1), L(0), L(3)]);
    assert_eq!(
        next_frame(&mut battle),
        [M(1), M(3), M(4), L(1), L(3), L(4)]
    );
}

#[test]
fn object_phase_callbacks_precede_builds_and_share_the_advanced_clock() {
    use Boundary::*;
    let mut battle = BattleController::new(0);
    let mut events = Vec::new();
    let mut ids = Vec::new();
    let calls = frame(&mut battle, |battle, event| {
        events.push(event);
        assert_eq!(battle.fixed_frame_cnt(), 1);
        assert_eq!(battle.fixed_play_time().raw_value(), 143_165_440);
        assert_eq!(battle.delta_play_time_fp(), battle.fixed_play_time());
        if let Phase(
            ObjectFixedUpdate | PlayerOrReplayInput | CoroutineSimulateTick | ObjectLateFixedUpdate,
        ) = event
        {
            ids.push(spawn(battle, Default));
        }
    });
    assert_eq!(calls, [M(1), L(1), L(2), L(3), L(4)]);
    assert_eq!(
        events,
        [
            Phase(Clock),
            Phase(ActivePlayers),
            Phase(ObjectFixedUpdate),
            Tick(ids[0]),
            Phase(BattleSystems),
            Phase(PlayerOrReplayInput),
            Phase(PhysicsAndDialog),
            Phase(CoroutineSimulateTick),
            Phase(GlobalBuffAndEnv),
            Phase(ObjectLateFixedUpdate),
            LateTick(ids[0]),
            LateTick(ids[1]),
            LateTick(ids[2]),
            LateTick(ids[3])
        ]
    );
    assert_eq!(
        next_frame(&mut battle),
        [M(1), M(2), M(3), M(4), L(1), L(2), L(3), L(4)]
    );
}

#[test]
fn pointer_from_recycled_instance_stays_null_after_reuse() {
    let mut battle = BattleController::new(0);
    let id = spawn(&mut battle, Default);
    battle.recycle(id);
    let ptr = ObjectPtr::new(&battle, id);
    assert_eq!(ptr.lock(&battle), None);
    assert_eq!(ptr.instance_uid(&battle), 0);

    assert_eq!(battle.allocate(Default, Some(id)), id);
    let uid = battle.instance_uid(id);
    assert_ne!(uid, 0);
    assert_eq!(ptr.lock(&battle), None);
    assert_eq!(ptr.instance_uid(&battle), 0);
    let fresh = ObjectPtr::new(&battle, id);
    assert_eq!(fresh.lock(&battle), Some(id));
    assert_eq!(fresh.instance_uid(&battle), uid);
}

#[test]
fn birth_does_not_mark_a_replacement_allocation_born() {
    let mut battle = BattleController::new(0);
    let id = battle.allocate(Default, None);
    battle.born(id, |b, id| {
        b.recycle(id);
        b.allocate(Default, Some(id));
    });
    assert!(!battle.borned(id));
}

#[test]
fn pointer_from_wrapped_zero_stays_null_after_birth() {
    let mut battle = BattleController::with_global_counter(0, u32::MAX);
    let id = battle.allocate(Default, None);
    assert_eq!(battle.instance_uid(id), 0);
    let ptr = ObjectPtr::new(&battle, id);
    assert_eq!(ptr.lock(&battle), None);
    assert_eq!(ptr.instance_uid(&battle), 0);

    battle.born(id, |_, _| {});
    for pointer in [ptr, ObjectPtr::new(&battle, id)] {
        assert_eq!(pointer.lock(&battle), None);
        assert_eq!(pointer.instance_uid(&battle), 0);
    }
}

fn attempt_occupied_reuse(counter: u32, uid: u32) {
    let mut battle = BattleController::with_global_counter(0, counter);
    let id = spawn(&mut battle, Default);
    assert_eq!(battle.instance_uid(id), uid);
    let panic = catch_unwind(AssertUnwindSafe(|| battle.allocate(Default, Some(id))))
        .expect_err("occupied instance was reused");
    assert_eq!(battle.global_counter(), uid);
    assert_eq!(battle.instance_uid(id), uid);
    assert!(battle.borned(id));
    resume_unwind(panic);
}

#[test]
#[should_panic(expected = "reuse must be None or a recycled instance")]
fn occupied_reuse_panics_before_consuming_uid() {
    attempt_occupied_reuse(0, 1);
}

#[test]
#[should_panic(expected = "reuse must be None or a recycled instance")]
fn wrapped_zero_is_still_occupied() {
    attempt_occupied_reuse(u32::MAX, 0);
}
