use crate::common::replay::{E2, advance_to, demon, pool_battle, recorded, scenario, slime, stage};
use crate::common::{self, MIRROR, PREFABS, STORY};
use arknights_sim::engine::{
    BattleController, GameResult,
    GameResult::{Lose, Win},
    Phase, SchedulerCounts, TickEvent,
};
use arknights_sim::trace::{Difference, Event, Kind, Record, Trace, compare, simulate};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use Phase::CoroutineSimulateTick as P7;

const REFERENCES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/references");

/// Those that match. One that starts to is added; none is ever taken out.
const MATCHED: &str = include_str!("../baseline/references.txt");

/// The smallest of those, for the tests that change one.
const SMALLEST: &str = "sql500-AJlSp4Gp-0078-skin100.trace.zst";

fn open(path: &Path) -> Trace {
    Trace::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn exactly_the_baseline_of_the_references_matches_an_independent_simulation() {
    let files: Vec<_> = fs::read_dir(REFERENCES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 99);
    let verdicts = arknights_sim::each(&files, |path| {
        let reference = open(path);
        // The others do not load yet, refuse an action or differ: P7_FRAME_MATCH.md.
        match simulate(&reference.header, &MIRROR, &PREFABS, 100_000, true) {
            Err(e) => Err(format!("load: {e}")),
            Ok(run) => match run.result {
                Err(e) => Err(format!("refused: {e}")),
                Ok(None) => Err("frame limit".into()),
                Ok(Some(_)) => match compare(&reference.records, &run.trace.unwrap().records) {
                    Some(diff) => Err(diff.to_string()),
                    None => Ok(()),
                },
            },
        }
    });
    let baseline: BTreeSet<_> = MATCHED.lines().collect();
    let mut matched = BTreeSet::new();
    for (path, verdict) in files.iter().zip(&verdicts) {
        let name = path.file_name().unwrap().to_str().unwrap();
        match verdict {
            Ok(()) => assert!(matched.insert(name)),
            Err(why) => assert!(!baseline.contains(name), "{name}: {why}"),
        }
    }
    assert_eq!(matched, baseline, "tests/baseline/references.txt");
}

#[test]
fn a_changed_reference_bit_is_the_first_replay_difference() {
    let path = &Path::new(REFERENCES).join(SMALLEST);
    let mut changed = open(path);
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
    let run = simulate(&changed.header, &MIRROR, &PREFABS, 100_000, true).unwrap();
    assert_eq!(
        compare(&changed.records, &run.trace.unwrap().records),
        Some(expected)
    );
}

#[test]
fn trace_replay_uses_the_recorded_difficulty_not_the_stage_or_group() {
    use crate::common::{CUT, ID, Root, STAGES};
    use arknights_sim::stage::Run;
    use arknights_sim::trace::Header;

    let header = Header {
        resource: PREFABS.resource().into(),
        stage_id: ID.into(),
        seed: 0,
        input: Default::default(),
    };
    for (field, value) in [("diffGroup", "TOUGH"), ("difficulty", "FOUR_STAR")] {
        let mut cut = CUT.clone();
        cut[STAGES]["stages"][ID][field] = json!(value);
        let root = Root::write(&cut);
        let data = root.data();
        let ordinary = Run::load(&data, ID, &PREFABS, &header.input).unwrap();
        assert_eq!(recorded(ordinary.into(), 0).game().unwrap().life_point(), 1);
        let trace = simulate(&header, &data, &PREFABS, 1, true)
            .unwrap()
            .trace
            .unwrap();
        let life = trace.records.iter().find_map(|r| match r.event {
            Event::Start { life, .. } => Some(life),
            _ => None,
        });
        assert_eq!(life, Some(20));
    }
}

#[test]
fn frame_limit_is_independent_of_reference_and_recording() {
    let reference = open(&Path::new(REFERENCES).join(SMALLEST));
    let run =
        |limit, record| simulate(&reference.header, &MIRROR, &PREFABS, limit, record).unwrap();
    let short = run(100, true);
    assert_eq!(short.frame, 100);
    assert!(short.result.unwrap().is_none());
    let prefix = short.trace.unwrap();
    assert!(reference.records.starts_with(&prefix.records));
    let end = reference.records.last().unwrap().frame;
    let complete = run(end, true);
    let plain = run(end + 1, false);
    assert_eq!((plain.frame, complete.frame), (end, end));
    assert!(plain.trace.is_none());
    assert_eq!(
        plain.result.unwrap().unwrap(),
        complete.result.unwrap().unwrap()
    );
    assert_eq!(complete.trace.unwrap().records, reference.records);
}

#[test]
fn manual_tick_continues_after_the_winning_frame() {
    let mut battle = recorded(stage("main_00-01"), 24); // +2 at template construction
    finish(&mut battle, 2620);
    after_end(&mut battle);
}

// 26D90E8: manual permission does not depend on the result.
fn after_end(battle: &mut BattleController) {
    let (frame, result) = (battle.fixed_frame_cnt(), battle.game().unwrap().result());
    let waves = battle.game().unwrap().counts().spawned_waves_cnt;
    battle.on_tick(|_, _| {});
    assert_eq!(battle.fixed_frame_cnt(), frame + 1);
    assert_eq!(battle.game().unwrap().result(), result);
    assert_eq!(battle.game().unwrap().counts().spawned_waves_cnt, waves);
}

#[test]
fn lethal_frame_still_reaches_late_update() {
    // The last enemy leaks, so its trace alone cannot show that phase 9 still runs.
    let mut battle = recorded(stage("main_00-04"), 24); // +3 at template construction
    advance_to(&mut battle, 3688);
    let mut late = None;
    battle.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::ObjectLateFixedUpdate) {
            late = Some((b.fixed_frame_cnt(), b.game().unwrap().result()));
        }
    });
    assert_eq!(late, Some((3689, Some(Lose))), "main_00-04 F3689 P9");
}

/// Those of the whole baseline are in `keys.rs`.
#[test]
fn every_enemy_of_the_matched_references_is_admitted() {
    let mut replayed = BTreeSet::new();
    for name in MATCHED.lines() {
        let records = open(&Path::new(REFERENCES).join(name)).records.into_iter();
        replayed.extend(records.filter_map(|r| match r.event {
            Event::Create { key, .. } => Some(key),
            _ => None,
        }));
    }
    for key in &replayed {
        PREFABS
            .admit_enemy(key)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
    }
    assert_eq!(replayed.len(), 77);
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
// Previews are type 1, SPAWN 0 and STORY 2. Of the rows that `keep` drops, those of a frame, kind and unit that
// the body names are under test too, whatever they say.
fn check_records(
    name: &str,
    battle: &BattleController,
    keep: impl Fn(&Record) -> bool,
    body: &str,
) {
    // Use the public grammar to construct typed literals. Only the body is under test.
    let expected = Trace::parse(&format!(
        "trace 4 test\nstage scenario\nrun seed=0\n{body}\n"
    ))
    .unwrap_or_else(|e| panic!("{name} expected records: {e}"));
    let slot = |r: &Record| {
        let unit = match r.event {
            Event::UnitEnd { uid, .. } => uid,
            _ => 0,
        };
        (r.frame, std::mem::discriminant(&r.event), unit)
    };
    let named: Vec<_> = expected.records.iter().map(slot).collect();
    let kept = |r: &&Record| keep(r) || named.contains(&slot(r));
    let mut actual = battle.trace().unwrap().iter().filter(kept);
    for r in &expected.records {
        assert_eq!(actual.next(), Some(r), "{name} F{}", r.frame);
    }
    assert_eq!(actual.next(), None, "{name} extra record");
}

/// All but the start, the panels and what each frame ends with.
fn non_tick(r: &Record) -> bool {
    !matches!(
        r.event,
        Event::Start { .. }
            | Event::Init { .. }
            | Event::Panel { .. }
            | Event::UnitEnd { .. }
            | Event::Snap { .. }
    )
}

/// The wave starts with the battle, before that is in state 2, and its fragment in the first frame.
const BEGINS: &str = "F 0
- state 0 1 100 0
- wave 0 0
- state 1 2 100 0
F 1
7 fragment 0 0";

/// The enemy `uid` comes by the action `index` on route 2, after which the counts are `counts`.
fn comes(index: u32, uid: u32, key: &str, foot: Option<&str>, counts: &str) -> String {
    let foot = foot.map_or(String::new(), |foot| format!("7 foot {uid} {foot}\n"));
    format!(
        "7 action 0 {index} 0
7 allocate {uid} Enemy
7 unit_state {uid} -1 6
{foot}7 create {uid} {key} 0 2 41000000 40000000
7 spawn {counts}"
    )
}

/// The enemy `uid` reaches the exit, which stops its states, and is gone for the battle.
fn exits(uid: u32, key: &str) -> String {
    format!(
        "3 unit_state {uid} 1 7
3 unit_state {uid} 7 -1
3 log 3 2 {key} {uid} 0 0 0 - 0 0 0 00000000 00000000 1 -"
    )
}

/// Then it takes a life point, of which `left` are left.
fn takes(uid: u32, key: &str, left: f32) -> String {
    let left = left.to_bits();
    format!("3 log 10 2 {key} {uid} 0 0 0 - 0 0 0 bf800000 {left:08x} - -")
}

/// The battle ends in this phase with this result, after this many objects.
fn ends(phase: u32, result: u32, objects: u32) -> String {
    format!(
        "{phase} log 1 0 - 0 0 0 0 - 0 0 0 00000000 00000000 {result} -
{phase} state 2 3 {objects} 0"
    )
}

// HP, their maximum, ATK, DEF, RES and ASPD of their rows in the table; no SP, no ES, all EP, no buff.
const SLIME_ENDS: &str = "2362232012800 2362232012800 558345748480 0 0 429496729600 0 0 \
4294967296000,4294967296000,4294967296000,4294967296000,4294967296000 0";
const DEMON_ENDS: &str = "32212254720000 32212254720000 2576980377600 987842478080 214748364800 \
429496729600 0 0 4294967296000,4294967296000,4294967296000,4294967296000,4294967296000 0";
// How each of them ends the frame in which it reaches the exit on route 2: position, cursor and velocity.
// The exit is at the x 3d37e910 and 3d3b2fec, which the physics write back through world space (docs/STAGE.md).
const SLIME_EXIT: &str = "3d37e900 404001a3 4 beffffaa bacf84db";
const DEMON_EXIT: &str = "3d3b3000 403ffe5d 4 bed9993f 3ac6e559";

// S1 and S5 differ only in starting life.
fn two_slimes() -> String {
    let foot = Some("3c23d800 be4cccd0");
    format!(
        "{BEGINS}
F 61
{}
F 62
3 unit_state 101 6 1
F 92
{}
F 93
3 unit_state 102 6 1",
        comes(0, 101, common::SLIME, foot, "1,1,0,1,0,0,0,0"),
        comes(1, 102, common::SLIME, foot, "2,2,0,2,0,0,0,0"),
    )
}

#[test]
fn s1_wave_release_precedes_final_recycle_and_win() {
    // The wave count changes one resume after release.
    let mut battle = scenario(2, &[slime(2, 0, 2, false)], None);
    let start = Record {
        frame: 0,
        phase: None,
        event: Event::Wave {
            completed: 0,
            state: 0,
        },
    };
    let mut waves = battle.trace().unwrap().iter();
    assert_eq!(
        waves.find(|r| matches!(r.event, Event::Wave { .. })),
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
            "{}
F 672
{}
{}
- unit_end 101 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 19 32 8 1 0 1,2,0,2,0,1
F 701
7 recycle 101
7 ledger 1,1,0,2,0,1,0,1
F 703
{}
{}
7 wave 0 4
- unit_end 102 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 18 33 8 2 0 0,1,0,2,0,2
F 732
7 recycle 102
7 ledger 0,0,0,2,1,2,0,2
F 733
{}
- snap - 18 34 8 2 0 0,0,0,2,1,2",
            two_slimes(),
            exits(101, common::SLIME),
            takes(101, common::SLIME, 19.),
            exits(102, common::SLIME),
            takes(102, common::SLIME, 18.),
            ends(7, 1, 102),
        ),
    );
    let ends = battle
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match r.event {
            Event::UnitEnd {
                uid: 101,
                state,
                position,
                cursor,
                velocity,
                ..
            } => Some((r.frame, state, position, cursor, velocity)),
            _ => None,
        });
    let expected = E2.map(|(frame, x, vx)| (frame - 95, 1, (x, 0x40000000), 0, (vx, 0)));
    // The first one belongs to the frame of its birth.
    let ends: Vec<_> = ends.skip(1).take(expected.len()).collect();
    assert_eq!(ends, expected, "S1");
    outcome("S1", &battle, Win, 18, 733);
    after_end(&mut battle);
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
        &format!(
            "{BEGINS}
7 action 0 0 1
7 allocate 101 PreviewCursor
F 11
7 action 0 1 1
7 allocate 102 PreviewCursor
F 93
{}
F 94
3 unit_state 103 6 1
F 124
{}
F 125
3 unit_state 104 6 1
F 704
{}
{}
- unit_end 103 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 19 33 8 1 0 1,2,0,2,0,1
F 733
7 recycle 103
7 ledger 1,1,0,2,0,1,0,1
F 735
{}
{}
7 wave 0 4
- unit_end 104 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 18 34 8 2 0 0,1,0,2,0,2
F 764
7 recycle 104
7 ledger 0,0,0,2,1,2,0,2
F 765
{}
- snap - 18 35 8 2 0 0,0,0,2,1,2",
            comes(2, 103, common::SLIME, None, "1,1,0,1,0,0,0,0"),
            comes(3, 104, common::SLIME, None, "2,2,0,2,0,0,0,0"),
            exits(103, common::SLIME),
            takes(103, common::SLIME, 19.),
            exits(104, common::SLIME),
            takes(104, common::SLIME, 18.),
            ends(7, 1, 104),
        ),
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
    let mut records = battle.trace().unwrap().iter().filter(|r| {
        matches!(
            r.event,
            Event::Action { .. } | Event::Create { .. } | Event::Spawn { .. }
        )
    });
    for (frame, index, uid, route, n) in [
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
                    completed: 0,
                    index,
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
                Event::Create {
                    uid: id,
                    key,
                    extra: 0,
                    route: own,
                    ..
                },
        }) = row
        else {
            panic!("S3 F{frame} expected create, got {row:?}");
        };
        assert_eq!(
            (*f, *id, key.as_str(), *own),
            (frame, uid, common::SLIME, route),
            "S3 F{frame}"
        );
        let counts = SchedulerCounts {
            wave_enemies: n,
            final_enemies: n,
            spawned_enemies_cnt: n as u32,
            spawned_waves_cnt: 0,
            blocking: 0,
            killed: 0,
            valid_missed: 0,
            finished_enemies_cnt: 0,
        };
        assert_eq!(
            records.next(),
            Some(&Record {
                frame,
                phase: Some(P7),
                event: Event::Spawn { counts }
            }),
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
        &format!(
            "{BEGINS}
{}
F 2
3 unit_state 101 6 1
F 612
{}
{}
- unit_end 101 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 19 30 8 1 0 0,1,0,1,0,1
F 641
7 recycle 101
7 ledger 0,0,0,1,0,1,0,1
F 902
7 action 0 1 2
F 905
7 wave 0 4
F 908
{}
- snap - 19 40 8 1 0 0,0,0,1,1,1",
            comes(
                0,
                101,
                common::SLIME,
                Some("3c23d800 be4cccd0"),
                "1,1,0,1,0,0,0,0"
            ),
            exits(101, common::SLIME),
            takes(101, common::SLIME, 19.),
            ends(7, 1, 101),
        ),
    );
    outcome("S4", &battle, Win, 19, 908);
}

#[test]
fn s5_lethal_leak_finishes_before_both_ticks() {
    // UID 102 is 580 ticks old, like main_00-01 uid 29 at F736.
    let mut battle = scenario(2, &[slime(2, 0, 2, false)], Some(1));
    finish(&mut battle, 672);
    check_records(
        "S5",
        &battle,
        |r| r.frame >= 672 || non_tick(r),
        &format!(
            "{}
F 672
{}
{}
{}
- unit_end 101 {SLIME_ENDS} -1 {SLIME_EXIT}
- unit_end 102 {SLIME_ENDS} 1 3f100690 4040240b 4 befff740 baff73b2
- snap - 0 32 8 1 0 1,2,0,2,0,1",
            two_slimes(),
            exits(101, common::SLIME),
            ends(3, 2, 102),
            takes(101, common::SLIME, 0.),
        ),
    );
    outcome("S5", &battle, Lose, 0, 672);
    after_end(&mut battle);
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
        &format!(
            "{BEGINS}
{}
F 2
3 unit_state 101 6 1
F 32
{}
F 33
3 unit_state 102 6 1
F 717
{}
{}
- unit_end 101 {DEMON_ENDS} -1 {DEMON_EXIT}
- snap - 19 33 8 1 0 1,2,0,2,0,1
F 746
{}
7 recycle 101
7 ledger 2,2,0,3,0,1,0,1
F 747
3 unit_state 103 6 1
F 748
{}
{}
- unit_end 102 {DEMON_ENDS} -1 {DEMON_EXIT}
- snap - 18 34 8 2 0 1,2,0,3,0,2
F 762
{}
F 763
3 unit_state 104 6 1
F 777
7 recycle 102
7 ledger 2,2,0,4,0,2,0,2
F 1462
{}
{}
- unit_end 103 {DEMON_ENDS} -1 {DEMON_EXIT}
- snap - 17 58 8 3 0 1,2,0,4,0,3
F 1478
{}
{}
7 wave 0 4
- unit_end 104 {DEMON_ENDS} -1 {DEMON_EXIT}
- snap - 16 59 8 4 0 0,2,0,4,0,4
F 1491
7 recycle 103
7 ledger 0,1,0,4,1,4,0,4
F 1507
7 recycle 104
7 ledger 0,0,0,4,1,4,0,4
F 1508
{}
- snap - 16 60 8 4 0 0,0,0,4,1,4",
            comes(
                0,
                101,
                common::DEMON,
                Some("00000000 be4e7038"),
                "1,1,0,1,0,0,0,0"
            ),
            comes(
                1,
                102,
                common::DEMON,
                Some("00000000 be4e6450"),
                "2,2,0,2,0,0,0,0"
            ),
            exits(101, common::DEMON),
            takes(101, common::DEMON, 19.),
            comes(
                2,
                103,
                common::DEMON,
                Some("00000000 be4e6450"),
                "2,3,0,3,0,1,0,1"
            ),
            exits(102, common::DEMON),
            takes(102, common::DEMON, 18.),
            comes(
                3,
                104,
                common::DEMON,
                Some("00000000 be4e7038"),
                "2,3,0,4,0,2,0,2"
            ),
            exits(103, common::DEMON),
            takes(103, common::DEMON, 17.),
            exits(104, common::DEMON),
            takes(104, common::DEMON, 16.),
            ends(7, 1, 104),
        ),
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
            Event::Log {
                log_type: 10,
                after,
                ..
            } => Some(f32::from_bits(after)),
            _ => None,
        })
        .collect();
    assert_eq!(life, [2., 1.]);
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
        &format!(
            "F 717
{}
{}
{}
{}
- unit_end 101 {DEMON_ENDS} -1 {DEMON_EXIT}
- unit_end 102 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 0 33 8 2 0 0,2,0,2,0,2",
            exits(101, common::DEMON),
            ends(3, 2, 102),
            takes(101, common::DEMON, 0.),
            exits(102, common::SLIME),
        ),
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
    // the recycle after the end of the battle.
    let mut pair = slime(2, 0, 2, false);
    pair["interval"] = json!(28.0 / 30.0);
    let mut battle = scenario(0, &[pair], Some(2));
    finish(&mut battle, 641);
    check_records(
        "lethal recycle",
        &battle,
        |r| r.frame == 641 && non_tick(r),
        &format!(
            "F 641
{}
{}
{}
7 recycle 101
7 ledger 0,1,0,2,0,2,0,2
- unit_end 102 {SLIME_ENDS} -1 {SLIME_EXIT}
- snap - 0 31 8 2 0 0,1,0,2,0,2",
            exits(102, common::SLIME),
            ends(3, 2, 102),
            takes(102, common::SLIME, 0.),
        ),
    );
    outcome("lethal recycle", &battle, Lose, 0, 641);
}
