use arknights_sim::engine::*;
use std::sync::{Arc, Mutex};

type Seen = Arc<Mutex<Vec<(u32, &'static str, Fp)>>>;

fn steps(count: i32) -> Fp {
    BattleController::new(0).delta_play_time_fp() * Fp::from(count)
}
fn half_a_step() -> Fp {
    steps(1) / Fp::from(2)
}
/// A tween from 0 to 8 that logs its values and, as -1, its end.
fn tween(seen: &Seen, label: &'static str, duration: Fp) -> Tween {
    let (update, stop) = (seen.clone(), seen.clone());
    let log = move |seen: &Seen, b: &BattleController, value| {
        let entry = (b.fixed_frame_cnt(), label, value);
        seen.lock().unwrap().push(entry);
    };
    Tween::new(Fp::from(0), Fp::from(8), duration, move |b, value| {
        log(&update, b, value)
    })
    .on_stop(move |b| log(&stop, b, Fp::from(-1)))
}
fn ticks(b: &mut BattleController, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
/// What was seen since the last call, the values as whole numbers.
fn take(seen: &Seen) -> Vec<(u32, &'static str, i32)> {
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    let whole = |(frame, label, value): (_, _, Fp)| (frame, label, value.as_float().round() as i32);
    seen.into_iter().map(whole).collect()
}

#[test]
fn tweens_advance_in_the_order_in_which_they_started() {
    let (mut b, seen) = (BattleController::new(0), Seen::default());
    b.start_tween(tween(&seen, "a", steps(2)));
    b.start_tween(tween(&seen, "b", steps(1)));
    // The first value comes at once.
    assert_eq!(take(&seen), [(0, "a", 0), (0, "b", 0)]);
    ticks(&mut b, 1);
    b.start_tween(tween(&seen, "c", steps(1)));
    ticks(&mut b, 2);
    let expected = [
        (1, "a", 4),
        (1, "b", 8),
        (1, "b", -1),
        (1, "c", 0),
        (2, "a", 8),
        (2, "a", -1),
        (2, "c", 8),
        (2, "c", -1),
    ];
    assert_eq!(take(&seen), expected);
}

#[test]
fn a_tween_ends_with_the_first_step_that_reaches_its_duration() {
    // Thirty steps are a little less than a second.
    for (duration, last) in [(Fp::from(1), 31), (steps(30), 30), (Fp::from(0), 1)] {
        let (mut b, seen) = (BattleController::new(0), Seen::default());
        b.start_tween(tween(&seen, "", duration));
        ticks(&mut b, last - 1);
        assert!(take(&seen).iter().all(|&(_, _, value)| value != -1));
        ticks(&mut b, 2);
        assert_eq!(take(&seen), [(last, "", 8), (last, "", -1)]);
    }
}

#[test]
fn the_step_that_ends_a_delay_counts_besides_what_is_left_of_it() {
    // After half a step of delay the first step has run one and a half (0x3A520AC, 0x3A520EC).
    for (delay, expected) in [
        (
            half_a_step(),
            &[(1, "", 4), (2, "", 7), (3, "", 8), (3, "", -1)][..],
        ),
        // A delay of whole steps ends without a value, and the next step counts once.
        (steps(1), &[(2, "", 3), (3, "", 5), (4, "", 8), (4, "", -1)]),
    ] {
        let (mut b, seen) = (BattleController::new(0), Seen::default());
        b.start_tween(tween(&seen, "", steps(3)).delay(delay));
        assert_eq!(take(&seen), [(0, "", 0)]);
        ticks(&mut b, 5);
        assert_eq!(take(&seen), expected);
    }
}

#[test]
fn a_tween_started_by_a_callback_waits_for_the_next_frame() {
    let (mut b, seen) = (BattleController::new(0), Seen::default());
    let next = seen.clone();
    let first = Tween::new(Fp::from(0), Fp::from(1), steps(1), |_, _| {});
    b.start_tween(first.on_stop(move |b| {
        b.start_tween(tween(&next, "next", steps(1)));
    }));
    ticks(&mut b, 3);
    assert_eq!(
        take(&seen),
        [(1, "next", 0), (2, "next", 8), (2, "next", -1)]
    );
}

#[test]
fn a_stopped_tween_says_so_once_and_moves_no_further() {
    let (mut b, seen) = (BattleController::new(0), Seen::default());
    let victim = Arc::new(Mutex::new(None));
    let stops = victim.clone();
    b.start_tween(Tween::new(
        Fp::from(0),
        Fp::from(1),
        steps(1),
        move |b, _| {
            if let Some(id) = *stops.lock().unwrap() {
                b.stop_tween(id);
            }
        },
    ));
    let id = b.start_tween(tween(&seen, "", steps(9)));
    *victim.lock().unwrap() = Some(id);
    ticks(&mut b, 2);
    b.stop_tween(id);
    assert_eq!(take(&seen), [(0, "", 0), (1, "", -1)]);
}

#[test]
fn a_clone_taken_inside_a_callback_goes_on_by_itself() {
    let (mut b, seen) = (BattleController::new(0), Seen::default());
    b.start_tween(tween(&seen, "", steps(4)));
    let inside = Arc::new(Mutex::new(None));
    let clone = inside.clone();
    b.start_tween(Tween::new(
        Fp::from(0),
        Fp::from(1),
        steps(1),
        move |b, _| {
            *clone.lock().unwrap() = Some(b.clone());
        },
    ));
    ticks(&mut b, 1);
    take(&seen);
    let clone = inside.lock().unwrap().take().unwrap();
    for mut b in [b, clone] {
        ticks(&mut b, 4);
        let expected = [(2, "", 4), (3, "", 6), (4, "", 8), (4, "", -1)];
        assert_eq!(take(&seen), expected);
    }
}
