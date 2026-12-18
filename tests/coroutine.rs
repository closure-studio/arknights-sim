use Phase::*;
use arknights_sim::engine::*;
use std::sync::{Arc, Mutex};

type Entry = (u32, Option<Phase>, &'static str);
const P7: Option<Phase> = Some(CoroutineSimulateTick);

#[derive(Clone, Default)]
struct Log {
    phase: Arc<Mutex<Option<Phase>>>,
    entries: Arc<Mutex<Vec<Entry>>>,
}
impl Log {
    fn record(&self, b: &BattleController, label: &'static str) {
        let phase = *self.phase.lock().unwrap();
        self.entries
            .lock()
            .unwrap()
            .push((b.fixed_frame_cnt(), phase, label));
    }

    fn check(&self, expected: &[Entry]) {
        assert_eq!(*self.entries.lock().unwrap(), expected);
    }

    fn tick(
        &self,
        b: &mut BattleController,
        mut act: impl FnMut(&mut BattleController, TickEvent),
    ) {
        b.on_tick(|b, e| {
            if let TickEvent::Phase(p) = e {
                *self.phase.lock().unwrap() = Some(p);
            }
            act(b, e);
        });
        *self.phase.lock().unwrap() = None;
    }

    fn through(&self, b: &mut BattleController, end: u32) {
        for _ in b.fixed_frame_cnt()..end {
            self.tick(b, |_, _| {});
        }
    }

    fn callback(&self, label: &'static str) -> impl Fn(&mut BattleController) + Clone + use<> {
        let log = self.clone();
        move |b| log.record(b, label)
    }

    fn sequence(&self, labels: &'static [&'static str]) -> Routine {
        let mut steps = labels.iter();
        let log = self.clone();
        Routine::new(move |b| {
            log.record(b, steps.next().unwrap());
            if steps.len() == 0 {
                Step::Done
            } else {
                Step::Yield
            }
        })
    }

    fn parent(&self, child: Routine, done: &'static str) -> Routine {
        let mut child = Some(child);
        let log = self.clone();
        Routine::new(move |b| {
            if let Some(c) = child.take() {
                return Step::Child(c);
            }
            log.record(b, done);
            Step::Done
        })
    }
}

#[test]
fn ids_include_immediate_completion_but_only_suspended_work_resumes() {
    for immediate in [false, true] {
        let mut b = BattleController::with_global_counter(0, 100);
        let log = Log::default();
        assert_eq!(CoroutineId::NULL.simulator_id(), 0);
        assert!(!b.stop_battle_coroutine(CoroutineId::NULL));
        let id = b.start_battle_coroutine(
            None,
            log.sequence(if immediate {
                &["A1"]
            } else {
                &["A1", "A2", "A3"]
            }),
        );
        assert_eq!(id.simulator_id(), 1);
        if immediate {
            assert!(!b.stop_battle_coroutine(id));
            assert_eq!(
                b.invoke_next_fixed_frame(None, log.callback("B"))
                    .simulator_id(),
                2
            );
        }
        log.through(&mut b, 3);
        assert!(!b.stop_battle_coroutine(id));
        if immediate {
            log.check(&[(0, None, "A1"), (1, P7, "B")]);
        } else {
            log.check(&[(0, None, "A1"), (1, P7, "A2"), (2, P7, "A3")]);
        }
    }
}

#[test]
fn snapshot_excludes_synchronous_start_inside_b() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    log.through(&mut b, 99);
    log.tick(&mut b, |b, e| {
        let (id, r) = match e {
            TickEvent::Phase(ObjectFixedUpdate) => (1, log.sequence(&["A0", "A1"])),
            TickEvent::Phase(PlayerOrReplayInput) => {
                let l = log.clone();
                let mut first = true;
                (
                    2,
                    Routine::new(move |b| {
                        if std::mem::take(&mut first) {
                            l.record(b, "B0");
                            return Step::Yield;
                        }
                        l.record(b, "B1");
                        assert_eq!(
                            b.start_battle_coroutine(None, l.sequence(&["D0", "D1"]))
                                .simulator_id(),
                            4
                        );
                        l.record(b, "B-after-start");
                        Step::Done
                    }),
                )
            }
            TickEvent::Phase(PhysicsAndDialog) => (3, log.sequence(&["C0", "C1"])),
            _ => return,
        };
        assert_eq!(b.start_battle_coroutine(None, r).simulator_id(), id);
    });
    log.through(&mut b, 101);
    log.check(&[
        (100, Some(ObjectFixedUpdate), "A0"),
        (100, Some(PlayerOrReplayInput), "B0"),
        (100, Some(PhysicsAndDialog), "C0"),
        (100, P7, "A1"),
        (100, P7, "B1"),
        (100, P7, "D0"),
        (100, P7, "B-after-start"),
        (100, P7, "C1"),
        (101, P7, "D1"),
    ]);
}

#[test]
fn nested_registration_precedes_creator() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let l = log.clone();
    let mut first = true;
    let a = b.start_battle_coroutine(
        None,
        Routine::new(move |b| {
            if std::mem::take(&mut first) {
                l.record(b, "A0");
                assert_eq!(
                    b.start_battle_coroutine(None, l.sequence(&["B0", "B1"]))
                        .simulator_id(),
                    2
                );
                l.record(b, "A-after");
                return Step::Yield;
            }
            l.record(b, "A1");
            Step::Done
        }),
    );
    assert_eq!(a.simulator_id(), 1);
    log.through(&mut b, 2);
    log.check(&[
        (0, None, "A0"),
        (0, None, "B0"),
        (0, None, "A-after"),
        (1, P7, "B1"),
        (1, P7, "A1"),
    ]);
}

#[test]
fn stopping_ahead_keeps_the_following_slot() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let victim = Arc::new(Mutex::new(CoroutineId::NULL));
    let v = victim.clone();
    let l = log.clone();
    b.invoke_next_fixed_frame(None, move |b| {
        l.record(b, "A1");
        let id = *v.lock().unwrap();
        assert!(b.stop_battle_coroutine(id));
        assert!(!b.stop_battle_coroutine(id));
    });
    *victim.lock().unwrap() = b.invoke_next_fixed_frame(None, log.callback("B1"));
    b.invoke_next_fixed_frame(None, log.callback("C1"));
    log.through(&mut b, 2);
    log.check(&[(1, P7, "A1"), (1, P7, "C1")]);
}

#[test]
fn self_stop_discards_old_stack_but_allows_synchronous_descent() {
    for exit in ["yield", "done", "child", "grandchild"] {
        let mut b = BattleController::new(0);
        let log = Log::default();
        let l = log.clone();
        let own = Arc::new(Mutex::new(CoroutineId::NULL));
        let saved = own.clone();
        let mut first = true;
        let r = Routine::new(move |b| {
            if std::mem::take(&mut first) {
                l.record(b, "start");
                return Step::Yield;
            }
            let id = *saved.lock().unwrap();
            assert!(b.stop_battle_coroutine(id));
            assert!(!b.stop_battle_coroutine(id));
            l.record(b, "after stop");
            match exit {
                "yield" => Step::Yield,
                "done" => Step::Done,
                "child" => Step::Child(l.sequence(&["G0", "G1"])),
                _ => {
                    let g = l.clone();
                    Step::Child(Routine::new(move |b| {
                        g.record(b, "G0");
                        Step::Child(g.sequence(&["H0", "H1"]))
                    }))
                }
            }
        });
        let r = if exit == "yield" {
            r
        } else {
            log.parent(r, "ancestor")
        };
        let id = b.start_battle_coroutine(None, r);
        *own.lock().unwrap() = id;
        log.through(&mut b, 3);
        assert!(!b.stop_battle_coroutine(id));
        let mut expected = vec![(0, None, "start"), (1, P7, "after stop")];
        if matches!(exit, "child" | "grandchild") {
            expected.push((1, P7, "G0"));
        }
        if exit == "grandchild" {
            expected.push((1, P7, "H0"));
        }
        log.check(&expected);
    }
}

#[test]
fn newly_registered_d_and_creator_cancel_independently() {
    for stop_d in [true, false] {
        let mut b = BattleController::new(0);
        let log = Log::default();
        let l = log.clone();
        let host = b.create_coroutine_host(true);
        let a = Routine::new(move |b| {
            match b.fixed_frame_cnt() {
                0 => return Step::Yield,
                1 => l.record(b, "A"),
                _ => {
                    l.record(b, "A2");
                    return Step::Done;
                }
            }
            let d = b.start_battle_coroutine(None, l.sequence(&["D0", "D1"]));
            assert_eq!(d.simulator_id(), 2);
            if stop_d {
                assert!(b.stop_battle_coroutine(d));
            } else {
                b.stop_all_battle_coroutines(host);
            }
            Step::Yield
        });
        b.start_battle_coroutine(Some(host), a);
        log.through(&mut b, 3);
        let mut expected = vec![(1, P7, "A"), (1, P7, "D0")];
        expected.push((2, P7, if stop_d { "A2" } else { "D1" }));
        log.check(&expected);
    }
}

#[test]
fn stop_all_skips_initializing_handler() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let h = b.create_coroutine_host(true);
    let a = b.invoke_next_fixed_frame(Some(h), log.callback("A"));
    let l = log.clone();
    let mut first = true;
    b.start_battle_coroutine(
        Some(h),
        Routine::new(move |b| {
            if std::mem::take(&mut first) {
                b.stop_all_battle_coroutines(h);
                assert!(!b.stop_battle_coroutine(a));
                return Step::Yield;
            }
            l.record(b, "B");
            Step::Done
        }),
    );
    log.through(&mut b, 2);
    log.check(&[(1, P7, "B")]);
}

#[test]
fn stop_all_in_snapshot_removes_running_and_later_matches() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let h = b.create_coroutine_host(true);
    let k = b.create_coroutine_host(true);
    let l = log.clone();
    let mut first = true;
    let a = b.start_battle_coroutine(
        Some(h),
        Routine::new(move |b| {
            if std::mem::take(&mut first) {
                return Step::Yield;
            }
            b.stop_all_battle_coroutines(h);
            l.record(b, "after stop");
            Step::Yield
        }),
    );
    for (host, label) in [(k, "B"), (h, "C"), (k, "D")] {
        b.invoke_next_fixed_frame(Some(host), log.callback(label));
    }
    log.through(&mut b, 2);
    assert!(!b.stop_battle_coroutine(a));
    log.check(&[(1, P7, "after stop"), (1, P7, "B"), (1, P7, "D")]);
}

#[test]
fn activity_is_sampled_only_at_entry_and_rejection_is_final() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let h = b.create_coroutine_host(false);
    let start = |b: &mut BattleController| {
        b.start_battle_coroutine(Some(h), log.sequence(&["start", "resume"]))
    };
    let inactive = start(&mut b);
    assert_eq!(inactive.simulator_id(), 1);
    assert!(!b.stop_battle_coroutine(inactive));
    b.set_coroutine_host_active(h, true);
    assert_eq!(start(&mut b).simulator_id(), 2);
    b.set_coroutine_host_active(h, false);
    b.set_coroutine_host_active(h, true);
    log.through(&mut b, 1);
    let rejected = start(&mut b);
    b.set_coroutine_host_active(h, false);
    log.through(&mut b, 2);
    b.set_coroutine_host_active(h, true);
    log.through(&mut b, 3);
    assert!(!b.stop_battle_coroutine(rejected));
    let l = log.clone();
    b.start_battle_coroutine(
        Some(h),
        Routine::new(move |b| {
            b.set_coroutine_host_active(h, false);
            l.record(b, "A");
            Step::Child(l.sequence(&["B0", "B1"]))
        }),
    );
    log.through(&mut b, 5);
    log.check(&[
        (0, None, "start"),
        (1, P7, "resume"),
        (1, None, "start"),
        (3, None, "A"),
        (3, None, "B0"),
    ]);
}

#[test]
fn first_touch_defers_return_but_yielded_children_unwind_together() {
    for depth in 0..=3 {
        let mut b = BattleController::new(0);
        let log = Log::default();
        let l = log.clone();
        let mut turn = 0;
        b.start_battle_coroutine(
            None,
            Routine::new(move |b| {
                turn += 1;
                if turn == 1 {
                    l.record(b, "P0");
                    return Step::Child(match depth {
                        0 | 3 => l.sequence(&["C0"]),
                        1 => l.sequence(&["C0", "C1"]),
                        _ => {
                            let m = l.clone();
                            let mut first = true;
                            Routine::new(move |b| {
                                if std::mem::take(&mut first) {
                                    m.record(b, "B0");
                                    return Step::Child(m.sequence(&["C0", "C1"]));
                                }
                                m.record(b, "B1");
                                Step::Done
                            })
                        }
                    });
                }
                if depth == 3 && turn == 2 {
                    return Step::Child(l.sequence(&["D0"]));
                }
                l.record(b, "P1");
                Step::Done
            }),
        );
        log.through(&mut b, 3);
        match depth {
            0 => log.check(&[(0, None, "P0"), (0, None, "C0"), (1, P7, "P1")]),
            1 => log.check(&[
                (0, None, "P0"),
                (0, None, "C0"),
                (1, P7, "C1"),
                (1, P7, "P1"),
            ]),
            2 => log.check(&[
                (0, None, "P0"),
                (0, None, "B0"),
                (0, None, "C0"),
                (1, P7, "C1"),
                (1, P7, "B1"),
                (1, P7, "P1"),
            ]),
            _ => log.check(&[
                (0, None, "P0"),
                (0, None, "C0"),
                (1, P7, "D0"),
                (2, P7, "P1"),
            ]),
        }
    }
}

#[test]
fn birth_in_scheduler_joins_late_round_before_first_main_round() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    log.through(&mut b, 99);
    let l = log.clone();
    b.invoke_next_fixed_frame(None, move |b| {
        let x = b.allocate(PlayerSide::Default, None);
        b.born(x, |b, _| l.record(b, "birth"));
    });
    for _ in 0..2 {
        log.tick(&mut b, |b, e| match e {
            TickEvent::LateTick(_) if b.fixed_frame_cnt() == 100 => {
                b.start_battle_coroutine(None, log.sequence(&["late", "from late"]));
            }
            TickEvent::Tick(_) => {
                b.start_battle_coroutine(None, log.sequence(&["main", "from main"]));
            }
            _ => {}
        });
    }
    log.check(&[
        (100, P7, "birth"),
        (100, Some(ObjectLateFixedUpdate), "late"),
        (101, Some(ObjectFixedUpdate), "main"),
        (101, P7, "from late"),
        (101, P7, "from main"),
    ]);
}

#[test]
fn s1_next_opportunity_depends_on_snapshot_cutoff() {
    fn request(b: &mut BattleController, l: &Log, label: &'static str) {
        let initial = l.callback(label);
        b.start_battle_coroutine(
            None,
            Routine::new(move |b| {
                initial(b);
                Step::Done
            }),
        );
        b.invoke_next_fixed_frame(None, l.callback(label));
    }
    let mut b = BattleController::new(0);
    let log = Log::default();
    log.through(&mut b, 59);
    let l = log.clone();
    b.invoke_next_fixed_frame(None, move |b| request(b, &l, "7"));
    log.tick(&mut b, |b, e| {
        if let TickEvent::Phase(p) = e {
            request(
                b,
                &log,
                match p {
                    Clock => "1",
                    ActivePlayers => "2",
                    ObjectFixedUpdate => "3",
                    BattleSystems => "4",
                    PlayerOrReplayInput => "5",
                    PhysicsAndDialog => "6",
                    CoroutineSimulateTick => "7b",
                    GlobalBuffAndEnv => "8",
                    ObjectLateFixedUpdate => "9",
                },
            );
        }
    });
    request(&mut b, &log, "outside");
    log.through(&mut b, 62);
    log.check(&[
        (60, Some(Clock), "1"),
        (60, Some(ActivePlayers), "2"),
        (60, Some(ObjectFixedUpdate), "3"),
        (60, Some(BattleSystems), "4"),
        (60, Some(PlayerOrReplayInput), "5"),
        (60, Some(PhysicsAndDialog), "6"),
        (60, P7, "7b"),
        (60, P7, "7"),
        (60, P7, "1"),
        (60, P7, "2"),
        (60, P7, "3"),
        (60, P7, "4"),
        (60, P7, "5"),
        (60, P7, "6"),
        (60, P7, "7b"),
        (60, Some(GlobalBuffAndEnv), "8"),
        (60, Some(ObjectLateFixedUpdate), "9"),
        (60, None, "outside"),
        (61, P7, "7"),
        (61, P7, "8"),
        (61, P7, "9"),
        (61, P7, "outside"),
    ]);
}

fn check_wait(wait: Routine, n: u32) {
    let mut b = BattleController::new(0);
    let log = Log::default();
    b.start_battle_coroutine(None, log.parent(wait, "done"));
    log.through(&mut b, n + 1);
    log.check(&[(n, P7, "done")]);
}

#[test]
fn wait_counts_preserve_quotient_precision_and_even_ties() {
    let b = BattleController::new(0);
    assert_eq!(b.delta_play_time().to_bits(), 0x3D08_8880);
    assert_eq!(b.delta_play_time_fp().raw_value(), 143_165_440);
    for (bits, raw, nf, np) in [
        (0xBF80_0000, -4_294_967_296, 1, 1),
        (0, 0, 1, 1),
        (0x3D08_8889, 143_165_584, 1, 1),
        (0x3EFF_FFF0, 2_147_481_600, 15, 15),
        (0x3F00_0000, 2_147_483_648, 15, 15),
        (0x3F80_0000, 4_294_967_296, 30, 30),
        (0x3F84_432D, 4_437_989_888, 31, 31),
        (0x4040_0000, 12_884_901_888, 90, 90),
        (0x3DAA_AAA0, 357_913_600, 2, 2),
        (0x3DEE_EEE0, 501_079_040, 4, 4),
        (0x3F82_221A, 4_366_545_920, 30, 30),
        (0x4188_EEE6, 73_515_450_368, 514, 513),
    ] {
        let f = f32::from_bits(bits);
        let p = Fp::from_raw(raw);
        check_wait(wait_for_fixed_seconds(f), nf);
        check_wait(wait_for_fixed_seconds_fp(p), np);
        check_wait(wait_while_for_fixed_seconds(|_| true, f), nf);
        check_wait(wait_while_for_fixed_seconds_fp(|_| true, p), np);
    }
    for (raw, n) in [
        (357_913_599, 2),
        (357_913_600, 2),
        (357_913_601, 3),
        (501_079_039, 3),
        (501_079_040, 4),
        (501_079_041, 4),
    ] {
        check_wait(wait_for_fixed_seconds_fp(Fp::from_raw(raw)), n);
    }
}

#[test]
fn s2_same_frame_resume_counts_toward_delay() {
    fn schedule(b: &mut BattleController, log: &Log, first_id: u64) {
        assert_eq!(b.fixed_play_time().raw_value(), 14_316_544_000);
        for (i, (bits, label)) in [
            (0x3D08_8889, "1/30"),
            (0x3F00_0000, "half"),
            (0x3EFF_FFF0, "15 delta"),
            (0x3F80_0000, "one"),
            (0x3F84_432D, "1.0333"),
            (0x4040_0000, "three"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = b.invoke_async_fixed_seconds(None, log.callback(label), f32::from_bits(bits));
            assert_eq!(id.simulator_id(), first_id + i as u64);
        }
        for (i, (wait, label)) in [
            (wait_for_fixed_seconds(1.), "float"),
            (wait_for_fixed_seconds_fp(Fp::from(1)), "fp"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                b.start_battle_coroutine(None, log.parent(wait, label))
                    .simulator_id(),
                first_id + 6 + i as u64
            );
        }
    }
    for post in [false, true] {
        let mut b = BattleController::new(0);
        let log = Log::default();
        log.through(&mut b, 99);
        if post {
            let l = log.clone();
            b.invoke_next_fixed_frame(None, move |b| schedule(b, &l, 2));
        }
        log.tick(&mut b, |b, e| {
            if !post && e == TickEvent::Phase(ObjectFixedUpdate) {
                schedule(b, &log, 1)
            }
        });
        let mut expected = vec![];
        for (frame, raw, labels) in [
            (100, 14_316_544_000, &["1/30"][..]),
            (114, 16_320_860_160, &["half", "15 delta"]),
            (129, 18_468_341_760, &["one", "float", "fp"]),
            (130, 18_611_507_200, &["1.0333"]),
            (189, 27_058_268_160, &["three"]),
        ] {
            let end = frame + u32::from(post);
            log.through(&mut b, end);
            assert_eq!(
                b.fixed_play_time().raw_value(),
                raw + if post { 143_165_440 } else { 0 }
            );
            for &label in labels {
                expected.push((end, P7, label));
            }
            log.check(&expected);
        }
        log.through(&mut b, 191);
        log.check(&expected);
    }
}

#[test]
fn thirty_yields_and_one_second_waits_precede_clock_threshold() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let mut yields = 0;
    let l = log.clone();
    b.start_battle_coroutine(
        None,
        Routine::new(move |b| {
            if yields < 30 {
                yields += 1;
                return Step::Yield;
            }
            l.record(b, "30");
            Step::Done
        }),
    );
    for (wait, label) in [
        (wait_for_fixed_seconds(1.), "float"),
        (wait_for_fixed_seconds_fp(Fp::from(1)), "fp"),
        (
            wait_while_fixed(|b| b.fixed_play_time() < Fp::from(1)),
            "clock",
        ),
    ] {
        b.start_battle_coroutine(None, log.parent(wait, label));
    }
    log.through(&mut b, 30);
    assert_eq!(b.fixed_play_time().raw_value(), 4_294_963_200);
    log.through(&mut b, 31);
    assert_eq!(b.fixed_play_time().raw_value(), 4_438_128_640);
    log.check(&[
        (30, P7, "30"),
        (30, P7, "float"),
        (30, P7, "fp"),
        (31, P7, "clock"),
    ]);
}

#[test]
fn timed_predicates_poll_through_last_turn_but_not_at_start() {
    for fp in [false, true] {
        for (samples, end) in [
            (&[true, false][..], 2),
            (&[true, true, true], 3),
            (&[false], 1),
        ] {
            let mut b = BattleController::new(0);
            let log = Log::default();
            let l = log.clone();
            let mut iter = samples.iter();
            let poll = move |b: &mut BattleController| {
                l.record(b, "poll");
                *iter.next().unwrap()
            };
            let time = if end == 1 { 0. } else { 0.1 };
            let wait = if fp {
                wait_while_for_fixed_seconds_fp(poll, Fp::from_float(time))
            } else {
                wait_while_for_fixed_seconds(poll, time)
            };
            b.start_battle_coroutine(None, log.parent(wait, "done"));
            log.through(&mut b, 4);
            let mut expected: Vec<_> = (1..=end).map(|f| (f, P7, "poll")).collect();
            expected.push((end, P7, "done"));
            log.check(&expected);
        }
    }
}

#[test]
fn untimed_poll_observes_earlier_setter_only() {
    for setter_first in [true, false] {
        let mut b = BattleController::new(0);
        let log = Log::default();
        let flag = Arc::new(Mutex::new(true));
        for setter in [setter_first, !setter_first] {
            let l = log.clone();
            let flag = flag.clone();
            if setter {
                b.invoke_next_fixed_frame(None, move |b| {
                    l.record(b, "clear");
                    *flag.lock().unwrap() = false;
                });
            } else {
                let wait = wait_while_fixed(move |b| {
                    l.record(b, "poll");
                    *flag.lock().unwrap()
                });
                b.start_battle_coroutine(None, log.parent(wait, "done"));
            }
        }
        log.through(&mut b, 3);
        if setter_first {
            log.check(&[(1, P7, "clear"), (1, P7, "poll"), (1, P7, "done")]);
        } else {
            log.check(&[
                (1, P7, "poll"),
                (1, P7, "clear"),
                (2, P7, "poll"),
                (2, P7, "done"),
            ]);
        }
    }
}

#[test]
fn clone_preserves_partial_child_progress_and_isolates_stops_and_hosts() {
    fn contract<T: Clone + Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe>() {}
    contract::<BattleController>();
    let mut b = BattleController::new(0);
    let log = Log::default();
    let h = b.create_coroutine_host(true);
    b.start_battle_coroutine(None, log.parent(wait_for_fixed_seconds(1.), "child"));
    let id = b.invoke_async_fixed_seconds(None, log.callback("cancel"), 1.);
    b.invoke_async_fixed_seconds(Some(h), log.callback("host"), 1.);
    log.through(&mut b, 12);
    let mut fork = b.clone();
    assert!(fork.stop_battle_coroutine(id));
    fork.set_coroutine_host_active(h, false);
    log.through(&mut fork, 31);
    log.check(&[(30, P7, "child")]);
    assert_eq!(b.fixed_frame_cnt(), 12);
    log.through(&mut b, 31);
    log.check(&[
        (30, P7, "child"),
        (30, P7, "child"),
        (30, P7, "cancel"),
        (30, P7, "host"),
    ]);
}

#[test]
fn pending_batch_locks_against_each_fork() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let x = b.allocate(PlayerSide::Default, None);
    let l = log.clone();
    b.trig_or_queue_fixed_ptr_event(x, 0, 0, move |b, id| {
        assert_eq!(id, x);
        l.record(b, "ptr")
    });
    let mut fork = b.clone();
    b.recycle(x);
    log.through(&mut b, 1);
    log.check(&[]);
    log.through(&mut fork, 1);
    log.check(&[(1, P7, "ptr")]);
}

#[test]
fn clone_during_dispatch_drops_only_in_flight_batch() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let x = b.allocate(PlayerSide::Default, None);
    let saved = Arc::new(Mutex::new(None));
    let s = saved.clone();
    let l = log.clone();
    b.trig_or_queue_fixed_ptr_event(x, 0, 0, move |b, _| {
        l.record(b, "first");
        *s.lock().unwrap() = Some(b.clone());
    });
    let l = log.clone();
    b.trig_or_queue_fixed_ptr_event(x, 1, 0, move |b, _| l.record(b, "second"));
    b.invoke_next_fixed_frame(None, log.callback("other"));
    log.through(&mut b, 1);
    let mut fork = saved.lock().unwrap().take().unwrap();
    for (branch, label) in [(&mut fork, "fork"), (&mut b, "original")] {
        let l = log.clone();
        branch.trig_or_queue_fixed_ptr_event(x, 0, 0, move |b, _| l.record(b, label));
        log.through(branch, 3);
    }
    log.check(&[
        (1, P7, "first"),
        (1, P7, "second"),
        (1, P7, "other"),
        (2, P7, "other"),
        (2, P7, "fork"),
        (2, P7, "original"),
    ]);
}

#[test]
fn running_clone_slot_is_registered_but_inert_until_next_turn() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let saved = Arc::new(Mutex::new(None));
    let s = saved.clone();
    let l = log.clone();
    let mut turn = 0;
    let id = b.start_battle_coroutine(
        None,
        Routine::new(move |b| {
            turn += 1;
            match turn {
                1 => Step::Yield,
                2 => {
                    l.record(b, "clone");
                    *s.lock().unwrap() = Some(b.clone());
                    Step::Yield
                }
                _ => {
                    l.record(b, "original");
                    Step::Done
                }
            }
        }),
    );
    for label in ["B", "C"] {
        b.invoke_next_fixed_frame(None, log.callback(label));
    }
    log.through(&mut b, 1);
    let mut fork = saved.lock().unwrap().take().unwrap();
    assert!(fork.clone().stop_battle_coroutine(id));
    log.through(&mut fork, 2);
    assert!(!fork.stop_battle_coroutine(id));
    log.through(&mut fork, 3);
    log.check(&[
        (1, P7, "clone"),
        (1, P7, "B"),
        (1, P7, "C"),
        (2, P7, "B"),
        (2, P7, "C"),
    ]);
    log.through(&mut b, 2);
    log.check(&[
        (1, P7, "clone"),
        (1, P7, "B"),
        (1, P7, "C"),
        (2, P7, "B"),
        (2, P7, "C"),
        (2, P7, "original"),
    ]);
}
