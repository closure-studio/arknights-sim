use super::side_tests::{advance_until, load, start};
use super::*;
use crate::engine::{Routine, Step, TickEvent};
use crate::entity::BattleSide;
use crate::stage::GridPosition;
use crate::stage::squad::Command;

const SPOT: (&str, GridPosition) = ("char_284_spot", GridPosition { row: 3, col: 5 });
const RANG: (&str, GridPosition) = ("char_503_rang", GridPosition { row: 4, col: 5 });

/// Both operators, whose `ops` are (frame, op, card).
fn run(ops: &[(u32, u8, u32)]) -> Run {
    load(&[SPOT, RANG], ops, BattleSide::Enemy)
}
fn frames(b: &mut BattleController, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
fn cost(b: &BattleController) -> i32 {
    b.game().unwrap().cost()
}
fn deployed(b: &BattleController) -> usize {
    b.operators().count()
}

#[test]
fn a_lock_of_the_cost_holds_until_each_of_its_bits_is_gone() {
    use CostLockReason::*;
    let mut run = run(&[(3000, 0, 1), (3000, 0, 2)]);
    run.initial = 0;
    let mut b = start(run);
    let recovers = |b: &mut BattleController| {
        let before = cost(b);
        frames(b, 40);
        cost(b) > before
    };
    assert!(recovers(&mut b));
    for (lock, reason, expected) in [
        (true, AutochessRest, false),
        (true, AutochessRest, false),
        (true, VaseMode, false),
        // It was locked twice, but only the other reason still holds.
        (false, AutochessRest, false),
        (false, VaseMode, true),
        // The value 3 has the bits of 1 and 2.
        (true, DialogShow, false),
        (false, SandboxV3WaitBase, true),
        (true, SandboxV3WaitBase, false),
        (false, DialogShow, false),
        (false, AutochessRest, true),
    ] {
        b.lock_cost_increasement(lock, reason);
        assert_eq!(recovers(&mut b), expected, "{lock} {reason:?}");
    }
}

#[test]
fn neither_the_cost_nor_the_cards_of_an_inactive_player_go_on() {
    // When the withdrawn card is ready again.
    let ready = |inactive: bool| {
        let mut run = run(&[(1, 0, 1), (2, 1, 1), (3000, 0, 2)]);
        run.initial = run.cap / 2;
        let mut b = start(run);
        frames(&mut b, 2);
        let before = cost(&b);
        b.mark_player_active(PlayerSide::Default, !inactive);
        frames(&mut b, 40);
        assert_eq!(cost(&b) > before, !inactive);
        b.mark_player_active(PlayerSide::Default, true);
        let is_ready = |r: &Record| matches!(r.event, Event::Card { from: 3, to: 1, .. });
        advance_until(&mut b, |b| b.trace().unwrap().iter().any(is_ready));
        b.fixed_frame_cnt()
    };
    assert_eq!(ready(true), ready(false) + 40);
}

#[test]
fn the_time_of_an_operation_counts_half_a_first_step_whatever_the_step_is() {
    // After one step of twice the length. 0.9 steps later is within half of that, but not within
    // half of the first step (270B690-270B6DC).
    for (later, frame) in [(0.4, 1), (0.6, 2), (0.9, 2)] {
        let mut run = run(&[(1, 0, 1), (3000, 0, 2)]);
        run.operations[0].stamp = (2. + later) * FIXED_DELTA_TIME_FP.as_float();
        let mut b = start(run);
        b.change_delta_play_time(FIXED_DELTA_TIME_FP * Fp::from(2));
        advance_until(&mut b, |b| deployed(b) == 1);
        assert_eq!(b.fixed_frame_cnt(), frame, "{later}");
    }
}

#[test]
fn an_operation_that_fails_stays_only_with_the_option_to_retry() {
    for retries in [true, false] {
        let mut run = run(&[(1, 0, 1), (3000, 0, 2)]);
        run.initial = 0;
        let mut b = BattleController::new(0);
        b.start_replay(Arc::new(run), retries);
        frames(&mut b, 1);
        assert_eq!(deployed(&b), 0);
        frames(&mut b, 1200);
        assert_eq!(deployed(&b), usize::from(retries));
    }
}

#[test]
fn operations_of_one_time_come_as_the_sort_of_the_log_leaves_them() {
    let run = run(&[(1, 0, 1), (1, 0, 2), (1, 1, 1), (1, 1, 2), (1, 0, 1)]);
    let order = run
        .operations
        .iter()
        .map(|request| (request.command == Command::Spawn, request.uid));
    // The fourth, fifth, third, first and second.
    let expected = [(false, 2), (true, 1), (false, 1), (true, 1), (true, 2)];
    assert_eq!(order.collect::<Vec<_>>(), expected);
}

/// What a mode can do to a battle that runs.
struct Mode {
    resumes: u32,
    lasts_until: u32,
}
impl GameMode for Mode {
    fn on_map_random_reset(&self, _seed: i32, random: &mut LegacyRandom) {
        *random = LegacyRandom::new(77);
    }
    fn final_schedule(&self, _: &mut BattleController, _: i32) -> Routine {
        let mut left = self.resumes;
        Routine::new(move |_| {
            left -= 1;
            if left == 0 { Step::Done } else { Step::Yield }
        })
    }
    fn game_not_finish_condition(&self, battle: &mut BattleController) -> bool {
        battle.fixed_frame_cnt() < self.lasts_until
    }
}

#[test]
fn a_game_mode_changes_the_map_stream_the_end_of_the_schedule_and_the_win() {
    let won = |mode: Option<Mode>| {
        let mut run = run(&[(3000, 0, 1), (3000, 0, 2)]);
        run.stage.waves.clear();
        let mut b = match mode {
            Some(mode) => BattleController::with_game_mode(Arc::new(mode), 0, 0),
            None => BattleController::new(0),
        };
        b.start_game(Arc::new(run));
        let first = b.running_game().map_random.next();
        advance_until(&mut b, |b| b.game().unwrap().result().is_some());
        assert_eq!(b.game().unwrap().result(), Some(GameResult::Win));
        (first, b.fixed_frame_cnt())
    };
    let mode = |resumes, lasts_until| {
        won(Some(Mode {
            resumes,
            lasts_until,
        }))
    };
    let (map, frame) = won(None);
    let first = LegacyRandom::new(77).next();
    assert_ne!(map, first);
    assert_eq!(mode(1, 0), (first, frame));
    assert_eq!(mode(5, 0), (first, frame + 3));
    assert_eq!(mode(1, 40), (first, 40));
}

#[test]
fn the_count_of_builds_starts_again_before_the_objects_update() {
    let mut run = run(&[(1, 0, 1), (3000, 0, 2)]);
    run.initial = run.cap;
    let mut b = start(run);
    frames(&mut b, 1);
    let id = b.operators().next().unwrap().0;
    assert_eq!(b.build_count, 1);
    let mut hatred = None;
    b.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::ObjectFixedUpdate) {
            // Any change of the taunt level reads the count again (2B6A628).
            let taunt = super::buff_tests::buff(
                "taunt",
                &[(
                    crate::engine::Attribute::TauntLevel,
                    crate::engine::Operation::Addition,
                    1.,
                )],
            );
            let own = b.add_buff(id, None, taunt).unwrap().unwrap();
            b.remove_buff(own);
            hatred = Some(b.character(id).hatred());
        }
    });
    assert_eq!(hatred, Some(b.character(id).built_at * Fp::from(1000)));
}
