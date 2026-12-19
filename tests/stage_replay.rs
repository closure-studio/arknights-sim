mod common;

use arknights_sim::engine::{
    BattleController, GameResult,
    GameResult::{Lose, Win},
    Phase, SchedulerCounts, TickEvent,
};
use arknights_sim::trace::{Comparison, Difference, Event, Kind, Record, Trace, compare};
use common::replay::{E2, advance_to, demon, pool_battle, recorded, scenario, slime, stage};
use common::{PREFABS, STORY, fnv1a64};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use Phase::{CoroutineSimulateTick as P7, ObjectFixedUpdate as P3};

// Addendum:339–352,370; errata 1:163 (common SEED). Last F and phase: local reference.
// Local E0 digests: stage, counter, outcome, remaining life, frame, phase, records, record FNV.
type Pin = (&'static str, u32, GameResult, i32, u32, Phase, usize, u64);
#[rustfmt::skip] // Keep the fourteen local E0 rows directly comparable.
const PINS: [Pin; 14] = [
    ("main_00-01", 26, Win, 9, 2620, P7, 7187, 0x36378a58268edee5),
    ("main_00-02", 26, Win, 1, 3958, P7, 8422, 0x3476ad8c7b484f81),
    ("main_00-04", 27, Lose, 0, 3689, P3, 11243, 0x838ecc2f200e54fd),
    ("main_00-05", 85, Lose, 0, 2839, P3, 9678, 0x3da5abbb5f766d86),
    ("main_00-09", 75, Lose, 0, 1387, P3, 11349, 0x22df1b06b0eefd18),
    ("main_00-10", 29, Lose, 0, 1457, P3, 5241, 0xf11cda1f7425d79a),
    ("main_01-01", 146, Lose, 0, 1940, P3, 4829, 0x115511952a3efd12),
    ("main_01-09", 28, Lose, 0, 2335, P3, 7894, 0x6dba01918acd3a6f),
    ("main_02-01", 87, Lose, 0, 1662, P3, 8241, 0xfabf48bc20b0bd86),
    ("main_04-02", 29, Lose, 0, 1804, P3, 6418, 0x0f2529f926014968),
    ("main_06-01", 136, Lose, 0, 1820, P3, 4414, 0x0ee89281a0c94162),
    ("wk_armor_1", 139, Lose, 0, 2213, P3, 15380, 0xf33d396470e69fef),
    ("wk_armor_2", 179, Lose, 0, 2175, P3, 10114, 0xc59f8505d7669aa8),
    ("wk_melee_1", 189, Lose, 0, 2299, P3, 7422, 0xe19f3db7bd4472dc),
];

// E1, K1 and T1 share the same immutable simulated battles, not a second set of fixtures.
static RUNS: LazyLock<BTreeMap<&str, BattleController>> = LazyLock::new(|| {
    PINS.map(|(id, counter, _, _, end, ..)| {
        let mut battle = recorded(stage(id), counter);
        finish(&mut battle, end);
        (id, battle)
    })
    .into()
});

#[test]
fn e1_native_battles_match_through_the_last_record() {
    for (id, _, result, life, end, phase, count, pin) in PINS {
        let battle = &RUNS[id];
        let game = battle.game().unwrap();
        assert_eq!(game.result(), Some(result), "{id} expected finish F{end}");
        assert_eq!(game.life_point(), life, "{id} life");
        let trace = battle.trace().unwrap();
        let last = trace
            .records
            .last()
            .unwrap_or_else(|| panic!("{id} empty trace"));
        assert_eq!(last.frame, end, "{id} last frame");
        assert_eq!(last.phase, Some(phase), "{id} F{end}");
        assert_eq!(trace.records.len(), count, "{id} records");
        let text = trace.to_string();
        // Addendum G4: include the first F and the final LF, never the input header.
        let start = text
            .find("\nF ")
            .unwrap_or_else(|| panic!("{id} missing F"))
            + 1;
        let hash = fnv1a64(&text.as_bytes()[start..]);
        assert_eq!(hash, pin, "{id} record text {hash:016x} != {pin:016x}");
        let parsed = Trace::parse(&text).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(&parsed == trace, "{id} parsed trace");
        assert!(parsed.to_string() == text, "{id} Display round trip");
        assert_eq!(battle.fixed_frame_cnt(), end, "{id} finish frame");
    }
}

#[test]
#[should_panic(expected = "on_tick called after the game finished at frame 2620")]
fn e1_cannot_tick_after_the_winning_frame() {
    // fin:792, arb:426, addendum:339.
    RUNS["main_00-01"].clone().on_tick(|_, _| {});
}

#[test]
fn e1_lethal_frame_still_reaches_late_update() {
    // arb:422; addendum:341. The last enemy leaks, so the trace alone cannot see phase 9.
    let mut battle = recorded(stage("main_00-04"), 27);
    advance_to(&mut battle, 3688);
    let mut late = None;
    battle.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::ObjectLateFixedUpdate) {
            late = Some((b.fixed_frame_cnt(), b.game().unwrap().result()));
        }
    });
    assert_eq!(late, Some((3689, Some(Lose))), "main_00-04 F3689 P9");
}

#[test]
fn k1_admitted_signatures_and_components_are_witnessed_by_spawns() {
    // Addendum:373(a). Never infer the replayed set from the loader or the level files.
    let replayed: BTreeSet<_> = RUNS
        .values()
        .flat_map(|b| &b.trace().unwrap().records)
        .filter_map(|r| match &r.event {
            Event::Spawn { prefab_key, .. } => Some(prefab_key.as_str()),
            _ => None,
        })
        .collect();
    for key in &replayed {
        PREFABS
            .admit_enemy(key)
            .unwrap_or_else(|e| panic!("K1(a) {key}: {e}"));
    }
    // fin:876–887,913–914: read the signature directly from schema slots, not the loader's rendered input.
    let schema: Vec<Value> = serde_json::from_slice(
        &std::fs::read(format!("{}/schema.json", common::PREFAB_DIR)).unwrap(),
    )
    .unwrap();
    let mut admitted = BTreeMap::new();
    for key in PREFABS
        .enemy_keys()
        .filter(|k| PREFABS.admit_enemy(k).is_ok())
    {
        let objects: Vec<Value> = serde_json::from_str(PREFABS.enemy_record(key).unwrap()).unwrap();
        let object = |ty: &str| objects.iter().find(|o| o[1] == ty).unwrap();
        let field = |ty: &str, name: &str| {
            let fields = schema.iter().find(|t| t["type"] == ty).unwrap()["tree"][3]
                .as_array()
                .unwrap();
            object(ty)[2][fields.iter().position(|f| f[1] == name).unwrap()].clone()
        };
        let graphic = objects
            .iter()
            .find(|o| o[1] == "GameObject" && o[2][2] == "Graphic")
            .unwrap();
        let transform = objects
            .iter()
            .find(|o| o[1] == "Transform" && o[2][0][1] == graphic[0])
            .unwrap();
        let position = &transform[2][2];
        let movement = "Torappu.Battle.MoveController";
        let signature = json!([
            field(movement, "_steeringFactor"),
            field(movement, "_maxSteeringForce"),
            field(movement, "_halfBodyWidth"),
            position[0],
            position[1],
            field("Torappu.Battle.Enemy", "_height"),
            field("Torappu.Battle.Enemy", "_blockVolume"),
            field("Rigidbody2D", "m_BodyType"),
            field("Rigidbody2D", "m_Mass"),
            field("CircleCollider2D", "m_Radius"),
            field("CircleCollider2D", "m_IsTrigger")
        ])
        .to_string();
        let components: BTreeSet<_> = objects
            .iter()
            .map(|o| o[1].as_str().unwrap())
            .filter(|&t| t != "GameObject")
            .map(str::to_owned)
            .collect();
        admitted.insert(key, (signature, components));
    }
    let mut signatures = BTreeSet::new();
    let mut classes = BTreeSet::<&String>::new();
    for key in &replayed {
        let (signature, components) = &admitted[key];
        signatures.insert(signature);
        classes.extend(components);
    }
    for (key, (signature, components)) in &admitted {
        assert!(signatures.contains(signature), "K1(b) {key} {signature:?}");
        for class in components {
            assert!(classes.contains(class), "K1(b) {key} {class}");
        }
    }
    // Addendum:357,373(c); errata 1:158–163.
    assert_eq!(replayed.len(), 16, "K1(c) replayed");
    assert_eq!(signatures.len(), 4, "K1(c) signatures");
    assert_eq!(classes.len(), 23, "K1(c) classes");
    assert_eq!(admitted.len() - replayed.len(), 113, "K1(c) constants only");
}

#[test]
fn t1_f_undeclared_feet_are_unverified() {
    // Addendum:372(f); errata 1:33,54. All eight body records stay in place.
    let trace = RUNS["main_04-02"].trace().unwrap();
    let text = trace
        .to_string()
        .replacen("allocate foot spawn", "allocate spawn", 1);
    assert_eq!(
        compare(&Trace::parse(&text).unwrap(), trace),
        Ok(Comparison {
            compared: 6410,
            difference: None,
            unverified: vec![(Kind::Foot, 8)],
        }),
        "main_04-02 without foot coverage"
    );
}

#[test]
fn t1_g_one_foot_bit_reports_the_first_difference() {
    // Addendum:372(g), fin:1079. Local reference: record 6197 (errata 1:53–56).
    let trace = RUNS["main_04-02"].trace().unwrap();
    let text =
        trace
            .to_string()
            .replacen("foot 41 00000000 be4e6450", "foot 41 00000000 be4e6451", 1);
    assert_eq!(
        compare(&Trace::parse(&text).unwrap(), trace),
        Ok(Comparison {
            compared: 6197,
            unverified: vec![],
            difference: Some(Difference {
                ordinal: 6197,
                frame: 1753,
                phase: Some(P7),
                kind: Kind::Foot,
                uid: Some(41),
                field: "offset.y",
                reference: "be4e6451".into(),
                simulated: "be4e6450".into(),
            }),
        }),
        "main_04-02 F1753 foot 41"
    );
}

fn finish(battle: &mut BattleController, end: u32) {
    for _ in battle.fixed_frame_cnt()..=end {
        if battle.game().unwrap().result().is_some() {
            break;
        }
        battle.on_tick(|_, _| {});
    }
}

fn outcome(name: &str, battle: &BattleController, result: GameResult, life: i32, end: u32) {
    let game = battle.game().unwrap();
    assert_eq!(game.result(), Some(result), "{name} F{end}");
    assert_eq!(game.life_point(), life, "{name} life F{end}");
    assert_eq!(battle.fixed_frame_cnt(), end, "{name} finish");
}

// fin:800–814: each sorted queue entry emits action before the executor, even S1's
// second slime. Previews are type 1, SPAWN 0 and STORY 2. Counts: spawn ruling §2.
fn check_records(
    name: &str,
    battle: &BattleController,
    keep: impl Fn(&Record) -> bool,
    body: &str,
) {
    // Use the public grammar to construct typed literals. Only the body is under test.
    let trace = battle.trace().unwrap();
    let header = Trace {
        header: trace.header.clone(),
        records: vec![],
    };
    let expected = Trace::parse(&format!("{header}{body}\n"))
        .unwrap_or_else(|e| panic!("{name} expected records: {e}"));
    let mut actual = trace.records.iter().filter(|r| keep(r));
    for r in &expected.records {
        assert_eq!(actual.next(), Some(r), "{name} F{}", r.frame);
    }
    assert_eq!(actual.next(), None, "{name} extra record");
}

fn non_tick(r: &Record) -> bool {
    !matches!(r.event, Event::Tick { .. })
}

// fin:1072,1076: S1 and S5 differ only in starting life.
const TWO_SLIMES: &str = "F 0
- wave 0 start
F 61
7 action 0 0 0 0
7 foot 101 3c23d800 be4cccd0
7 spawn 101 enemy_1007_slime 2 41000000 40000000 1,1,1,0,0
F 92
7 action 0 0 1 0
7 foot 102 3c23d800 be4cccd0
7 spawn 102 enemy_1007_slime 2 41000000 40000000 2,2,2,0,0";

#[test]
#[should_panic(expected = "on_tick called after the game finished at frame 733")]
fn s1_wave_release_precedes_final_recycle_and_win() {
    // fin:1072,1077. The wave count changes one resume after release.
    let mut battle = scenario(2, &[slime(2, 0, 2, false)], None);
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
    advance_to(&mut battle, 703);
    assert_eq!(
        battle.game().unwrap().counts().spawned_waves_cnt,
        0,
        "S1 F703"
    );
    advance_to(&mut battle, 704);
    assert_eq!(
        battle.game().unwrap().counts().spawned_waves_cnt,
        1,
        "S1 F704"
    );
    finish(&mut battle, 733);
    check_records(
        "S1",
        &battle,
        non_tick,
        &format!(
            "{TWO_SLIMES}
F 672
3 finish 101 3d37e910 404001a3 1,2,2,0,1 19
F 701
7 recycle 101 1,1,2,0,1
F 703
3 finish 102 3d37e910 404001a3 0,1,2,0,2 18
7 wave 0 release
F 732
7 recycle 102 0,0,2,1,2
F 733
7 finish_game win 18 0,0,2,1,2"
        ),
    );
    // The first twelve ticks follow the first spawn without any intervening record.
    for (r, (frame, x, vx)) in battle.trace().unwrap().records[4..16].iter().zip(E2) {
        let frame = frame - 95;
        assert_eq!(
            *r,
            Record {
                frame,
                phase: Some(P3),
                event: Event::Tick {
                    uid: 101,
                    state: true,
                    cursor_index: 0,
                    position: (x, 0x40000000),
                    velocity: (vx, 0),
                }
            },
            "S1 F{frame}"
        );
    }
    outcome("S1", &battle, Win, 18, 733);
    battle.on_tick(|_, _| {});
}

#[test]
fn s2_previews_shift_both_leaks_and_the_final_poll() {
    // fin:1060,1073: two T-611 leaks. Foot values intentionally unpinned by S2.
    let mut battle = scenario(0, &[slime(2, 3, 2, true)], None);
    finish(&mut battle, 765);
    let records = &battle.trace().unwrap().records;
    assert_eq!(
        records
            .iter()
            .filter(|r| matches!(r.event, Event::Foot { .. }))
            .count(),
        2,
        "S2 feet"
    );
    check_records(
        "S2",
        &battle,
        |r| non_tick(r) && !matches!(r.event, Event::Foot { .. }),
        "F 0
- wave 0 start
F 1
7 action 0 0 0 1
7 allocate 101
F 11
7 action 0 0 1 1
7 allocate 102
F 93
7 action 0 0 2 0
7 spawn 103 enemy_1007_slime 2 41000000 40000000 1,1,1,0,0
F 124
7 action 0 0 3 0
7 spawn 104 enemy_1007_slime 2 41000000 40000000 2,2,2,0,0
F 704
3 finish 103 3d37e910 404001a3 1,2,2,0,1 19
F 733
7 recycle 103 1,1,2,0,1
F 735
3 finish 104 3d37e910 404001a3 0,1,2,0,2 18
7 wave 0 release
F 764
7 recycle 104 0,0,2,1,2
F 765
7 finish_game win 18 0,0,2,1,2",
    );
    outcome("S2", &battle, Win, 18, 765);
}

#[test]
fn s3_dispatch_order_uses_sorted_queue_indices() {
    // fin:1074 specifies only the four dispatches, explicitly excluding positions.
    let actions =
        [(2, 0), (3, 0), (4, 1), (5, 0)].map(|(route, delay)| slime(route, delay, 1, false));
    let mut battle = scenario(0, &actions, None);
    advance_to(&mut battle, 34);
    let mut records = battle
        .trace()
        .unwrap()
        .records
        .iter()
        .filter(|r| matches!(r.event, Event::Action { .. } | Event::Spawn { .. }));
    for (frame, queue_index, uid, route, n) in [
        (1, 0, 101, 5, 1),
        (2, 1, 102, 3, 2),
        (3, 2, 103, 2, 3),
        (34, 3, 104, 4, 4),
    ] {
        assert_eq!(
            records.next(),
            Some(&Record {
                frame,
                phase: Some(P7),
                event: Event::Action {
                    wave: 0,
                    fragment: 0,
                    queue_index,
                    action_type: 0
                }
            }),
            "S3 F{frame}"
        );
        let row = records.next();
        let Some(Record {
            frame: f,
            phase: Some(P7),
            event:
                Event::Spawn {
                    uid: id,
                    prefab_key,
                    route_index,
                    counts,
                    ..
                },
        }) = row
        else {
            panic!("S3 F{frame} expected spawn, got {row:?}");
        };
        assert_eq!(
            (*f, *id, prefab_key.as_str(), *route_index),
            (frame, uid, common::SLIME, route),
            "S3 F{frame}"
        );
        assert_eq!(
            *counts,
            SchedulerCounts {
                wave_enemies: n,
                final_enemies: n,
                spawned_enemies_cnt: n as u32,
                spawned_waves_cnt: 0,
                finished_enemies_cnt: 0
            },
            "S3 F{frame}"
        );
    }
    assert_eq!(records.next(), None, "S3 extra dispatch");
}

#[test]
fn s4_empty_lists_still_wait_for_both_polls() {
    // fin:1075, addendum G2. SB7 and SB8: STORY + 3 to release, another 3 to WIN.
    let story = json!({"actionType": 2, "key": STORY, "preDelay": 30});
    let mut battle = scenario(0, &[slime(2, 0, 1, false), story], None);
    finish(&mut battle, 908);
    check_records(
        "S4",
        &battle,
        non_tick,
        "F 0
- wave 0 start
F 1
7 action 0 0 0 0
7 foot 101 3c23d800 be4cccd0
7 spawn 101 enemy_1007_slime 2 41000000 40000000 1,1,1,0,0
F 612
3 finish 101 3d37e910 404001a3 0,1,1,0,1 19
F 641
7 recycle 101 0,0,1,0,1
F 902
7 action 0 0 1 2
F 905
7 wave 0 release
F 908
7 finish_game win 19 0,0,1,1,1",
    );
    outcome("S4", &battle, Win, 19, 908);
}

#[test]
#[should_panic(expected = "on_tick called after the game finished at frame 672")]
fn s5_lethal_leak_finishes_before_both_ticks() {
    // fin:1076,814. UID 102 is 580 ticks old: local reference main_00-01 F736, uid 29.
    let mut battle = scenario(2, &[slime(2, 0, 2, false)], Some(1));
    finish(&mut battle, 672);
    check_records(
        "S5",
        &battle,
        |r| r.frame >= 672 || non_tick(r),
        &format!(
            "{TWO_SLIMES}
F 672
3 finish_game lose 0 1,2,2,0,1
3 finish 101 3d37e910 404001a3 1,2,2,0,1 0
3 tick 101 -1 4 3d37e910 404001a3 beffffaa bacf84db
3 tick 102 1 4 3f10068e 4040240b befff740 baff73b2"
        ),
    );
    outcome("S5", &battle, Lose, 0, 672);
    battle.on_tick(|_, _| {});
}

#[test]
fn p1_same_frame_spawn_precedes_recycle_through_win() {
    // fin:1080; spawn-count ruling:36. Static-only after F32. Exit bits derived
    // with fin §8.1 r4's route-2 equations (fin:921, speed 0.425, either foot, C+716).
    let mut battle = pool_battle();
    finish(&mut battle, 1508);
    check_records(
        "P1",
        &battle,
        non_tick,
        "F 0
- wave 0 start
F 1
7 action 0 0 0 0
7 foot 101 00000000 be4e7038
7 spawn 101 enemy_1010_demon 2 41000000 40000000 1,1,1,0,0
F 32
7 action 0 0 1 0
7 foot 102 00000000 be4e6450
7 spawn 102 enemy_1010_demon 2 41000000 40000000 2,2,2,0,0
F 717
3 finish 101 3d3b2fec 403ffe5d 1,2,2,0,1 19
F 746
7 action 0 0 2 0
7 foot 103 00000000 be4e6450
7 spawn 103 enemy_1010_demon 2 41000000 40000000 2,3,3,0,1
7 recycle 101 2,2,3,0,1
F 748
3 finish 102 3d3b2fec 403ffe5d 1,2,3,0,2 18
F 762
7 action 0 0 3 0
7 foot 104 00000000 be4e7038
7 spawn 104 enemy_1010_demon 2 41000000 40000000 2,3,4,0,2
F 777
7 recycle 102 2,2,4,0,2
F 1462
3 finish 103 3d3b2fec 403ffe5d 1,2,4,0,3 17
F 1478
3 finish 104 3d3b2fec 403ffe5d 0,2,4,0,4 16
7 wave 0 release
F 1491
7 recycle 103 0,1,4,1,4
F 1507
7 recycle 104 0,0,4,1,4
F 1508
7 finish_game win 16 0,0,4,1,4",
    );
    outcome("P1", &battle, Win, 16, 1508);
}

#[test]
fn sb9_second_leak_after_defeat_counts_but_cannot_reduce_life() {
    // static-only: no recording has two leaks in a lethal frame.
    // P3 arbiter report §3.7 (arb:420-426); P3 errata 2 §2 item 4 (SB9).
    // P1 demon F1+716 and S1 slime F106+611 (xrev2:76,174).
    let mut second = slime(2, 0, 1, false);
    second["preDelay"] = json!(104.0 / 30.0);
    let mut battle = scenario(0, &[demon(0.0), second], Some(1));
    finish(&mut battle, 717);
    check_records(
        "SB9",
        &battle,
        |r| r.frame == 717,
        "F 717
3 finish_game lose 0 1,2,2,0,1
3 finish 101 3d3b2fec 403ffe5d 1,2,2,0,1 0
3 tick 101 -1 4 3d3b2fec 403ffe5d bed9993f 3ac6e559
3 finish 102 3d37e910 404001a3 0,2,2,0,2 0
3 tick 102 -1 4 3d37e910 404001a3 beffffaa bacf84db",
    );
    outcome("SB9", &battle, Lose, 0, 717);
    assert_eq!(
        battle.game().unwrap().counts().finished_enemies_cnt,
        2,
        "SB9 F717"
    );
}

#[test]
fn defeat_does_not_cancel_an_earlier_recycle_due_that_frame() {
    // static-only: no recording has a recycle maturing after LOSE.
    // P3 arbiter report §3.7 (arb:420-426); P3 errata 2 §2 item 2 (SB12).
    // F1+640 = F30+611 (fin:1060). Only the scheduler stops, so phase 7 records
    // the recycle after finish_game.
    let mut pair = slime(2, 0, 2, false);
    pair["interval"] = json!(28.0 / 30.0);
    let mut battle = scenario(0, &[pair], Some(2));
    finish(&mut battle, 641);
    check_records(
        "lethal recycle",
        &battle,
        |r| r.frame == 641 && non_tick(r),
        "F 641
3 finish_game lose 0 0,2,2,0,2
3 finish 102 3d37e910 404001a3 0,2,2,0,2 0
7 recycle 101 0,1,2,0,2",
    );
    outcome("lethal recycle", &battle, Lose, 0, 641);
}
