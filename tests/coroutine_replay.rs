use arknights_sim::engine::{
    BattleController, CoroutineHost, CoroutineId, InstanceId, Phase, PlayerSide, Routine, Step,
    TickEvent,
};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

const MANUAL: &str = include_str!("../docs/evidence/coroutines/manual.txt");
const RECYCLES: &str = include_str!("../docs/evidence/coroutines/recycles.txt");

type Token = &'static str;

fn number(s: &str) -> u32 {
    s.parse()
        .unwrap_or_else(|_| panic!("expected unsigned decimal field, got {s:?}"))
}

fn phase(p: Phase) -> u32 {
    match p {
        Phase::Clock => 1,
        Phase::ActivePlayers => 2,
        Phase::ObjectFixedUpdate => 3,
        Phase::BattleSystems => 4,
        Phase::PlayerOrReplayInput => 5,
        Phase::PhysicsAndDialog => 6,
        Phase::CoroutineSimulateTick => 7,
        Phase::GlobalBuffAndEnv => 8,
        Phase::ObjectLateFixedUpdate => 9,
    }
}

#[derive(Default)]
struct Trace {
    battle: u32,
    frame: u32,
    phase: u32,
    position: usize,
}

impl Trace {
    fn mismatch(&self, expected: impl std::fmt::Display, actual: impl std::fmt::Display) -> ! {
        let phase = if self.phase == 0 {
            "pre".into()
        } else {
            format!("P{}", self.phase)
        };
        panic!(
            "battle {}, frame {}, phase {phase}, position {}: expected {expected}, actual {actual}",
            self.battle, self.frame, self.position
        )
    }
}

#[derive(Default)]
struct Replay {
    at: Trace,
    hosts: HashMap<u32, CoroutineHost>,
    bindings: HashMap<u32, CoroutineHost>,
    targets: HashMap<u32, InstanceId>,
    ids: BTreeMap<u32, CoroutineId>,
    scripts: HashMap<u32, Vec<Token>>,
    unfinished: usize,
    external: HashMap<(u32, u32), Vec<Token>>,
    registrations: VecDeque<(String, [u32; 3])>,
    deliveries: VecDeque<(u32, String)>,
    effects: HashMap<String, Vec<Token>>,
    oracle: Vec<Arc<Vec<Token>>>,
    last_phase: u32,
    starting: bool,
    advances: usize,
    entities: usize,
    callbacks: usize,
    queued: usize,
    batches: usize,
}

type Shared = Arc<Mutex<Replay>>;

impl Replay {
    // Compare as entries arrive so an extra advance fails before running its effects.
    fn record(&mut self, actual: &str) {
        let expected = self.oracle[self.at.frame as usize]
            .get(self.at.position)
            .copied()
            .unwrap_or("<end>");
        if expected != actual {
            self.at.mismatch(expected, actual);
        }
        self.at.position += 1;
    }

    fn log(&mut self, c: &BattleController, actual: &str) {
        if c.fixed_frame_cnt() != self.at.frame {
            self.at.mismatch(self.at.frame, c.fixed_frame_cnt());
        }
        if self.last_phase != self.at.phase {
            self.record(&format!("P{}", self.at.phase));
            self.last_phase = self.at.phase;
        }
        self.record(actual);
    }

    fn targets(&mut self, c: &mut BattleController, uids: &[Token]) {
        let mut expected = c.global_counter();
        for next in uids.iter().map(|s| number(s)) {
            assert!(
                next > expected,
                "U must contain strictly increasing nonzero UIDs"
            );
            while expected < next {
                expected += 1;
                let id = c.allocate(PlayerSide::Default, None);
                assert_eq!(c.instance_uid(id), expected);
                if expected == next {
                    c.born(id, |_, _| {});
                    self.targets.insert(next, id);
                } else {
                    c.recycle(id);
                }
            }
        }
        let zero = c.allocate(PlayerSide::Default, None);
        c.recycle(zero);
        assert_eq!(c.instance_uid(zero), 0);
        self.targets.insert(0, zero);
    }

    fn batch(&mut self, dispatcher: Token, frame: u32, data: &[Token]) {
        let split = data.iter().position(|&x| x == "|").unwrap();
        let triple = |s: &str| -> [u32; 3] {
            s.split(':')
                .map(number)
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        };
        for (seq, input) in data[..split].iter().enumerate() {
            self.registrations
                .push_back((format!("Q{dispatcher}:{seq}"), triple(input)));
        }
        assert_eq!(data.len(), split * 2 + 1);
        // Native lock results are expectations only, never inputs to the callback.
        for result in &data[split + 1..] {
            let [seq, uid, locked] = triple(result);
            match locked {
                1 => self
                    .deliveries
                    .push_back((frame, format!("Q{dispatcher}:{seq}:{uid}"))),
                0 => assert_eq!(uid, 0),
                _ => panic!("E lock must be 0 or 1, got {locked}"),
            }
        }
        self.batches += 1;
    }

    fn expand(&mut self, repeats: usize, prefix: usize, suffix: usize, middle: &[Token]) {
        let prev = self.oracle.last().map_or(&[][..], |v| v.as_slice());
        assert!(
            repeats > 0 && prefix + suffix <= prev.len(),
            "O requires positive repeats and disjoint retained segments"
        );
        let next = [&prev[..prefix], middle, &prev[prev.len() - suffix..]].concat();
        self.oracle
            .extend(std::iter::repeat_n(Arc::new(next), repeats));
    }
}

fn routine(shared: Shared, id: u32) -> Routine {
    let mut code = shared
        .lock()
        .unwrap()
        .scripts
        .remove(&id)
        .unwrap()
        .into_iter();
    let mut yields = 0;
    Routine::new(move |c| {
        {
            let mut r = shared.lock().unwrap();
            let prefix = if r.starting { "+" } else { "" };
            r.log(c, &format!("{prefix}{id}"));
            r.advances += 1;
        }
        let step = loop {
            if yields > 0 {
                yields -= 1;
                break Step::Yield;
            }
            let Some(op) = code.next() else {
                shared
                    .lock()
                    .unwrap()
                    .at
                    .mismatch(format!("R{id} instruction"), "<exhausted>");
            };
            match op.as_bytes()[0] {
                b'Y' => {
                    yields = number(&op[1..]);
                    assert_ne!(yields, 0);
                }
                b'C' => break Step::Child(routine(shared.clone(), number(&op[1..]))),
                b'D' if op == "D" => break Step::Done,
                _ => execute(c, &shared, op),
            }
        };
        // A stopped or still-pending script can legitimately end on Yield or Child.
        if code.len() == 0 && yields == 0 {
            shared.lock().unwrap().unfinished -= 1;
        }
        step
    })
}

fn execute(c: &mut BattleController, shared: &Shared, op: Token) {
    let mut r = shared.lock().unwrap();
    let arg = &op[1..];
    match op.as_bytes()[0] {
        b'S' => {
            let id = number(arg);
            let host = r.bindings.remove(&id);
            let outer = std::mem::replace(&mut r.starting, true);
            drop(r);
            let got = c.start_battle_coroutine(host, routine(shared.clone(), id));
            let mut r = shared.lock().unwrap();
            r.starting = outer;
            if got.simulator_id() != u64::from(id) {
                r.at.mismatch(op, format!("S{}", got.simulator_id()));
            }
            assert!(r.ids.insert(id, got).is_none());
        }
        b'T' => {
            let (id, ok) = arg.split_once(':').unwrap();
            let handle = if id == "0" {
                CoroutineId::NULL
            } else {
                r.ids[&number(id)]
            };
            let stopped = c.stop_battle_coroutine(handle);
            if u32::from(stopped) != number(ok) {
                r.at.mismatch(op, format!("T{id}:{}", u32::from(stopped)));
            }
        }
        b'A' | b'L' => {
            let host = *r
                .hosts
                .entry(number(arg))
                .or_insert_with(|| c.create_coroutine_host(true));
            if op.starts_with('A') {
                c.stop_all_battle_coroutines(host);
            } else {
                c.set_coroutine_host_active(host, false);
            }
        }
        b'X' => c.recycle(r.targets[&number(arg)]),
        b'I' => {
            let target = r.targets[&number(arg)];
            c.trig_or_queue_fixed_entity_event(target, |c, id| {
                r.log(c, &format!("I{}", c.instance_uid(id)));
                r.entities += 1;
            });
        }
        b'Q' => {
            let (expected, [uid, secondary, weight]) = r.registrations.pop_front().unwrap();
            if op != expected {
                r.at.mismatch(expected, op);
            }
            let target = r.targets[&uid];
            r.queued += 1;
            drop(r);
            let shared = shared.clone();
            c.trig_or_queue_fixed_ptr_event(target, secondary, weight, move |c, id| {
                let mut r = shared.lock().unwrap();
                let actual = format!("{op}:{}", c.instance_uid(id));
                r.log(c, &actual);
                let (frame, expected) = r.deliveries.pop_front().unwrap();
                if frame != c.fixed_frame_cnt() || actual != expected {
                    r.at.mismatch(format!("F{frame} {expected}"), actual);
                }
                r.callbacks += 1;
                let effects = r.effects.remove(op);
                drop(r);
                if let Some(ops) = effects {
                    for effect in ops {
                        execute(c, &shared, effect);
                    }
                }
            });
        }
        _ => r.at.mismatch("S/T/A/L/X/I/Q", op),
    }
}

fn inject(c: &mut BattleController, shared: &Shared, p: u32) {
    let mut r = shared.lock().unwrap();
    r.at.phase = p;
    let ops = r.external.remove(&(c.fixed_frame_cnt(), p));
    drop(r);
    if let Some(ops) = ops {
        for op in ops {
            execute(c, shared, op);
        }
    }
}

#[test]
fn native_coroutine_manual_replay() {
    let mut lines = MANUAL.lines();
    assert_eq!(lines.next(), Some("V 1 manual"));
    for (battle, ticks, issued, counts, survivors) in [
        (0, 3978, 168, (10873, 0, 0, 0, 0), vec![]),
        (
            2,
            6358,
            700,
            (51253, 610, 152, 128, 148),
            vec![7, 13, 36, 602],
        ),
    ] {
        assert_eq!(
            lines.next().unwrap(),
            format!("B {battle} {ticks} {issued}")
        );
        let mut u = lines.next().unwrap().split_whitespace();
        assert_eq!(u.next(), Some("U"));
        let uids = u.collect::<Vec<_>>();
        let mut c =
            BattleController::with_global_counter(0, uids.first().map_or(0, |s| number(s) - 1));
        let mut r = Replay::default();
        r.at.battle = battle;
        r.targets(&mut c, &uids);
        let pending = loop {
            let line = lines.next().unwrap();
            let fields = line.split_whitespace().collect::<Vec<_>>();
            match fields.as_slice() {
                ["H", id, h] => {
                    let host = *r
                        .hosts
                        .entry(number(h))
                        .or_insert_with(|| c.create_coroutine_host(true));
                    assert!(r.bindings.insert(number(id), host).is_none());
                }
                ["P", f, p, ops @ ..] => {
                    let p = if *p == "pre" { 0 } else { number(p) };
                    assert!(r.external.insert((number(f), p), ops.to_vec()).is_none());
                }
                ["R", id, code @ ..] => {
                    assert!(r.scripts.insert(number(id), code.to_vec()).is_none())
                }
                ["E", id, f, _slot, data @ ..] => r.batch(id, number(f), data),
                ["K", id, seq, ops @ ..] => assert!(
                    r.effects
                        .insert(format!("Q{id}:{seq}"), ops.to_vec())
                        .is_none()
                ),
                ["O", n, a, z, mid @ ..] => r.expand(
                    number(n) as usize,
                    number(a) as usize,
                    number(z) as usize,
                    mid,
                ),
                ["F", ids @ ..] => break ids.iter().map(|s| number(s)).collect::<Vec<_>>(),
                _ => panic!("invalid manual record: {line}"),
            }
        };
        assert_eq!(pending, survivors);
        assert_eq!(r.oracle.len(), ticks as usize + 1);
        r.unfinished = r.scripts.len();
        let shared = Arc::new(Mutex::new(r));
        for frame in 0..=ticks {
            {
                let mut r = shared.lock().unwrap();
                r.at.frame = frame;
                r.at.position = 0;
                r.last_phase = if frame == 0 { 0 } else { 7 };
            }
            if frame == 0 {
                inject(&mut c, &shared, 0);
            } else {
                c.on_tick(|c, event| {
                    if let TickEvent::Phase(p) = event {
                        inject(c, &shared, phase(p));
                    }
                });
            }
            let mut r = shared.lock().unwrap();
            if let Some(&token) = r.oracle[frame as usize].get(r.at.position) {
                r.at.phase = token.strip_prefix('P').map_or(r.last_phase, number);
                r.at.mismatch(token, "<end>");
            }
        }
        let r = shared.lock().unwrap();
        assert_eq!(
            (r.advances, r.entities, r.queued, r.batches, r.callbacks),
            counts
        );
        assert_eq!(r.ids.len() + r.batches, issued);
        assert!(
            r.bindings.is_empty()
                && r.scripts.is_empty()
                && r.unfinished == 0
                && r.external.is_empty()
                && r.registrations.is_empty()
                && r.deliveries.is_empty()
                && r.effects.is_empty()
        );
        let mut probe = c.clone();
        let live: Vec<_> = r
            .ids
            .iter()
            .filter_map(|(&id, &handle)| probe.stop_battle_coroutine(handle).then_some(id))
            .collect();
        if live != pending {
            r.at.mismatch(format!("F {pending:?}"), format!("F {live:?}"));
        }
    }
    assert_eq!(lines.next(), None);
}

#[derive(Clone, Copy)]
struct Request {
    uid: u32,
    finish: u32,
    site: u32,
    resume: u32,
    recycle: u32,
}

struct Pool {
    at: Trace,
    host: CoroutineHost,
    requests: VecDeque<Request>,
    resumes: VecDeque<Request>,
    recycles: VecDeque<Request>,
    observed_empty: Option<u32>,
    delays: [usize; 2],
}

impl Pool {
    fn callback(&mut self, c: &BattleController, uid: u32, first: bool) {
        let (kind, queue) = if first {
            ("resume", &mut self.resumes)
        } else {
            ("recycle", &mut self.recycles)
        };
        let frame = c.fixed_frame_cnt();
        let Some(row) = queue.pop_front() else {
            self.at.mismatch("<end>", format!("{kind} {uid}"));
        };
        let due = if first { row.resume } else { row.recycle };
        if (uid, frame, self.at.phase) != (row.uid, due, 7) {
            self.at.mismatch(
                format!("{kind} {} F{due}/P7", row.uid),
                format!("{kind} {uid} F{frame}/P{}", self.at.phase),
            );
        }
        if !first {
            let offset = frame - row.finish;
            let index = u32::from(row.site == 7);
            if offset != 29 + index {
                self.at
                    .mismatch(format!("T+{}", 29 + index), format!("T+{offset}"));
            }
            self.delays[index as usize] += 1;
        }
        self.at.position += 1;
    }
}

fn request_at(c: &mut BattleController, pool: &Arc<Mutex<Pool>>, site: u32) {
    loop {
        let mut state = pool.lock().unwrap();
        let Some(&row) = state.requests.front() else {
            return;
        };
        if (row.finish, row.site) != (c.fixed_frame_cnt(), site) {
            return;
        }
        state.requests.pop_front();
        let host = Some(state.host);
        drop(state);
        let next = pool.clone();
        c.invoke_next_fixed_frame(host, move |c| {
            next.lock().unwrap().callback(c, row.uid, true)
        });
        let delayed = pool.clone();
        c.invoke_async_fixed_seconds(
            host,
            move |c| delayed.lock().unwrap().callback(c, row.uid, false),
            1.0,
        );
    }
}

#[test]
fn recycle_delay_replay() {
    let mut lines = RECYCLES.lines();
    assert_eq!(lines.next(), Some("V 1 recycles"));
    let mut battles: [VecDeque<Request>; 7] = Default::default();
    let mut delays = [0; 2];
    for line in lines {
        let [battle, uid, finish, site, resume, recycle]: [u32; 6] = line
            .split_whitespace()
            .map(number)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert!(
            matches!(site, 3 | 7),
            "creation phase must be 3 or 7: {line}"
        );
        battles[battle as usize].push_back(Request {
            uid,
            finish,
            site,
            resume,
            recycle,
        });
    }
    for (battle, requests) in battles.into_iter().enumerate() {
        let mut c = BattleController::new(0);
        let last = requests.back().unwrap().recycle;
        let pool = Arc::new(Mutex::new(Pool {
            at: Trace {
                battle: battle as u32,
                ..Trace::default()
            },
            host: c.create_coroutine_host(true),
            resumes: requests.clone(),
            recycles: requests.clone(),
            requests,
            observed_empty: None,
            delays: [0; 2],
        }));
        // Earlier than all delayed callbacks: the last recycle is only visible next tick.
        let waiter = pool.clone();
        c.start_battle_coroutine(
            None,
            Routine::new(move |c| {
                let mut state = waiter.lock().unwrap();
                if !state.recycles.is_empty() {
                    return Step::Yield;
                }
                state.observed_empty = Some(c.fixed_frame_cnt());
                Step::Done
            }),
        );
        let driver = pool.clone();
        c.start_battle_coroutine(
            None,
            Routine::new(move |c| {
                if c.fixed_frame_cnt() != 0 {
                    request_at(c, &driver, 7);
                }
                Step::Yield
            }),
        );
        for frame in 1..=last + 1 {
            c.on_tick(|c, event| {
                let TickEvent::Phase(p) = event else { return };
                let mut state = pool.lock().unwrap();
                state.at.frame = frame;
                state.at.phase = phase(p);
                if p == Phase::Clock {
                    state.at.position = 0;
                }
                drop(state);
                if p == Phase::ObjectFixedUpdate {
                    request_at(c, &pool, 3);
                }
            });
            let mut state = pool.lock().unwrap();
            for (kind, due) in [
                (
                    "request",
                    state.requests.front().map(|r| (r.uid, r.finish, r.site)),
                ),
                (
                    "resume",
                    state.resumes.front().map(|r| (r.uid, r.resume, 7)),
                ),
                (
                    "recycle",
                    state.recycles.front().map(|r| (r.uid, r.recycle, 7)),
                ),
            ] {
                if let Some((uid, expected, p)) = due {
                    if expected <= frame {
                        state.at.phase = p;
                        state.at.mismatch(format!("{kind} {uid}"), "<end>");
                    }
                }
            }
        }
        let state = pool.lock().unwrap();
        assert!(state.requests.is_empty() && state.resumes.is_empty() && state.recycles.is_empty());
        delays[0] += state.delays[0];
        delays[1] += state.delays[1];
        if state.observed_empty != Some(last + 1) {
            state.at.mismatch(
                format!("early waiter F{}", last + 1),
                format!("{:?}", state.observed_empty),
            );
        }
    }
    assert_eq!(delays, [410, 41]);
}
