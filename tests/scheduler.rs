mod common;

use arknights_sim::engine::{BattleController, EnemyState, Phase, PlayerSide, SchedulerCounts};
use arknights_sim::stage::Stage;
use arknights_sim::trace::{Event, Record};
use common::{CUT, ID, LEVEL, MIRROR, Root, SLIME, TABLE};
use serde_json::{Value, json};
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

// Addendum §3.5: main_00-01 and main_04-02 share the battle seed, not the counter.
const SEED: i32 = 78182649;
// All eleven spawns precede the last wave poll (xrev2 §3.10), hence F2620 − 1 suffices.
const MAIN_WINDOW: u32 = 2619;

fn stage(id: &str) -> Arc<Stage> {
    Arc::new(Stage::load(&MIRROR, id, &TABLE).unwrap())
}

fn recorded(stage: Arc<Stage>, counter: u32) -> BattleController {
    let mut battle = BattleController::with_global_counter(SEED, counter);
    battle.record_trace();
    battle.start_game(stage);
    battle
}

fn advance_to(battle: &mut BattleController, frame: u32) {
    for _ in battle.fixed_frame_cnt()..frame {
        battle.on_tick(|_, _| {});
    }
}

fn slime(route: usize, delay: u32, count: u32, preview: bool) -> Value {
    json!({
        "actionType": 0, "key": SLIME, "routeIndex": route, "preDelay": delay,
        "count": count, "interval": 1, "autoPreviewRoute": preview
    })
}

// fin:1060: only replace waves. Routes 3–5 are already usable WALK routes (xrev3 §3.7).
fn synthetic(delay: u32, actions: &[Value]) -> BattleController {
    let mut cut = CUT.clone();
    cut[LEVEL]["waves"] = json!([{
        "preDelay": 0, "postDelay": 0, "maxTimeWaitingForNextWave": -1,
        "fragments": [{"preDelay": delay, "actions": actions}]
    }]);
    recorded(Arc::new(Root::write(&cut).load(&TABLE).unwrap()), 100)
}

fn records(battle: &BattleController) -> impl Iterator<Item = &Record> {
    battle.trace().unwrap().records.iter()
}

fn phase7(frame: u32, event: Event) -> Record {
    Record {
        frame,
        phase: Some(Phase::CoroutineSimulateTick),
        event,
    }
}

// fin §4.3: each dispatched queue entry gets its own action, even for one multi-spawn.
fn action(frame: u32, queue_index: usize, action_type: u32) -> Record {
    phase7(
        frame,
        Event::Action {
            wave: 0,
            fragment: 0,
            queue_index,
            action_type,
        },
    )
}

// Spawn-count ruling §2: both lists have been appended to, no wave or enemy has finished.
fn counts(wave_enemies: usize, final_enemies: usize, spawned_enemies_cnt: u32) -> SchedulerCounts {
    SchedulerCounts {
        wave_enemies,
        final_enemies,
        spawned_enemies_cnt,
        spawned_waves_cnt: 0,
        finished_enemies_cnt: 0,
    }
}

const ROUTE_2_START: (u32, u32) = (0x41000000, 0x40000000);

fn route_2_spawn(frame: u32, uid: u32, counts: SchedulerCounts) -> Record {
    phase7(
        frame,
        Event::Spawn {
            uid,
            prefab_key: SLIME.into(),
            route_index: 2,
            position: ROUTE_2_START,
            counts,
        },
    )
}

#[test]
fn s1_fragment_delay_and_interval_include_the_dispatch_resume() {
    // fin:1072: F1 + N(2) = F61, then one executor resume + N(1) = F92.
    let mut battle = synthetic(2, &[slime(2, 0, 2, false)]);
    let start = Record {
        frame: 0,
        phase: None,
        event: Event::Wave {
            index: 0,
            start: true,
        },
    };
    assert_eq!(
        battle.trace().unwrap().records.first(),
        Some(&start),
        "S1 at start_game"
    );
    advance_to(&mut battle, 92);
    let records: Vec<_> = records(&battle)
        .filter(|r| {
            matches!(
                r.event,
                Event::Wave { start: true, .. }
                    | Event::Action { .. }
                    | Event::Foot { .. }
                    | Event::Spawn { .. }
            )
        })
        .cloned()
        .collect();
    let offset = (0x3c23d800, 0xbe4cccd0);
    assert_eq!(
        records,
        [
            start,
            action(61, 0, 0),
            phase7(61, Event::Foot { uid: 101, offset }),
            route_2_spawn(61, 101, counts(1, 1, 1)),
            action(92, 1, 0),
            phase7(92, Event::Foot { uid: 102, offset }),
            route_2_spawn(92, 102, counts(2, 2, 2)),
        ],
        "S1 F0–F92"
    );
}

#[test]
fn s1_enemies_are_born_and_counted_on_the_dispatch_frame() {
    // fin:1072, §4.2; xrev2 §3.7: Born lasts through dispatch, not necessarily the next tick.
    let mut battle = synthetic(2, &[slime(2, 0, 2, false)]);
    for frame in 0..=92 {
        advance_to(&mut battle, frame);
        let expected: &[u32] = match frame {
            0..=60 => &[],
            61..=91 => &[101],
            _ => &[101, 102],
        };
        let uids: Vec<_> = battle
            .enemies()
            .map(|(id, _)| battle.instance_uid(id))
            .collect();
        assert_eq!(uids, expected, "S1 registry F{frame}");
        let expected_counts = match frame {
            61 => counts(1, 1, 1),
            92 => counts(2, 2, 2),
            _ => continue,
        };
        assert_eq!(
            battle.game().unwrap().counts(),
            expected_counts,
            "S1 F{frame}"
        );
        let (_, enemy) = battle.enemies().last().unwrap();
        let (x, y) = enemy.map_position();
        assert_eq!(enemy.prefab_key(), SLIME, "S1 F{frame}");
        assert_eq!((x.to_bits(), y.to_bits()), ROUTE_2_START, "S1 F{frame}");
        assert_eq!(enemy.state(), Some(EnemyState::Born), "S1 F{frame}");
    }
}

#[test]
fn s2_generated_previews_consume_uids_before_both_spawns() {
    // fin:1073, §4.3 and xrev2 §§3.5–6: sorted offsets 3−3, 0.3 (type 1), 3, 4 (type 0).
    // Dispatch indices 0 through 3 at F1, +1+N(0.3)=11, +1+N(2.7)=93, +1+N(1)=124.
    let mut battle = synthetic(0, &[slime(2, 3, 2, true)]);
    advance_to(&mut battle, 124);
    let records: Vec<_> = records(&battle)
        .filter(|r| {
            matches!(
                r.event,
                Event::Action { .. } | Event::Allocate { .. } | Event::Spawn { .. }
            )
        })
        .cloned()
        .collect();
    assert_eq!(
        records,
        [
            action(1, 0, 1),
            phase7(1, Event::Allocate { uid: 101 }),
            action(11, 1, 1),
            phase7(11, Event::Allocate { uid: 102 }),
            action(93, 2, 0),
            route_2_spawn(93, 103, counts(1, 1, 1)),
            action(124, 3, 0),
            route_2_spawn(124, 104, counts(2, 2, 2)),
        ],
        "S2 F0–F124"
    );
}

#[test]
fn s3_native_sort_swaps_equal_time_spawns() {
    // fin:1074: the first dispatch at F1 requires zero fragment delay; interval is unused at count 1.
    let mut battle = synthetic(
        0,
        &[
            slime(2, 0, 1, false),
            slime(3, 0, 1, false),
            slime(4, 1, 1, false),
            slime(5, 0, 1, false),
        ],
    );
    advance_to(&mut battle, 34);
    let mut records =
        records(&battle).filter(|r| matches!(r.event, Event::Action { .. } | Event::Spawn { .. }));
    // fin §4.3: queue indices follow the sorted entries, not the source action indices.
    for (frame, index, uid, route, expected_counts) in [
        (1, 0, 101, 5, counts(1, 1, 1)),
        (2, 1, 102, 3, counts(2, 2, 2)),
        (3, 2, 103, 2, counts(3, 3, 3)),
        (34, 3, 104, 4, counts(4, 4, 4)),
    ] {
        assert_eq!(
            records.next(),
            Some(&action(frame, index, 0)),
            "S3 F{frame}"
        );
        let row = records.next();
        let Some(Record {
            frame: actual,
            phase: Some(Phase::CoroutineSimulateTick),
            event:
                Event::Spawn {
                    uid: id,
                    route_index,
                    counts,
                    ..
                },
        }) = row
        else {
            panic!("S3 F{frame}: expected phase 7 spawn, got {row:?}");
        };
        assert_eq!(
            (*actual, *id, *route_index, *counts),
            (frame, uid, route, expected_counts),
            "S3 F{frame}"
        );
    }
    assert_eq!(records.next(), None, "S3 extra dispatch through F34");
}

#[test]
fn e3_map_draws_both_axes_even_for_zero_jitter() {
    // fin:1078, xrev3 §3.6: route 2 consumes the first pair even with zero range.
    let mut battle = recorded(stage(ID), 26);
    advance_to(&mut battle, MAIN_WINDOW);
    let positions: Vec<_> = records(&battle)
        .filter_map(|r| match r.event {
            Event::Spawn { position, .. } => Some(position),
            _ => None,
        })
        .collect();
    let expected = [
        (0x41000000, 0x40000000),
        (0x4104b296, 0x3ff2d42c),
        (0x4100559b, 0x3fe5e69b),
        (0x4100c505, 0x3fe59b3d),
        (0x41023a93, 0x400e8588),
        (0x40f74880, 0x400c816f),
        (0x4101b22d, 0x4004a71e),
        (0x40fbfbe7, 0x3ff71759),
        (0x40fb59b4, 0x3ff4fdf4),
        (0x40fd81d8, 0x400ff141),
        (0x41000000, 0x40000000),
    ];
    assert_eq!(positions.len(), expected.len(), "E3 spawn count");
    for (i, (actual, pair)) in positions.into_iter().zip(expected).enumerate() {
        assert_eq!(actual, pair, "E3 spawn #{}: {actual:08x?}", i + 1);
    }
}

#[test]
fn e4_foot_offsets_distinguish_pooled_and_fresh_holders() {
    // fin:1079, B1: demon 39 uses the rounded load temporary; 41 still needs a fresh holder.
    let mut battle = recorded(stage("main_04-02"), 29);
    advance_to(&mut battle, 1753);
    let feet: Vec<_> = records(&battle)
        .filter_map(|r| match r.event {
            Event::Foot { uid, offset } => Some((r.frame, uid, offset)),
            _ => None,
        })
        .collect();
    assert_eq!(
        feet,
        [
            (93, 32, (0, 0xbe4cccd0)),
            (199, 33, (0, 0xbe4cccd0)),
            (545, 34, (0, 0xbe4cccd0)),
            (816, 35, (0, 0xbe4cccd0)),
            (968, 37, (0, 0xbe4cccd0)),
            (1060, 39, (0, 0xbe4e7040)),
            (1061, 40, (0, 0xbe4cccd0)),
            (1753, 41, (0, 0xbe4e6450)),
        ],
        "E4 (frame, uid, offset)"
    );
}

#[test]
fn d2_counter_changes_only_the_header_counter_and_uids() {
    // fin:1082: 73 − 26 = 47, including preview allocations.
    let stage = stage(ID);
    let mut base = recorded(stage.clone(), 26);
    let mut shifted = recorded(stage, 73);
    advance_to(&mut base, MAIN_WINDOW);
    advance_to(&mut shifted, MAIN_WINDOW);
    let mut expected = base.trace().unwrap().clone();
    assert_eq!(expected.header.counter, 26);
    expected.header.counter = 73;
    for record in &mut expected.records {
        match &mut record.event {
            Event::Allocate { uid }
            | Event::Foot { uid, .. }
            | Event::Spawn { uid, .. }
            | Event::Tick { uid, .. }
            | Event::Finish { uid, .. }
            | Event::Recycle { uid, .. } => *uid += 47,
            Event::Wave { .. } | Event::Action { .. } | Event::FinishGame { .. } => {}
        }
    }
    let actual = shifted.trace().unwrap();
    assert_eq!(actual.header, expected.header, "D2 header");
    assert_eq!(actual.records.len(), expected.records.len(), "D2 length");
    for (i, (a, b)) in actual.records.iter().zip(&expected.records).enumerate() {
        assert_eq!(a, b, "D2 record #{i} at F{}", b.frame);
    }
    assert_eq!(actual.to_string(), expected.to_string(), "D2 text");
}

#[test]
fn c1_recording_without_a_game_preserves_the_tick_stream() {
    // fin:703,1084: include object callbacks as well as phase boundaries.
    fn bounds<T: Clone + Send + Sync + UnwindSafe + RefUnwindSafe>() {}
    bounds::<BattleController>();
    let mut plain = BattleController::new(SEED);
    let id = plain.allocate(PlayerSide::Default, None);
    plain.born(id, |_, _| {});
    let mut recording = plain.clone();
    recording.record_trace();
    for frame in 1..=300 {
        let mut expected = Vec::new();
        let mut actual = Vec::new();
        plain.on_tick(|_, event| expected.push(event));
        recording.on_tick(|_, event| actual.push(event));
        assert_eq!(actual, expected, "C1 F{frame}");
        assert!(recording.game().is_none(), "C1 F{frame}");
        assert!(
            recording.trace().is_none_or(|t| t.records.is_empty()),
            "C1 F{frame}"
        );
    }
}

// fin:1081,793: compare public state without assuming whether older enemies have moved.
fn assert_same_state(a: &BattleController, b: &BattleController, frame: u32) {
    let id = a.game().unwrap().stage().stage_id();
    let enemies = |battle: &BattleController| {
        battle
            .enemies()
            .map(|(id, enemy)| {
                let (x, y) = enemy.map_position();
                (
                    battle.instance_uid(id),
                    x.to_bits(),
                    y.to_bits(),
                    enemy.state(),
                    enemy.cursor_index(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(a.fixed_frame_cnt(), frame, "D1 {id} original");
    assert_eq!(b.fixed_frame_cnt(), frame, "D1 {id} comparison");
    assert_eq!(enemies(a), enemies(b), "D1 {id} enemies F{frame}");
    let (a, b) = (a.game().unwrap(), b.game().unwrap());
    assert_eq!(a.counts(), b.counts(), "D1 {id} counts F{frame}");
    assert_eq!(a.life_point(), b.life_point(), "D1 {id} life F{frame}");
}

#[test]
fn d1_recording_does_not_change_public_state() {
    let stage = stage(ID);
    let mut traced = recorded(stage.clone(), 26);
    let mut plain = BattleController::with_global_counter(SEED, 26);
    assert!(plain.trace().is_none());
    plain.start_game(stage);
    // fin:1077,1081: bracket the first spawn and sample the rest of the E3 window.
    for frame in [0, 155, 156, 157, 1000, MAIN_WINDOW] {
        advance_to(&mut traced, frame);
        advance_to(&mut plain, frame);
        assert!(plain.trace().is_none(), "D1 F{frame}");
        assert_same_state(&traced, &plain, frame);
    }
}

#[test]
fn d1_mid_run_clone_shares_the_stage_and_continues_the_trace() {
    // fin:793,1081: clone at F1000 and stop one frame before the addendum §3.5 boundary.
    // E4 exercises the clone's pool after F1000 without waiting for a wave release.
    for (id, counter, end) in [("main_00-02", 26, 3957), ("main_04-02", 29, 1803)] {
        let mut original = recorded(stage(id), counter);
        advance_to(&mut original, 1000);
        let mut copy = original.clone();
        assert!(
            std::ptr::eq(
                original.game().unwrap().stage(),
                copy.game().unwrap().stage()
            ),
            "{id} stage"
        );
        assert_same_state(&original, &copy, 1000);
        let prefix = copy.trace().unwrap().to_string();
        assert_eq!(original.trace().unwrap().to_string(), prefix, "{id} F1000");
        advance_to(&mut original, end);
        assert_eq!(
            copy.trace().unwrap().to_string(),
            prefix,
            "{id} clone changed with original"
        );
        advance_to(&mut copy, end);
        assert_same_state(&original, &copy, end);
        assert_eq!(
            original.trace().unwrap().to_string(),
            copy.trace().unwrap().to_string(),
            "{id} F{end}"
        );
    }
}

#[test]
fn trace_header_uses_start_inputs_in_stage_order() {
    // fin:791,818–823: compare the loaded inputs, never pin the digests (addendum G4).
    let stage = stage(ID);
    let battle = recorded(stage.clone(), 26);
    let header = &battle.trace().unwrap().header;
    assert_eq!(header.stage_id, ID);
    assert_eq!((header.seed, header.counter), (SEED, 26));
    assert_eq!(header.inputs, stage.inputs());
}

// fin:792: caller errors before the first tick and after start_game.
#[test]
#[should_panic(expected = "record_trace")]
fn recording_cannot_start_after_the_game() {
    let mut battle = BattleController::new(SEED);
    battle.start_game(stage(ID));
    battle.record_trace();
}

#[test]
#[should_panic(expected = "twice")]
fn start_game_cannot_run_twice() {
    let stage = stage(ID);
    let mut battle = recorded(stage.clone(), 26);
    battle.start_game(stage);
}

#[test]
#[should_panic(expected = "tick")]
fn start_game_cannot_follow_a_tick() {
    let mut battle = BattleController::new(SEED);
    battle.on_tick(|_, _| {});
    battle.start_game(stage(ID));
}
