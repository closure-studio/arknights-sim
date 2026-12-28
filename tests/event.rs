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
}

fn target(b: &mut BattleController) -> InstanceId {
    b.allocate(PlayerSide::Default, None, "BObject")
}

#[test]
fn entity_mutation_is_inline() {
    fn produce(b: &mut BattleController, x: InstanceId, l: &Log) {
        l.record(b, "A");
        b.trig_or_queue_fixed_entity_event(x, |b, id| {
            assert_eq!(id, x);
            l.record(b, "I");
            b.born(id, |_, _| {});
        });
        l.record(b, "B");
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
        let expected = [(100, p, "A"), (100, p, "I"), (100, p, "B")];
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

/// Queues an event that logs its label.
fn queue(
    b: &mut BattleController,
    log: &Log,
    target: ObjectPtr,
    (second, weight): (u32, u32),
    label: &'static str,
) {
    let log = log.clone();
    b.queue_fixed_ptr_event(target, second, weight, move |b, _| log.record(b, label));
}

#[test]
fn a_batch_of_triggers_is_sorted_by_four_keys_and_skips_a_stale_target() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let ids = [(); 3].map(|()| target(&mut b));
    let [first, stale, last] = ids.map(|id| ObjectPtr::new(&b, id));
    queue(&mut b, &log, last, (0, 9), "last");
    queue(&mut b, &log, first, (2, 9), "second 2");
    queue(&mut b, &log, first, (1, 3), "weight 3");
    queue(&mut b, &log, stale, (0, 0), "stale");
    queue(&mut b, &log, first, (1, 5), "weight 5, earlier");
    queue(&mut b, &log, first, (1, 5), "weight 5, later");
    b.recycle(ids[1]);
    log.through(&mut b, 2);
    log.check(&[
        (1, P7, "weight 5, earlier"),
        (1, P7, "weight 5, later"),
        (1, P7, "weight 3"),
        (1, P7, "second 2"),
        (1, P7, "last"),
    ]);
}

#[test]
fn a_batch_comes_at_the_place_where_its_first_event_registered_it() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let x = target(&mut b);
    let x = ObjectPtr::new(&b, x);
    let later = |b: &mut BattleController, label| {
        let log = log.clone();
        b.invoke_next_fixed_frame(None, move |b| log.record(b, label));
    };
    log.tick(&mut b, |b, e| match e {
        TickEvent::Phase(PhysicsAndDialog) => {
            later(b, "before");
            queue(b, &log, x, (1, 0), "1");
            later(b, "after");
            queue(b, &log, x, (0, 0), "0");
        }
        // After the snapshot of the coroutines.
        TickEvent::Phase(GlobalBuffAndEnv) => queue(b, &log, x, (0, 0), "next"),
        _ => {}
    });
    log.through(&mut b, 3);
    log.check(&[
        (1, P7, "before"),
        (1, P7, "0"),
        (1, P7, "1"),
        (1, P7, "after"),
        (2, P7, "next"),
    ]);
}

#[test]
fn what_a_batch_adds_to_itself_is_dropped_and_a_clone_of_it_goes_on() {
    let mut b = BattleController::new(0);
    let log = Log::default();
    let x = target(&mut b);
    let x = ObjectPtr::new(&b, x);
    let inside = Arc::new(Mutex::new(None));
    let (l, clone) = (log.clone(), inside.clone());
    b.queue_fixed_ptr_event(x, 0, 0, move |b, _| {
        l.record(b, "deals");
        queue(b, &l, x, (0, 0), "dropped");
        *clone.lock().unwrap() = Some(b.clone());
    });
    log.through(&mut b, 2);
    let clone = inside.lock().unwrap().take().unwrap();
    assert_eq!(clone.fixed_frame_cnt(), 1);
    for mut b in [b, clone] {
        log.entries.lock().unwrap().clear();
        log.tick(&mut b, |_, _| {});
        let frame = b.fixed_frame_cnt();
        queue(&mut b, &log, x, (0, 0), "again");
        log.through(&mut b, frame + 2);
        log.check(&[(frame + 1, P7, "again")]);
    }
}
