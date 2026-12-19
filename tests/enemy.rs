mod common;

use arknights_sim::engine::{BattleController, Enemy, Phase, SchedulerCounts, TickEvent};
use arknights_sim::trace::{Event, Kind, Record};
use common::{
    ID, SLIME,
    replay::{E2, SEED, advance_to, pool_battle, recorded, stage},
};

// Addendum §3.5; errata 1:163 supplies the rx seed and counter for main_00-02.
const MAIN_COUNTER: u32 = 26;
const D1_STAGE: &str = "main_00-02";
const D1_END: u32 = 3958;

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
    for (frame, x, vx) in E2 {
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
fn p1_spawns_use_the_pool_before_same_frame_recycles() {
    // fin:1060,1080; static-only after F32. R3 design ruling:107–108 (M25, M26).
    let mut battle = pool_battle();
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
#[test]
fn d1_repeated_battles_have_identical_trace_text() {
    let stage = stage(D1_STAGE);
    let mut a = recorded(stage.clone(), MAIN_COUNTER);
    let mut b = recorded(stage, MAIN_COUNTER);
    advance_to(&mut a, D1_END);
    advance_to(&mut b, D1_END);
    assert!(
        a.trace().unwrap().to_string() == b.trace().unwrap().to_string(),
        "D1 {D1_STAGE} trace text differs through F{D1_END}"
    );
}

// fin:1081,793: compare public state without assuming whether older enemies have moved.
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
    // fin:793,1081; addendum:340,343. Check the R3 prefix and the full finish frame.
    for (id, counter, end) in [(D1_STAGE, MAIN_COUNTER, D1_END), ("main_04-02", 29, 1804)] {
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
        advance_to(&mut original, end - 1);
        assert_eq!(
            copy.trace().unwrap().to_string(),
            prefix,
            "{id} clone changed with original"
        );
        for frame in [end - 1, end] {
            advance_to(&mut original, frame);
            advance_to(&mut copy, frame);
            assert_same_state(&original, &copy, frame);
            assert!(original.trace() == copy.trace(), "{id} trace F{frame}");
            assert!(
                original.trace().unwrap().to_string() == copy.trace().unwrap().to_string(),
                "{id} text F{frame}"
            );
        }
    }
}

fn position_bits(enemy: &Enemy) -> (u32, u32) {
    let (x, y) = enemy.map_position();
    (x.to_bits(), y.to_bits())
}

#[test]
fn d1_recording_preserves_enemy_state_each_frame() {
    // Addendum:339–340; fin:766,1081: registry order is UID order, including finished enemies until recycle.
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
