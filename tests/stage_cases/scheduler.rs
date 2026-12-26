use crate::common::{
    ID, SLIME,
    replay::{SEED, advance_to, recorded, scenario, slime, stage},
};
use arknights_sim::engine::{BattleController, EnemyState, PlayerSide, SchedulerCounts};
use arknights_sim::trace::{Event, Record};
use std::panic::{RefUnwindSafe, UnwindSafe};

// All eleven spawns precede the last wave poll (xrev2 §3.10), hence F2620 − 1 suffices.
const MAIN_WINDOW: u32 = 2619;

fn records(battle: &BattleController) -> impl Iterator<Item = &Record> {
    battle.trace().unwrap().iter()
}

// Both lists have been appended to, no wave or enemy has finished.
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

#[test]
fn s1_enemies_are_born_and_counted_on_the_dispatch_frame() {
    // xrev2 §3.7: Born lasts through dispatch, not necessarily the next tick.
    let mut battle = scenario(2, &[slime(2, 0, 2, false)], None);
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
fn e3_map_draws_both_axes_even_for_zero_jitter() {
    // xrev3 §3.6: route 2 consumes the first pair even with zero range.
    let mut battle = recorded(stage(ID), 24); // StartGame 26, after two temporary enemies.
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
    // Demon 39 uses the rounded load temporary; 41 still needs a fresh holder.
    let mut battle = recorded(stage("main_04-02"), 24); // StartGame 29, after five.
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
    // 73 − 26 = 47, including preview allocations.
    let stage = stage(ID);
    let mut base = recorded(stage.clone(), 24);
    let mut shifted = recorded(stage, 71);
    advance_to(&mut base, MAIN_WINDOW);
    advance_to(&mut shifted, MAIN_WINDOW);
    let mut expected = base.trace().unwrap().to_vec();
    for record in &mut expected {
        match &mut record.event {
            Event::Search { .. }
            | Event::Block { .. }
            | Event::Unblock { .. }
            | Event::UnblockAll { .. }
            | Event::Cast { .. }
            | Event::Launch { .. }
            | Event::Fly { .. }
            | Event::FlyEnd { .. }
            | Event::ProjReached { .. }
            | Event::ProjRecycle { .. }
            | Event::ProjStop { .. }
            | Event::Impact { .. }
            | Event::Die { .. }
            | Event::Effect { .. }
            | Event::CastEnd { .. }
            | Event::AnimEvent { .. }
            | Event::Cancel { .. }
            | Event::Recover { .. }
            | Event::Skill { .. }
            | Event::BuffOn { .. }
            | Event::BuffOff { .. }
            | Event::HpZero { .. }
            | Event::Damage { .. }
            | Event::Draw { .. }
            | Event::Death { .. }
            | Event::EnemyState { .. } => panic!("combat in an empty-squad run"),
            Event::Init { uid, .. }
            | Event::Panel { uid, .. }
            | Event::CostMod { uid, .. }
            | Event::CharState { uid, .. }
            | Event::CharFinish { uid, .. }
            | Event::CharRecycle { uid }
            | Event::Deploy { uid, .. }
            | Event::Preset { uid, .. }
            | Event::Allocate { uid }
            | Event::Foot { uid, .. }
            | Event::Spawn { uid, .. }
            | Event::Tick { uid, .. }
            | Event::Finish { uid, .. }
            | Event::Recycle { uid, .. } => *uid += 47,
            Event::Start { .. }
            | Event::Cost { .. }
            | Event::Card { .. }
            | Event::Wave { .. }
            | Event::Action { .. }
            | Event::FinishGame { .. } => {}
        }
    }
    let actual = shifted.trace().unwrap();
    assert_eq!(actual.len(), expected.len(), "D2 length");
    for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(a, b, "D2 record #{i} at F{}", b.frame);
    }
}

#[test]
fn c1_recording_without_a_game_preserves_the_tick_stream() {
    // Include object callbacks as well as phase boundaries.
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
        assert!(recording.trace().is_none_or(<[_]>::is_empty), "C1 F{frame}");
    }
}

// Caller errors before the first tick and after start_game.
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
