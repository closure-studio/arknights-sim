use crate::common::export::save;
use crate::common::{
    ID, SLIME,
    replay::{E2, SEED, advance_to, recorded, stage},
};
use crate::slots::{Deploy, NCBOW, RANG, arena, input};
use crate::stun::BLOCKER;
use crate::unit_modes::{edited, field, mode0, read, record, whole_export};
use arknights_sim::engine::{BattleController, Enemy, Phase, SchedulerCounts, TickEvent};
use arknights_sim::stage::{PrefabData, Run};
use arknights_sim::trace::{Event, Record};
use serde_json::json;
use std::sync::Arc;

// Two template allocations before StartGame (counter 26), five for main_04-02 (29).
const MAIN_COUNTER: u32 = 24;
const D1_STAGE: &str = "main_00-02";
const D1_END: u32 = 3958;

#[test]
fn e2_spawn_then_twelve_ticks() {
    // main_00-01 uid 29: spawned at F156, then MOVE (state 1) from its first tick.
    let mut battle = recorded(stage(ID), MAIN_COUNTER);
    advance_to(&mut battle, 168);
    let records = battle.trace().unwrap().iter();
    let mut born = records
        .clone()
        .filter(|r| matches!(r.event, Event::Create { .. } | Event::Spawn { .. }));
    let create = Event::Create {
        uid: 29,
        key: SLIME.into(),
        extra: 0,
        route: 2,
        position: (0x41000000, 0x40000000),
    };
    let spawn = Event::Spawn {
        counts: SchedulerCounts {
            wave_enemies: 1,
            final_enemies: 1,
            spawned_enemies_cnt: 1,
            spawned_waves_cnt: 0,
            blocking: 0,
            killed: 0,
            valid_missed: 0,
            finished_enemies_cnt: 0,
        },
    };
    for event in [create, spawn] {
        let record = Record {
            frame: 156,
            phase: Some(Phase::CoroutineSimulateTick),
            event,
        };
        assert_eq!(born.next(), Some(&record), "E2 {ID} F156");
    }
    assert_eq!(born.next(), None, "E2 {ID} through F168");
    let mut ends = records.filter_map(|r| match r.event {
        Event::UnitEnd {
            uid: 29,
            state,
            cursor,
            position,
            velocity,
            ..
        } => Some((r.frame, r.phase, state, cursor, position, velocity)),
        _ => None,
    });
    assert_eq!(ends.next().unwrap().0, 156, "E2 {ID}");
    for (frame, x, vx) in E2 {
        let end = (frame, None, 1, 0, (x, 0x40000000), (vx, 0));
        assert_eq!(ends.next(), Some(end), "E2 {ID} F{frame}");
    }
    assert_eq!(ends.next(), None, "E2 {ID} through F168");
}

// Compare the complete Display text through F3958.
#[test]
fn d1_repeated_battles_have_identical_trace_text() {
    let stage = stage(D1_STAGE);
    let mut a = recorded(stage.clone(), MAIN_COUNTER);
    let mut b = recorded(stage, MAIN_COUNTER);
    advance_to(&mut a, D1_END);
    advance_to(&mut b, D1_END);
    assert!(
        a.trace() == b.trace(),
        "D1 {D1_STAGE} records differ through F{D1_END}"
    );
}

// Compare public state without assuming whether older enemies have moved.
fn assert_same_state(a: &BattleController, b: &BattleController, frame: u32) {
    let id = a.game().unwrap().stage().stage_id();
    let enemies = |battle: &BattleController| {
        battle
            .enemies()
            .map(|(id, enemy)| {
                (
                    battle.instance_uid(id),
                    position_bits(enemy),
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
    assert_eq!(a.result(), b.result(), "D1 {id} result F{frame}");
    assert_eq!(a.counts(), b.counts(), "D1 {id} counts F{frame}");
    assert_eq!(a.life_point(), b.life_point(), "D1 {id} life F{frame}");
}

#[test]
fn d1_clone_at_frame_1000_preserves_trace_and_continuation() {
    // Check the prefix and the full finish frame.
    for (id, counter, end) in [
        (D1_STAGE, MAIN_COUNTER, D1_END),
        ("main_04-02", MAIN_COUNTER, 1804),
    ] {
        let mut original = recorded(stage(id), counter);
        advance_to(&mut original, 1000);
        let mut copy = original.clone();
        assert_same_state(&original, &copy, 1000);
        let prefix = copy.trace().unwrap().to_vec();
        assert!(original.trace() == Some(&prefix[..]), "{id} F1000");
        advance_to(&mut original, end - 1);
        assert!(
            copy.trace() == Some(&prefix[..]),
            "{id} clone changed with original"
        );
        for frame in [end - 1, end] {
            advance_to(&mut original, frame);
            advance_to(&mut copy, frame);
            assert_same_state(&original, &copy, frame);
            assert!(original.trace() == copy.trace(), "{id} trace F{frame}");
        }
    }
}

fn position_bits(enemy: &Enemy) -> (u32, u32) {
    let (x, y) = enemy.map_position();
    (x.to_bits(), y.to_bits())
}

#[test]
fn d1_recording_preserves_enemy_state_each_frame() {
    // Registry order is UID order, including finished enemies until recycle.
    for (id, end) in [(ID, 2620), (D1_STAGE, D1_END)] {
        let stage = stage(id);
        let mut traced = recorded(stage.clone(), MAIN_COUNTER);
        let mut plain = BattleController::with_global_counter(SEED, MAIN_COUNTER);
        assert!(plain.trace().is_none());
        plain.start_game(stage);
        for frame in 0..=end {
            advance_to(&mut traced, frame);
            advance_to(&mut plain, frame);
            assert!(plain.trace().is_none(), "D1 {id} F{frame}");
            assert_same_state(&traced, &plain, frame);
            assert_eq!(
                plain.game().unwrap().result().is_some(),
                frame == end,
                "D1 {id} F{frame}"
            );
        }
    }
}

#[test]
fn phase_three_callback_sees_the_completed_enemy_tick() {
    // F158 is uid 29's first nonzero displacement.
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
    let (_, x, _) = E2[1];
    assert_eq!(
        observed,
        Some((x, 0x40000000)),
        "{ID} F158 P3 callback for uid 29"
    );
}

#[test]
#[should_panic(expected = "caller bug: recycle")]
fn public_recycle_rejects_an_enemy_slot() {
    let mut battle = recorded(stage(ID), MAIN_COUNTER);
    advance_to(&mut battle, 156);
    let (id, _) = battle
        .enemies()
        .find(|&(id, _)| battle.instance_uid(id) == 29)
        .unwrap();
    battle.recycle(id);
}

#[test]
fn an_enemy_without_combat_walks_through_a_blocker_and_is_shot() {
    // 279B320/B92C and 2A2DCA0: four previews and one enemy template.
    const OPERATOR: u32 = 6;
    const RANGER: u32 = 7;
    // The real ones, such as enemy_1008_ghost, have no exported animations.
    let mut r = record("enemy", NCBOW);
    for slot in ["_combat", "_attack", "_attackTrigger"] {
        *field(mode0(&mut r), slot) = json!([0, 0]);
    }
    let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &r);
    let (_root, data) = arena(NCBOW, |_| {});
    let play = |squad: &[Deploy<'_>]| {
        let run = Run::load(&data, ID, &prefabs, &input(squad)).unwrap_or_else(|e| panic!("{e}"));
        let mut b = recorded(Arc::new(run), 0);
        advance_to(&mut b, 250);
        b.trace().unwrap().to_vec()
    };
    // The way it goes, whatever its UID.
    let way = |records: &[Record]| {
        let ends = records.iter().filter_map(|r| match r.event {
            // An operator has no route.
            Event::UnitEnd {
                state,
                position,
                cursor: 0..,
                ..
            } => Some((r.frame, state, position)),
            _ => None,
        });
        ends.collect::<Vec<_>>()
    };
    let hits = |records: &[Record], by: u32| {
        let hit = |r: &&Record| matches!(r.event, Event::Modify { source, target_type: 0, .. } if source == by);
        records.iter().filter(hit).count()
    };
    let alone = play(&[]);
    // Spot strikes it as it passes, the ranger shoots it.
    let records = play(&[BLOCKER, (RANG, 2, (2, 1), 2)]);
    assert_eq!(way(&records), way(&alone));
    assert!(way(&alone).last().unwrap().2.0 > 2f32.to_bits());
    let held = |r: &Record| matches!(r.event, Event::Block { .. });
    assert!(!records.iter().any(held));
    assert!(hits(&records, OPERATOR) > 0 && hits(&records, RANGER) > 0);
}

/// 2B930EC-104: with `_useSpecificDeadAnim` an enemy stays an object for as long as its clip Die runs, half a
/// second for the slime, and else for one second.
#[test]
fn a_death_clip_says_how_long_an_enemy_stays() {
    let marked = |key: &str, specific: i32| {
        let mut r = record("enemy", key);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let enemy = objects.find(|o| o[1] == "Torappu.Battle.Enemy").unwrap();
        *field(enemy, "_useSpecificDeadAnim") = json!(specific);
        r
    };
    let (_root, data) = arena(SLIME, |enemy| {
        enemy["attributes"]["maxHp"]["m_value"] = json!(1);
    });
    let stays = |specific: i32| {
        let (_export, prefabs) = edited(&[SLIME], "enemy", SLIME, &marked(SLIME, specific));
        let input = input(&[BLOCKER, (RANG, 2, (2, 1), 2)]);
        let run = Run::load(&data, ID, &prefabs, &input).unwrap_or_else(|e| panic!("{e}"));
        let mut b = recorded(Arc::new(run), 0);
        let dies = |b: &BattleController| {
            let mut rows = b.trace().unwrap().iter();
            rows.any(|r| matches!(&r.event, Event::Log { log_type: 3, source, extra, .. } if source.kind == 2 && extra == "2"))
        };
        while !dies(&b) {
            assert!(b.fixed_frame_cnt() < 1000);
            b.on_tick(|_, _| {});
        }
        let from = b.fixed_frame_cnt();
        while b.enemies().next().is_some() {
            b.on_tick(|_, _| {});
        }
        b.fixed_frame_cnt() - from
    };
    assert_eq!([0, 1].map(stays), [30, 15]);

    // Without abilities nothing but that clip needs the skeleton.
    const SPINE: &str = "_-8266391204662417824";
    let (_root, data) = arena(NCBOW, |_| {});
    let refused = |specific: i32| {
        let mut r = marked(NCBOW, specific);
        for slot in ["_combat", "_attack", "_attackTrigger"] {
            *field(mode0(&mut r), slot) = json!([0, 0]);
        }
        let export = whole_export(&[NCBOW], |kind, key| {
            ((kind, key) == ("enemy", NCBOW)).then(|| r.clone())
        });
        let mut manifest = read(export.0.join("manifest.json").to_str().unwrap());
        let records = manifest["prefabs"].as_array_mut().unwrap();
        let before = records.len();
        records.retain(|e| e["kind"] != "spine" || !e["key"].as_str().unwrap().ends_with(SPINE));
        assert_eq!(before - records.len(), 1);
        save(&export, &manifest);
        let prefabs = PrefabData::open(&export.0).unwrap();
        let run = Run::load(&data, ID, &prefabs, &input(&[BLOCKER]));
        run.err().map(|e| e.to_string())
    };
    assert_eq!(refused(0), None);
    let error = refused(1).unwrap();
    let missing = "skeletonDataAsset [4,-8266391204662417824]: require this SkeletonDataAsset";
    assert!(error.contains(missing), "{error}");
}
