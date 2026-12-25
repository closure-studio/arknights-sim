use arknights_sim::engine::{
    BattleController, Fp, GameMode, LegacyRandom, Phase, TickEvent, Tween, UserTime,
};
use std::sync::{Arc, Mutex};

const STEP_RAW: i64 = 143_165_440;
const STEP_BITS: u32 = 0x3D08_8880;
const FIRST: i32 = 1_976_681_210;
const SECOND: i32 = 551_155_468;
const THIRD: i32 = 2_145_952_487;

fn clock(controller: &BattleController) -> (u32, i64, u32) {
    (
        controller.fixed_frame_cnt(),
        controller.fixed_play_time().raw_value(),
        controller.fixed_play_time_float().to_bits(),
    )
}

#[test]
fn on_tick_accumulates_fixed_and_float_time_independently() {
    // RestoreDeltaTimeScale 0x26E4610, OnTick 0x26D9368–0x26D93D0.
    let mut controller = BattleController::new(0);
    let mut completed = 0;
    for (frame, raw, bits) in [
        (0, 0, 0),
        (1, STEP_RAW, STEP_BITS),
        (30, 4_294_963_200, 0x3F7F_FFF0),
        (31, 4_438_128_640, 0x3F84_443C),
        (300, 42_949_632_000, 0x411F_FFD8),
        (7447, 1_066_153_031_680, 0x4378_41D6),
    ] {
        for _ in completed..frame {
            controller.on_tick(|_, _| {});
        }
        completed = frame;
        assert_eq!(clock(&controller), (frame, raw, bits));
        assert_eq!(
            controller.delta_play_time_fp().raw_value(),
            STEP_RAW,
            "frame {frame}"
        );
        assert_eq!(
            controller.delta_play_time().to_bits(),
            STEP_BITS,
            "frame {frame}"
        );
        if frame == 300 {
            let fixed = controller.fixed_play_time().raw_value() as f64 / 4_294_967_296.0;
            assert_eq!(fixed, 9.999990463256836);
            assert_eq!(
                f64::from(controller.fixed_play_time_float()),
                9.999961853027344
            );
        }
    }
}

#[test]
fn on_tick_reproduces_runtime_measured_battle_clocks() {
    // Client 2.8.01 final clocks at BattleController.OnTick return (docs/CLOCK.md).
    let mut controller = BattleController::new(0);
    let mut completed = 0;
    for (frame, raw, bits) in [
        (3978, 569_512_120_320, 0x4304_9961),
        (4226, 605_017_149_440, 0x430C_DE19),
        (4303, 616_040_888_320, 0x430F_6F4E),
        (5834, 835_227_176_960, 0x4342_7AA1),
        (6060, 867_582_566_400, 0x434A_0393),
        (6843, 979_681_105_920, 0x4364_1E9A),
    ] {
        for _ in completed..frame {
            controller.on_tick(|_, _| {});
        }
        completed = frame;
        assert_eq!(clock(&controller), (frame, raw, bits));
        assert_eq!(
            controller.delta_play_time_fp().raw_value(),
            STEP_RAW,
            "frame {frame}"
        );
    }
}

#[test]
fn fixed_play_time_first_reaches_one_second_on_frame_31() {
    // Deterministic getter 0x26C88E8.
    let mut controller = BattleController::new(0);
    for frame in 0..=31 {
        if frame > 0 {
            controller.on_tick(|_, _| {});
        }
        assert_eq!(
            controller.fixed_play_time() >= Fp::from(1),
            frame == 31,
            "frame {frame}"
        );
    }
    assert_eq!(controller.fixed_frame_cnt(), 31);
}

#[test]
fn on_tick_advances_the_clock_before_all_nine_phases_in_order() {
    // OnTick 0x26D9368–0x26D9810.
    let mut controller = BattleController::new(0);
    for expected in [(1, STEP_RAW, STEP_BITS), (2, 286_330_880, 0x3D88_8880)] {
        let mut events = Vec::new();
        controller.on_tick(|state, event| {
            events.push(event);
            assert_eq!(clock(state), expected, "{event:?}");
        });
        assert_eq!(
            events,
            [
                Phase::Clock,
                Phase::ActivePlayers,
                Phase::ObjectFixedUpdate,
                Phase::BattleSystems,
                Phase::PlayerOrReplayInput,
                Phase::PhysicsAndDialog,
                Phase::CoroutineSimulateTick,
                Phase::GlobalBuffAndEnv,
                Phase::ObjectLateFixedUpdate,
            ]
            .map(TickEvent::Phase)
        );
    }
}

#[test]
fn reset_seed_starts_two_independent_sequences_from_the_same_seed() {
    // ResetSeed(int) 0x26D8468, Next 0x98167C4.
    let mut controller = BattleController::new(0);
    assert_eq!(controller.random_imp().next(), FIRST);
    assert_eq!(controller.random_imp().next(), SECOND);
    assert_eq!(controller.random_trivial().next(), FIRST);
    assert_eq!(controller.random_imp().next(), THIRD);
    assert_eq!(controller.random_trivial().next(), SECOND);

    let mut controller = BattleController::new(1);
    let first = 787_814_235;
    assert_eq!(controller.random_imp().next(), first);
    assert_eq!(controller.random_trivial().next(), first);
}

#[test]
fn tracing_on_tick_preserves_clock_values_and_consumes_neither_stream() {
    let mut traced = BattleController::new(0);
    let mut silent = BattleController::new(0);
    let mut trace = Vec::new();
    for _ in 0..300 {
        traced.on_tick(|state, event| trace.push((event, clock(state))));
        silent.on_tick(|_, _| {});
        assert_eq!(clock(&traced), clock(&silent));
    }
    assert_eq!(trace.len(), 300 * 9);
    for controller in [&mut traced, &mut silent] {
        assert_eq!(controller.random_imp().next(), FIRST);
        assert_eq!(controller.random_trivial().next(), FIRST);
    }
}

#[test]
fn restoring_frame_30_replays_phases_clocks_and_unequal_stream_positions() {
    let mut controller = BattleController::new(0);
    for _ in 0..30 {
        controller.on_tick(|_, _| {});
    }
    assert_eq!(controller.random_imp().next(), FIRST);
    assert_eq!(controller.random_imp().next(), SECOND);
    assert_eq!(controller.random_trivial().next(), FIRST);
    let saved = controller.clone();

    let replay = |controller: &mut BattleController| {
        let mut trace = Vec::new();
        let mut draws = Vec::new();
        for _ in 31..=300 {
            controller.on_tick(|state, event| trace.push((event, clock(state))));
            draws.push((
                controller.random_imp().next(),
                controller.random_trivial().next(),
            ));
        }
        assert_eq!(controller.fixed_frame_cnt(), 300);
        (trace, draws)
    };
    let expected = replay(&mut controller);
    controller = saved;
    assert_eq!(controller.fixed_frame_cnt(), 30);
    assert_eq!(replay(&mut controller), expected);
}

#[test]
fn interleaved_battles_keep_their_own_clocks_and_stream_positions() {
    let mut a = BattleController::new(0);
    let mut b = BattleController::new(0);
    a.on_tick(|_, _| {});
    assert_eq!(a.random_imp().next(), FIRST);
    assert_eq!(clock(&b), (0, 0, 0));
    assert_eq!(b.random_imp().next(), FIRST);
    b.on_tick(|_, _| {});
    b.on_tick(|_, _| {});
    assert_eq!(b.random_trivial().next(), FIRST);
    assert_eq!(clock(&a), (1, STEP_RAW, STEP_BITS));
    assert_eq!(a.random_trivial().next(), FIRST);
    assert_eq!(a.random_imp().next(), SECOND);
    assert_eq!(b.fixed_frame_cnt(), 2);
    assert_eq!(b.random_imp().next(), SECOND);
    assert_eq!(b.random_trivial().next(), SECOND);
}

#[test]
fn a_change_of_the_step_comes_with_the_next_frame_but_counts_for_a_new_wait() {
    let mut controller = BattleController::new(0);
    let step = controller.delta_play_time_fp();
    let steps = |count| step * Fp::from(count);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let tween = Tween::new(Fp::from(0), steps(9), steps(9), move |_, value| {
        log.lock().unwrap().push(value);
    });
    controller.start_tween(tween);
    let resumed = Arc::new(Mutex::new(0));
    let log = resumed.clone();
    controller.on_tick(|battle, event| {
        if event == TickEvent::Phase(Phase::BattleSystems) {
            battle.change_delta_play_time(steps(2));
            let log = log.clone();
            let callback =
                move |b: &mut BattleController| *log.lock().unwrap() = b.fixed_frame_cnt();
            // 7.5 of the new steps, of which the even number is 8.
            battle.invoke_async_fixed_seconds(None, callback, 0.5);
        }
    });
    assert_eq!(controller.fixed_play_time(), steps(1));
    controller.on_tick(|_, _| {});
    assert_eq!(controller.fixed_play_time(), steps(3));
    controller.on_tick(|battle, event| {
        if event == TickEvent::Phase(Phase::Clock) {
            battle.restore_delta_play_time();
        }
    });
    assert_eq!(controller.fixed_play_time(), steps(5));
    controller.on_tick(|_, _| {});
    assert_eq!(controller.fixed_play_time(), steps(6));
    // Its values, in whole steps.
    let whole = |value: &Fp| (value.as_float() / step.as_float()).round() as i32;
    let values: Vec<_> = seen.lock().unwrap().iter().map(whole).collect();
    assert_eq!(values, [0, 1, 3, 5, 6]);
    for _ in 4..10 {
        controller.on_tick(|_, _| {});
    }
    assert_eq!(*resumed.lock().unwrap(), 8);
}

/// Starts with another seed, takes the stream of the battle away and ignores two frames.
struct Mode;
impl GameMode for Mode {
    fn init(&self, random_seed: &mut i32) {
        assert_eq!(*random_seed, 5);
        *random_seed = 1;
    }
    fn on_important_random_reset(&self, seed: i32, random: &mut LegacyRandom) {
        assert_eq!(seed, 1);
        *random = LegacyRandom::new(0);
    }
    fn ignore_fixed_play_time_statistics(&self, battle: &BattleController) -> bool {
        matches!(battle.fixed_frame_cnt(), 2 | 3)
    }
}

#[test]
fn a_game_mode_decides_the_streams_and_which_time_counts_for_the_player() {
    let mut controller = BattleController::with_game_mode(Arc::new(Mode), 5, 0);
    assert_eq!(controller.random_imp().next(), FIRST);
    assert_eq!(
        controller.random_trivial().next(),
        LegacyRandom::new(1).next()
    );
    let mut times = Vec::new();
    for _ in 0..4 {
        controller.on_tick(|_, _| {});
        times.push(controller.user_fixed_play_time());
    }
    let steps = |count| UserTime(controller.delta_play_time_fp() * Fp::from(count));
    assert_eq!(times, [1, 1, 1, 2].map(steps));
    assert_eq!(controller.fixed_play_time().raw_value(), 4 * STEP_RAW);
}
