use crate::common::replay::{E2, advance_to, demon, pool_battle, recorded, scenario, slime, stage};
use crate::common::{self, MIRROR, PREFABS, STORY};
use arknights_sim::engine::{
    BattleController, GameResult,
    GameResult::{Lose, Win},
    Phase, SchedulerCounts, TickEvent,
};
use arknights_sim::trace::{Difference, Event, Kind, Record, ReplayError, Trace, replay};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use Phase::{CoroutineSimulateTick as P7, ObjectFixedUpdate as P3};

const REFERENCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/references");

/// Every committed reference, in file name order.
static CASES: LazyLock<Vec<(PathBuf, Trace)>> = LazyLock::new(|| {
    let mut paths: Vec<_> = fs::read_dir(REFERENCES)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort_unstable();
    assert!(!paths.is_empty(), "no references in {REFERENCES}");
    paths
        .into_iter()
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            let trace = Trace::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            (path, trace)
        })
        .collect()
});

#[test]
fn every_reference_replays_to_its_last_record_without_difference() {
    for (path, reference) in CASES.iter() {
        if let Err(error) = replay(reference, &MIRROR, &PREFABS) {
            panic!("{}: {error}", path.display());
        }
    }
}

/// Box2D reports the new contacts of the aura of Croissant for one operator before another at these
/// frames, and the simulator by their UIDs (docs/STAGE.md). The buffs also leave together in the order
/// in which they came. Only these two are exchanged here.
const REORDERED: [(&str, &[u32], [u32; 2]); 3] = [
    ("93-p56b.3.main_01-01.trace", &[4834], [603, 504]),
    (
        "94-p56c.3.main_02-01.trace",
        &[3814, 5315, 6816, 8317],
        [223, 186],
    ),
    (
        "100-p57-k.0.main_02-01.trace",
        &[3814, 5315, 6816, 8317],
        [109, 58],
    ),
];

#[test]
fn a_whole_battle_differs_only_in_the_contact_order_of_these_steps() {
    for (file, frames, order) in REORDERED {
        let path = format!("tests/contact_order/{file}");
        let mut native = Trace::parse(&fs::read_to_string(path).unwrap()).unwrap();
        for &frame in frames {
            exchange(&mut native.records, frame, order);
        }
        replay(&native, &MIRROR, &PREFABS).unwrap_or_else(|e| panic!("{file}: {e}"));
    }
}

/// Exchanges the two buffs that enter at `frame`, on the operators `order`.
fn exchange(records: &mut [Record], frame: u32, order: [u32; 2]) {
    let entered = records.iter().enumerate().filter_map(|(at, r)| {
        let here = r.frame == frame && r.phase == Some(Phase::PhysicsAndDialog);
        match r.event {
            Event::BuffOn { uid, buff, .. } if here => Some((at, uid, buff)),
            _ => None,
        }
    });
    let entered: Vec<_> = entered.collect();
    let [(at, a, first), (next, b, second)] = entered[..] else {
        panic!("F{frame}: {entered:?}");
    };
    assert_eq!((next, [a, b]), (at + 1, order), "F{frame}");
    for record in &mut *records {
        if let Event::BuffOn { buff, .. } | Event::BuffOff { buff, .. } = &mut record.event {
            *buff = match *buff {
                b if b == first => second,
                b if b == second => first,
                b => b,
            };
        }
    }
    records.swap(at, next);
    let ends = records.iter().enumerate().filter_map(|(at, r)| {
        let ends =
            matches!(r.event, Event::BuffOff { buff, .. } if [first, second].contains(&buff));
        ends.then_some(at)
    });
    let ends: Vec<_> = ends.collect();
    if ends.len() == 2 && ends[0] + 1 == ends[1] {
        records.swap(ends[0], ends[1]);
    }
}

#[test]
fn a_changed_reference_bit_is_the_first_replay_difference() {
    let (path, reference) = &CASES[0];
    let mut changed = reference.clone();
    let (index, record) = changed
        .records
        .iter_mut()
        .enumerate()
        .find(|(_, r)| matches!(r.event, Event::Foot { .. }))
        .unwrap_or_else(|| panic!("{}: no foot record", path.display()));
    let Event::Foot { uid, offset } = &mut record.event else {
        unreachable!()
    };
    let native = offset.1;
    offset.1 ^= 1;
    let expected = Difference {
        ordinal: index + 1,
        frame: record.frame,
        phase: record.phase,
        kind: Kind::Foot,
        uid: Some(*uid),
        field: "offset.y",
        expected: format!("{:08x}", offset.1),
        actual: format!("{native:08x}"),
    };
    match replay(&changed, &MIRROR, &PREFABS) {
        Err(ReplayError::Difference(difference)) => assert_eq!(difference, expected),
        other => panic!(
            "{}: expected a foot difference, got {other:?}",
            path.display()
        ),
    }
}

#[test]
fn a_battle_without_a_result_by_the_last_reference_frame_is_unfinished() {
    let (path, reference) = &CASES[0];
    let mut prefix = reference.clone();
    // Whole frames only: the simulator also records the rest of the last frame.
    prefix.records.retain(|r| r.frame <= 100);
    let end = prefix.records.last().unwrap().frame;
    match replay(&prefix, &MIRROR, &PREFABS) {
        Err(ReplayError::Unfinished { frame }) if frame == end => {}
        other => panic!(
            "{}: expected unfinished at F{end}, got {other:?}",
            path.display()
        ),
    }
}

#[test]
#[should_panic(expected = "on_tick called after the game finished at frame 2620")]
fn cannot_tick_after_the_winning_frame() {
    let mut battle = recorded(stage("main_00-01"), 26);
    finish(&mut battle, 2620);
    battle.on_tick(|_, _| {});
}

#[test]
fn lethal_frame_still_reaches_late_update() {
    // The last enemy leaks, so its trace alone cannot show that phase 9 still runs.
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
fn admitted_signatures_and_components_are_witnessed_by_native_spawns() {
    // The witnessed set comes from the native references, never from the loader or the levels.
    let replayed: BTreeSet<_> = CASES
        .iter()
        .flat_map(|(_, reference)| &reference.records)
        .filter_map(|r| match &r.event {
            Event::Spawn { prefab_key, .. } => Some(prefab_key.as_str()),
            _ => None,
        })
        .collect();
    for key in &replayed {
        PREFABS
            .admit_enemy(key)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
    }
    // Read the signature directly from schema slots, not through the loader.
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
        assert!(signatures.contains(signature), "{key} {signature:?}");
        for class in components {
            assert!(classes.contains(class), "{key} {class}");
        }
    }
    assert_eq!(replayed.len(), 19, "replayed");
    assert_eq!(signatures.len(), 4, "signatures");
    assert_eq!(classes.len(), 23, "classes");
    assert_eq!(admitted.len() - replayed.len(), 110, "constants only");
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

// Each sorted queue entry emits action before the executor, even S1's second slime.
// Previews are type 1, SPAWN 0 and STORY 2.
fn check_records(
    name: &str,
    battle: &BattleController,
    keep: impl Fn(&Record) -> bool,
    body: &str,
) {
    // Use the public grammar to construct typed literals. Only the body is under test.
    let expected = Trace::parse(&format!("stage scenario\nrun seed=0 counter=0\n{body}\n"))
        .unwrap_or_else(|e| panic!("{name} expected records: {e}"));
    let mut actual = battle.trace().unwrap().iter().filter(|r| keep(r));
    for r in &expected.records {
        assert_eq!(actual.next(), Some(r), "{name} F{}", r.frame);
    }
    assert_eq!(actual.next(), None, "{name} extra record");
}

fn non_tick(r: &Record) -> bool {
    !matches!(
        r.event,
        Event::Start { .. }
            | Event::Tick { .. }
            | Event::Cost { .. }
            | Event::Init { .. }
            | Event::Panel { .. }
    )
}

// S1 and S5 differ only in starting life.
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
    // The wave count changes one resume after release.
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
        battle.trace().unwrap().iter().find(|r| non_tick(r)),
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
    let ticks = battle
        .trace()
        .unwrap()
        .iter()
        .filter(|r| matches!(r.event, Event::Tick { .. }));
    for (r, (frame, x, vx)) in ticks.zip(E2) {
        let frame = frame - 95;
        assert_eq!(
            *r,
            Record {
                frame,
                phase: Some(P3),
                event: Event::Tick {
                    uid: 101,
                    state: 1,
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
    // Two T-611 leaks. S2 does not fix foot values.
    let mut battle = scenario(0, &[slime(2, 3, 2, true)], None);
    finish(&mut battle, 765);
    let records = battle.trace().unwrap();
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
    // Only the four dispatches are specified, not positions.
    let actions =
        [(2, 0), (3, 0), (4, 1), (5, 0)].map(|(route, delay)| slime(route, delay, 1, false));
    let mut battle = scenario(0, &actions, None);
    advance_to(&mut battle, 34);
    let mut records = battle
        .trace()
        .unwrap()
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
    // SB7 and SB8: STORY + 3 to release, another 3 to WIN.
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
    // UID 102 is 580 ticks old, like main_00-01 uid 29 at F736.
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
    // Static-only after F32. Exit bits follow the route-2 movement equations
    // (speed 0.425, either foot, C+716).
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

fn with_slime_cost(reduction: i32) -> Value {
    let mut cut = common::CUT.clone();
    cut[common::DB]["enemies"][0]["value"][0]["enemyData"]["lifePointReduce"]["m_value"] =
        json!(reduction);
    cut
}

fn slime_exit(reduction: i32) -> BattleController {
    common::replay::scenario_from(
        with_slime_cost(reduction),
        2,
        &[slime(2, 0, 2, false)],
        Some(3),
    )
}

#[test]
fn mixed_exit_costs_follow_each_enemy_template() {
    let mut battle = common::replay::scenario_from(
        with_slime_cost(2),
        0,
        &[slime(2, 0, 1, false), demon(0.)],
        Some(4),
    );
    finish(&mut battle, 800);
    let life: Vec<_> = battle
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match r.event {
            Event::Finish { life, .. } => Some(life),
            _ => None,
        })
        .collect();
    assert_eq!(life, [2, 1]);
}

#[test]
fn zero_exit_cost_preserves_wave_and_total_counts_through_victory() {
    let mut free = slime_exit(0);
    let mut normal = slime_exit(1);
    for frame in 1..=733 {
        advance_to(&mut free, frame);
        advance_to(&mut normal, frame);
        let game = free.game().unwrap();
        assert_eq!(game.life_point(), 3, "F{frame}");
        assert_eq!(game.counts(), normal.game().unwrap().counts(), "F{frame}");
    }
    outcome("zero", &free, Win, 3, 733);
    outcome("one", &normal, Win, 1, 733);
}

#[test]
fn overshooting_exit_cost_loses_at_zero() {
    let mut battle = slime_exit(5);
    finish(&mut battle, 672);
    outcome("overkill", &battle, Lose, 0, 672);
}

#[test]
fn sb9_second_leak_after_defeat_counts_but_cannot_reduce_life() {
    // static-only: no recording has two leaks in a lethal frame.
    // SB9. P1 demon F1+716 and S1 slime F106+611 (xrev2:76,174).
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
    // SB12. F1+640 = F30+611. Only the scheduler stops, so phase 7 records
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
