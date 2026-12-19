mod common;

use arknights_sim::engine::{BattleController, Enemy, Phase, SchedulerCounts, TickEvent};
use arknights_sim::stage::Stage;
use arknights_sim::trace::{Event, Kind, Record};
use common::{CUT, DEMON, ID, LEVEL, MIRROR, Root, SLIME, TABLE};
use serde_json::json;
use std::sync::Arc;

// Addendum §3.5; errata 1:163 supplies the rx seed and counter for main_00-02.
const SEED: i32 = 78182649;
const MAIN_COUNTER: u32 = 26;
const D1_STAGE: &str = "main_00-02";
const D1_END: u32 = 3958;

fn stage(id: &str) -> Arc<Stage> {
    Arc::new(Stage::load(&MIRROR, id, &TABLE).unwrap_or_else(|e| panic!("{id}: {e}")))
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

#[test]
fn e2_spawn_then_twelve_phase_three_ticks() {
    // fin:1077, 808–809; spawn-count ruling:52 (A:0 uid 29), errata 1:57 (MOVE).
    let mut battle = recorded(stage(ID), MAIN_COUNTER);
    advance_to(&mut battle, 168);
    let mut samples = battle.trace().unwrap().records.iter().filter(|r| {
        matches!(
            r.event,
            Event::Spawn { uid: 29, .. } | Event::Tick { uid: 29, .. }
        )
    });
    assert_eq!(samples.clone().count(), 13, "E2 {ID} uid 29 through F168");
    let spawn = Record {
        frame: 156,
        phase: Some(Phase::CoroutineSimulateTick),
        event: Event::Spawn {
            uid: 29,
            prefab_key: SLIME.into(),
            route_index: 2,
            position: (0x41000000, 0x40000000),
            counts: SchedulerCounts {
                wave_enemies: 1,
                final_enemies: 1,
                spawned_enemies_cnt: 1,
                spawned_waves_cnt: 0,
                finished_enemies_cnt: 0,
            },
        },
    };
    assert_eq!(samples.next(), Some(&spawn), "E2 {ID} F156");
    for (frame, x, vx) in [
        (157, 0x41000000, 0x00000000),
        (158, 0x40ffdbf5, 0xbe088880),
        (159, 0x40ff9ce0, 0xbe6ca858),
        (160, 0x40ff4a23, 0xbe9b0a84),
        (161, 0x40fee979, 0xbeb5f6a3),
        (162, 0x40fe7e28, 0xbec9b4dd),
        (163, 0x40fe0aa6, 0xbed82f4c),
        (164, 0x40fd9168, 0xbee2cd59),
        (165, 0x40fd1412, 0xbeea9696),
        (166, 0x40fc9446, 0xbef04c4c),
        (167, 0x40fc1206, 0xbef47c37),
        (168, 0x40fb8e22, 0xbef78e4a),
    ] {
        let tick = Record {
            frame,
            phase: Some(Phase::ObjectFixedUpdate),
            event: Event::Tick {
                uid: 29,
                state: true,
                cursor_index: 0,
                position: (x, 0x40000000),
                velocity: (vx, 0),
            },
        };
        assert_eq!(samples.next(), Some(&tick), "E2 {ID} F{frame}");
    }
}

#[test]
fn e1t_tick_text_matches_six_native_recordings() {
    // Addendum:339–348,371; E0.1 digests.txt:29,38,42,33,34,40 in row order.
    // Include the finish frame. Only main_00-01's last native tick precedes it (F2619).
    for (id, counter, finish, last_tick, count, pin) in [
        (ID, MAIN_COUNTER, 2620, 2619, 7106, 0x5e1b0fd6b8289bd8),
        ("main_04-02", 29, 1804, 1804, 6375, 0xf5ab9f537d14a339),
        ("wk_melee_1", 189, 2299, 2299, 7325, 0xf17c5981089f4b6e),
        ("main_00-09", 75, 1387, 1387, 11213, 0xdf8ded9c603febf9),
        ("main_00-10", 29, 1457, 1457, 5170, 0x9ce7e64d08d0897b),
        ("wk_armor_1", 139, 2213, 2213, 15302, 0x9d42b228e47863e5),
    ] {
        let mut battle = recorded(stage(id), counter);
        advance_to(&mut battle, finish);
        assert_eq!(battle.fixed_frame_cnt(), finish, "{id} inclusive end");
        // fin:826–838: Display supplies the exact phase-first line. The extractor
        // replaces each F header with the bare frame and a space on each tick line.
        let text = battle.trace().unwrap().to_string();
        let mut frame = "";
        let mut last = "";
        let mut ticks = 0;
        let mut hash = 0xcbf29ce484222325_u64;
        for line in text.split_inclusive('\n') {
            if let Some(number) = line.strip_prefix("F ") {
                frame = number.trim_end();
            } else if line.split(' ').nth(1) == Some("tick") {
                ticks += 1;
                last = frame;
                for byte in frame.bytes().chain([b' ']).chain(line.bytes()) {
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
                }
            }
        }
        assert_eq!(last, last_tick.to_string(), "{id} last tick");
        assert_eq!(ticks, count, "{id} tick count");
        assert_eq!(hash, pin, "{id} tick text: {hash:016x} != {pin:016x}");
    }
}

#[test]
fn p1_spawns_use_the_pool_before_same_frame_recycles() {
    // fin:1060,1080; static-only after F32. R3 design ruling:107–108 (M25, M26).
    let mut cut = CUT.clone();
    cut[LEVEL]["enemyDbRefs"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "useDb": true, "id": DEMON, "level": 0, "overwrittenData": null
        }));
    let actions = [0.0, 1.0, 24.75, 25.25].map(|delay| {
        json!({
            "actionType": 0, "key": DEMON, "routeIndex": 2, "preDelay": delay,
            "count": 1, "interval": 0, "autoPreviewRoute": false
        })
    });
    cut[LEVEL]["waves"] = json!([{
        "preDelay": 0, "postDelay": 0, "maxTimeWaitingForNextWave": -1,
        "fragments": [{"preDelay": 0, "actions": actions}]
    }]);
    let stage = Root::write(&cut).load(&TABLE).unwrap();
    let mut battle = recorded(Arc::new(stage), 100);
    advance_to(&mut battle, 762);
    let records = &battle.trace().unwrap().records;
    let feet: Vec<_> = records
        .iter()
        .filter_map(|r| match r.event {
            Event::Foot { uid, offset } => Some((r.frame, uid, offset)),
            _ => None,
        })
        .collect();
    assert_eq!(
        feet,
        [
            (1, 101, (0, 0xbe4e7038)),
            (32, 102, (0, 0xbe4e6450)),
            (746, 103, (0, 0xbe4e6450)),
            (762, 104, (0, 0xbe4e7038)),
        ],
        "P1 foot offsets: {feet:x?}"
    );
    let order: Vec<_> = records
        .iter()
        .filter(|r| r.frame == 746 && r.phase == Some(Phase::CoroutineSimulateTick))
        .filter_map(|r| match r.event {
            Event::Foot { uid, .. } => Some((Kind::Foot, uid)),
            Event::Spawn { uid, .. } => Some((Kind::Spawn, uid)),
            Event::Recycle { uid, .. } => Some((Kind::Recycle, uid)),
            _ => None,
        })
        .collect();
    assert_eq!(
        order,
        [(Kind::Foot, 103), (Kind::Spawn, 103), (Kind::Recycle, 101)],
        "P1 F746 P7"
    );
}

// D1 (fin:1081,793; addendum:340): compare the complete Display text through F3958.
fn assert_same_replay(mut a: BattleController, mut b: BattleController) {
    advance_to(&mut a, D1_END);
    advance_to(&mut b, D1_END);
    assert!(
        a.trace().unwrap().to_string() == b.trace().unwrap().to_string(),
        "D1 {D1_STAGE} trace text differs through F{D1_END}"
    );
}

#[test]
fn d1_repeated_battles_have_identical_trace_text() {
    let stage = stage(D1_STAGE);
    assert_same_replay(
        recorded(stage.clone(), MAIN_COUNTER),
        recorded(stage, MAIN_COUNTER),
    );
}

#[test]
fn d1_clone_at_frame_1000_preserves_trace_and_continuation() {
    let mut battle = recorded(stage(D1_STAGE), MAIN_COUNTER);
    advance_to(&mut battle, 1000);
    assert_same_replay(battle.clone(), battle);
}

fn position_bits(enemy: &Enemy) -> (u32, u32) {
    let (x, y) = enemy.map_position();
    (x.to_bits(), y.to_bits())
}

#[test]
fn d1_recording_preserves_enemy_state_each_frame() {
    // fin:766,1081: registry order is UID order, including finished enemies until recycle.
    let stage = stage(D1_STAGE);
    let mut traced = recorded(stage.clone(), MAIN_COUNTER);
    let mut plain = BattleController::with_global_counter(SEED, MAIN_COUNTER);
    plain.start_game(stage);
    let snapshot = |battle: &BattleController| {
        battle
            .enemies()
            .map(|(id, e)| {
                (
                    battle.instance_uid(id),
                    position_bits(e),
                    e.state(),
                    e.cursor_index(),
                )
            })
            .collect::<Vec<_>>()
    };
    for frame in 1..=D1_END {
        traced.on_tick(|_, _| {});
        plain.on_tick(|_, _| {});
        assert_eq!(
            snapshot(&plain),
            snapshot(&traced),
            "D1 {D1_STAGE} F{frame}"
        );
    }
}

#[test]
fn phase_three_callback_sees_the_completed_enemy_tick() {
    // R3 design ruling:69; fin:809,1077. F158 is uid 29's first nonzero displacement.
    let mut battle = recorded(stage(ID), MAIN_COUNTER);
    advance_to(&mut battle, 157);
    let mut observed = None;
    battle.on_tick(|battle, event| {
        if let TickEvent::Tick(id) = event {
            if battle.instance_uid(id) == 29 {
                let (_, enemy) = battle.enemies().find(|&(slot, _)| slot == id).unwrap();
                observed = Some(position_bits(enemy));
            }
        }
    });
    let tick = battle
        .trace()
        .unwrap()
        .records
        .iter()
        .find_map(|r| match r {
            Record {
                frame: 158,
                phase: Some(Phase::ObjectFixedUpdate),
                event: Event::Tick {
                    uid: 29, position, ..
                },
            } => Some(*position),
            _ => None,
        })
        .expect("F158 P3 tick 29");
    assert_eq!(observed, Some(tick), "{ID} F158 P3 callback for uid 29");
}

#[test]
#[should_panic(expected = "caller bug: recycle")]
fn public_recycle_rejects_an_enemy_slot() {
    // fin:792,1077 as amended by R3 design ruling:81,103 (F13).
    let mut battle = recorded(stage(ID), MAIN_COUNTER);
    advance_to(&mut battle, 156);
    let (id, _) = battle
        .enemies()
        .find(|&(id, _)| battle.instance_uid(id) == 29)
        .unwrap();
    battle.recycle(id);
}
