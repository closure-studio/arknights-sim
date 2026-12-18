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

    fn queue(
        &self,
        b: &mut BattleController,
        x: InstanceId,
        secondary: u32,
        weight: u32,
        label: &'static str,
    ) {
        let log = self.clone();
        let uid = b.instance_uid(x);
        b.trig_or_queue_fixed_ptr_event(x, secondary, weight, move |b, id| {
            assert_eq!(id, x);
            assert_eq!(b.instance_uid(id), uid);
            log.record(b, label);
        });
    }

    fn batch(&self, b: &mut BattleController, events: &[(InstanceId, u32, u32, &'static str)]) {
        for &(x, s, w, label) in events {
            self.queue(b, x, s, w, label);
        }
        self.tick(b, |_, _| {});
    }
}

fn target(b: &mut BattleController) -> InstanceId {
    b.allocate(PlayerSide::Default, None)
}

#[test]
fn entity_mutation_is_inline_while_ptr_waits_for_next_snapshot() {
    fn produce(b: &mut BattleController, x: InstanceId, l: &Log) {
        l.record(b, "A");
        b.trig_or_queue_fixed_entity_event(x, |b, id| {
            assert_eq!(id, x);
            l.record(b, "I");
            b.born(id, |_, _| {});
        });
        l.record(b, "B");
        l.queue(b, x, 0, 0, "Q");
        l.record(b, "C");
    }
    for post in [false, true] {
        let mut b = BattleController::new(0);
        let log = Log::default();
        log.through(&mut b, 99);
        let a = target(&mut b);
        let later = target(&mut b);
        let x = target(&mut b);
        for id in [a, later] {
            b.born(id, |_, _| {});
        }
        if post {
            let l = log.clone();
            b.invoke_next_fixed_frame(None, move |b| produce(b, x, &l));
        }
        let p = if post { P7 } else { Some(ObjectFixedUpdate) };
        let mut expected = vec![(100, p, "A"), (100, p, "I"), (100, p, "B"), (100, p, "C")];
        let mut observed = false;
        log.tick(&mut b, |b, e| {
            if post {
                return;
            }
            if e == TickEvent::Tick(a) {
                produce(b, x, &log);
            }
            if e == TickEvent::Tick(later) {
                assert!(b.borned(x));
                log.check(&expected);
                observed = true;
            }
        });
        assert_eq!(observed, !post);
        log.through(&mut b, 102);
        expected.push((if post { 101 } else { 100 }, P7, "Q"));
        log.check(&expected);
    }
}

#[test]
fn recycled_entity_still_receives_immediate_callback() {
    let mut b = BattleController::new(0);
    let x = target(&mut b);
    b.recycle(x);
    let log = Log::default();
    b.trig_or_queue_fixed_entity_event(x, |b, id| {
        assert_eq!(x, id);
        assert_eq!(b.instance_uid(id), 0);
        log.record(b, "entity");
    });
    log.check(&[(0, None, "entity")]);
}

#[test]
fn s3_join_sorts_before_dispatch_but_s4_callback_append_is_cleared() {
    for earlier in [false, true] {
        let mut b = BattleController::with_global_counter(0, 289);
        let x = target(&mut b);
        assert_eq!(b.instance_uid(x), 290);
        let log = Log::default();
        log.through(&mut b, 179);
        let l = log.clone();
        let y = b.invoke_next_fixed_frame(None, move |b| {
            l.record(b, "Y");
            l.queue(b, x, if earlier { 0 } else { 2 }, 1, "E2");
        });
        assert_eq!(y.simulator_id(), 1);
        log.tick(&mut b, |b, e| {
            if e == TickEvent::Phase(PhysicsAndDialog) {
                log.record(b, "queue E1");
                let l = log.clone();
                b.trig_or_queue_fixed_ptr_event(x, 1, 1, move |b, id| {
                    assert_eq!(id, x);
                    l.record(b, "E1");
                    l.queue(b, x, 3, 1, "E4");
                });
                let l = log.clone();
                let z = b.invoke_next_fixed_frame(None, move |b| {
                    l.record(b, "Z");
                    l.queue(b, x, 4, 1, "E3");
                });
                assert_eq!(z.simulator_id(), 3);
            }
        });
        log.through(&mut b, 181);
        log.queue(&mut b, x, 0, 0, "later");
        assert_eq!(
            b.invoke_next_fixed_frame(None, log.callback("tail"))
                .simulator_id(),
            6
        );
        log.through(&mut b, 185);
        let [first, second] = if earlier { ["E2", "E1"] } else { ["E1", "E2"] };
        log.check(&[
            (180, Some(PhysicsAndDialog), "queue E1"),
            (180, P7, "Y"),
            (180, P7, first),
            (180, P7, second),
            (180, P7, "Z"),
            (181, P7, "E3"),
            (182, P7, "later"),
            (182, P7, "tail"),
        ]);
    }
}

#[test]
fn guide_order_then_descending_weights_and_new_equal_key_batch() {
    let mut b = BattleController::with_global_counter(0, 100);
    let log = Log::default();
    let x = target(&mut b);
    target(&mut b);
    let y = target(&mut b);
    assert_eq!([x, y].map(|id| b.instance_uid(id)), [101, 103]);
    log.batch(
        &mut b,
        &[
            (y, 5, 10, "A"),
            (x, 3, 10, "B"),
            (x, 2, 10, "C"),
            (x, 2, 50, "D"),
            (x, 2, 50, "E"),
        ],
    );
    log.batch(
        &mut b,
        &[(x, 2, 1000, "1000"), (x, 2, 0, "0"), (x, 2, 2000, "2000")],
    );
    log.batch(&mut b, &[(x, 2, 50, "E"), (x, 2, 50, "D"), (x, 2, 50, "C")]);
    log.check(&[
        (1, P7, "D"),
        (1, P7, "E"),
        (1, P7, "C"),
        (1, P7, "B"),
        (1, P7, "A"),
        (2, P7, "2000"),
        (2, P7, "1000"),
        (2, P7, "0"),
        (3, P7, "E"),
        (3, P7, "D"),
        (3, P7, "C"),
    ]);
}

#[test]
fn target_secondary_and_weight_compare_unsigned() {
    const L: u32 = 0x7fff_ffff;
    const H: u32 = 0x8000_0000;
    const M: u32 = u32::MAX;
    let mut b = BattleController::with_global_counter(0, L - 1);
    let log = Log::default();
    let low = target(&mut b);
    let high = target(&mut b);
    assert_eq!([low, high].map(|id| b.instance_uid(id)), [L, H]);
    log.batch(
        &mut b,
        &[
            (high, 0, M, "A"),
            (low, M, M, "B"),
            (low, 0, 0, "C"),
            (low, 0, H, "D"),
            (low, 0, M, "E"),
            (low, 0, M, "F"),
            (low, H, M, "G"),
            (low, 0, L, "J"),
        ],
    );
    log.check(&[
        (1, P7, "E"),
        (1, P7, "F"),
        (1, P7, "D"),
        (1, P7, "J"),
        (1, P7, "C"),
        (1, P7, "G"),
        (1, P7, "B"),
        (1, P7, "A"),
    ]);
}

#[test]
fn unregister_keeps_allocation_but_storage_reuse_invalidates_old_ptr() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let a = target(&mut b);
    log.queue(&mut b, a, 0, 0, "A");
    b.unregister_b_object(a);
    log.through(&mut b, 1);
    log.queue(&mut b, a, 0, 0, "old");
    b.recycle(a);
    let fresh = b.allocate(PlayerSide::Default, Some(a));
    assert_eq!(a, fresh);
    assert_eq!(b.instance_uid(fresh), 2);
    log.queue(&mut b, fresh, 0, 0, "B");
    log.through(&mut b, 3);
    log.check(&[(1, P7, "A"), (2, P7, "B")]);
}

#[test]
fn each_lock_sees_recycle_and_reuse_by_earlier_callback() {
    for reuse in [false, true] {
        let mut b = BattleController::new(0);
        let log = Log::default();
        let first = target(&mut b);
        let later = target(&mut b);
        log.queue(&mut b, later, 0, 0, "later");
        let l = log.clone();
        b.trig_or_queue_fixed_ptr_event(first, 0, 0, move |b, id| {
            assert_eq!(first, id);
            l.record(b, "first");
            b.recycle(later);
            if reuse {
                assert_eq!(b.allocate(PlayerSide::Default, Some(later)), later);
            }
        });
        log.through(&mut b, 2);
        log.check(&[(1, P7, "first")]);
    }
}

#[test]
fn uid_zero_still_reserves_dispatch_position() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let x = target(&mut b);
    b.recycle(x);
    assert_eq!(b.instance_uid(x), 0);
    log.queue(&mut b, x, 0, 0, "null");
    let middle = b.invoke_next_fixed_frame(None, log.callback("middle"));
    assert_eq!(middle.simulator_id(), 2);
    let y = target(&mut b);
    log.queue(&mut b, y, 0, 0, "valid");
    log.through(&mut b, 2);
    log.check(&[(1, P7, "valid"), (1, P7, "middle")]);
}

#[test]
fn all_stale_batch_clears_for_next_dispatch() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    for _ in 0..2 {
        let x = target(&mut b);
        log.queue(&mut b, x, 0, 0, "stale");
        b.recycle(x);
    }
    log.through(&mut b, 1);
    let x = target(&mut b);
    log.queue(&mut b, x, 0, 0, "valid");
    log.through(&mut b, 3);
    log.check(&[(2, P7, "valid")]);
}

#[test]
fn s6_recycle_between_registration_and_dispatch_suppresses_callback() {
    let mut b = BattleController::with_global_counter(0, 301);
    let log = Log::default();
    let x = target(&mut b);
    assert_eq!(b.instance_uid(x), 302);
    log.through(&mut b, 755);
    log.tick(&mut b, |b, e| {
        if e == TickEvent::Phase(ObjectFixedUpdate) {
            log.record(b, "finish");
            log.queue(b, x, 0, 0, "first");
            let l = log.clone();
            b.invoke_next_fixed_frame(None, move |b| {
                l.record(b, "queue second");
                l.queue(b, x, 0, 0, "second");
            });
        }
    });
    log.through(&mut b, 784);
    let l = log.clone();
    b.invoke_next_fixed_frame(None, move |b| {
        l.queue(b, x, 0, 0, "stale");
        b.recycle(x);
        l.record(b, "recycle");
    });
    log.through(&mut b, 788);
    log.check(&[
        (756, Some(ObjectFixedUpdate), "finish"),
        (756, P7, "first"),
        (756, P7, "queue second"),
        (757, P7, "second"),
        (785, P7, "recycle"),
    ]);
}

#[test]
fn ptr_callback_starts_synchronously_and_stops_cached_handler() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let x = target(&mut b);
    let victim = Arc::new(Mutex::new(CoroutineId::NULL));
    let v = victim.clone();
    let l = log.clone();
    b.trig_or_queue_fixed_ptr_event(x, 0, 0, move |b, _| {
        l.record(b, "enter");
        let child = l.clone();
        let mut first = true;
        let d = b.start_battle_coroutine(
            None,
            Routine::new(move |b| {
                if std::mem::take(&mut first) {
                    child.record(b, "D0");
                    return Step::Yield;
                }
                child.record(b, "D1");
                Step::Done
            }),
        );
        assert_eq!(d.simulator_id(), 3);
        assert!(b.stop_battle_coroutine(*v.lock().unwrap()));
        l.record(b, "exit");
    });
    *victim.lock().unwrap() = b.invoke_next_fixed_frame(None, log.callback("stopped"));
    log.through(&mut b, 3);
    log.check(&[
        (1, P7, "enter"),
        (1, P7, "D0"),
        (1, P7, "exit"),
        (2, P7, "D1"),
    ]);
}
