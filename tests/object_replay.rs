use arknights_sim::engine::{BattleController, InstanceId, Phase, PlayerSide, TickEvent};
use std::collections::{HashMap, VecDeque};

const TRACE: &str = include_str!("../docs/evidence/objects/fast.txt");
const PHASES: [Phase; 9] = [
    Phase::Clock,
    Phase::ActivePlayers,
    Phase::ObjectFixedUpdate,
    Phase::BattleSystems,
    Phase::PlayerOrReplayInput,
    Phase::PhysicsAndDialog,
    Phase::CoroutineSimulateTick,
    Phase::GlobalBuffAndEnv,
    Phase::ObjectLateFixedUpdate,
];

#[derive(Debug, Default, PartialEq)]
struct Totals {
    battles: usize,
    frames: usize,
    rounds: [usize; 2],
    calls: [usize; 2],
    allocations: usize,
    births: usize,
    recycles: usize,
    preloads: u32,
    empty_main: usize,
    changed: usize,
}

enum Input {
    Allocate(usize),
    Born,
    Recycle,
}

type Position = (u32, usize, i32);

#[derive(Default)]
struct Replay {
    inputs: VecDeque<(Position, u32, Input)>,
    slots: Vec<InstanceId>,
    // Keep old UID bindings: a pending receiver survives recycle and reuse.
    instances: HashMap<u32, InstanceId>,
}

impl Replay {
    fn apply(
        &mut self,
        battle: &mut BattleController,
        at: Position,
        stage: &str,
        totals: &mut Totals,
    ) {
        while self.inputs.front().is_some_and(|e| e.0 == at) {
            let (_, uid, input) = self.inputs.pop_front().unwrap();
            match input {
                Input::Allocate(slot) => {
                    let reuse = self.slots.get(slot).copied();
                    let id = battle.allocate(PlayerSide::Default, reuse, "BObject");
                    if let Some(old) = reuse {
                        assert_eq!(id, old, "{stage} (frame, phase, index) {at:?} uid {uid}");
                    } else {
                        assert_eq!(slot, self.slots.len());
                        self.slots.push(id);
                    }
                    assert_eq!(
                        battle.instance_uid(id),
                        uid,
                        "{stage} (frame, phase, index) {at:?} {id:?}"
                    );
                    assert!(self.instances.insert(uid, id).is_none());
                    totals.allocations += 1;
                }
                Input::Born => {
                    battle.born(self.instances[&uid], |_, _| {});
                    totals.births += 1;
                }
                Input::Recycle => {
                    battle.recycle(self.instances[&uid]);
                    totals.recycles += 1;
                }
            }
        }
    }
}

enum Change {
    Insert(usize, u32),
    Remove(usize, u32),
    Override(usize, u32, bool),
}

#[derive(Default)]
struct Oracle {
    changes: VecDeque<(u32, Change)>,
    snapshot: Vec<u32>,
    dispatch: Vec<(u32, bool)>,
}

impl Oracle {
    fn build(&mut self, stage: &str, frame: u32, phase: usize) {
        let round = 2 * (frame - 1) + u32::from(phase == 9);
        while self
            .changes
            .front()
            .is_some_and(|(r, c)| *r == round && !matches!(c, Change::Override(..)))
        {
            match self.changes.pop_front().unwrap().1 {
                Change::Insert(i, uid) => self.snapshot.insert(i, uid),
                Change::Remove(i, uid) => assert_eq!(self.snapshot.remove(i), uid),
                Change::Override(..) => unreachable!(),
            }
        }
        self.dispatch.clear();
        self.dispatch
            .extend(self.snapshot.iter().map(|&uid| (uid, true)));
        while self.changes.front().is_some_and(|(r, _)| *r == round) {
            let Change::Override(i, uid, borned) = self.changes.pop_front().unwrap().1 else {
                panic!("delta after override")
            };
            assert_eq!(
                self.dispatch[i].0, self.snapshot[i],
                "{stage} round {round} position {i}: duplicate X, expected at most one override"
            );
            assert_ne!(self.snapshot[i], uid);
            self.dispatch[i] = (uid, borned);
        }
        match (stage, frame, phase) {
            ("act46side_06", 3123, 3) => {
                assert_eq!(
                    self.snapshot,
                    [
                        294, 295, 296, 297, 301, 302, 334, 349, 392, 393, 394, 412, 415, 442, 456,
                        457, 458, 459, 460, 461, 462
                    ]
                );
                assert_eq!(
                    self.dispatch,
                    [
                        294, 295, 296, 297, 301, 302, 334, 349, 0, 0, 0, 412, 415, 0, 456, 457,
                        458, 0, 0, 0, 0
                    ]
                    .map(|uid| (uid, true))
                );
            }
            ("act46side_06", 3123, 9) => {
                let late = [
                    294, 295, 296, 297, 301, 302, 334, 349, 412, 415, 456, 457, 458,
                ];
                assert_eq!(self.snapshot, late);
                assert_eq!(self.dispatch, late.map(|uid| (uid, true)));
            }
            ("wk_fly_5", 1, 3) => assert!(self.snapshot.is_empty()),
            ("wk_fly_5", 1, 9) | ("wk_fly_5", 2, 3) => {
                assert_eq!(self.snapshot, [986]);
                assert_eq!(self.dispatch, [(986, true)]);
            }
            _ => {}
        }
    }
}

fn number<T: std::str::FromStr<Err = std::num::ParseIntError>>(
    line: usize,
    stage: &str,
    field: &str,
    value: &str,
) -> T {
    value.parse().unwrap_or_else(|err| {
        panic!(
            "fixture line {line} {stage}: {field} {value:?}: {err}; expected decimal {}",
            std::any::type_name::<T>()
        )
    })
}

fn parse_header((n, header): (usize, &str), stage: &str) -> (u32, u32, u32, u32) {
    let fields: Vec<_> = header.split_ascii_whitespace().collect();
    let ["H", name, ticks, reset, preloads, final_counter] = fields.as_slice() else {
        panic!(
            "fixture line {n} {stage}: invalid header fields {header:?}; expected H {stage} ticks reset preloads final_counter (5 fields after H)"
        );
    };
    assert_eq!(
        *name, stage,
        "fixture line {n}: invalid stage {name}, expected {stage}"
    );
    let ticks = number::<u32>(n, stage, "ticks", ticks);
    let reset = number::<u32>(n, stage, "reset", reset);
    let preloads = number(n, stage, "preloads", preloads);
    let final_counter = number::<u32>(n, stage, "final_counter", final_counter);
    (ticks, reset, preloads, final_counter)
}

fn replay<'a>(
    lines: &mut std::iter::Peekable<impl Iterator<Item = (usize, &'a str)>>,
    stage: &str,
    next_stage: Option<&str>,
    totals: &mut Totals,
) {
    let header = lines
        .next()
        .unwrap_or_else(|| (TRACE.lines().count() + 1, ""));
    let (ticks, reset, preloads, final_counter) = parse_header(header, stage);
    let mut replay = Replay::default();
    let mut oracle = Oracle::default();
    while let Some((n, line)) =
        lines.next_if(|(_, line)| line.split_ascii_whitespace().next() != Some("H"))
    {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        let input = |f, p, i, uid, action| {
            let at = (
                number(n, stage, "frame", f),
                number(n, stage, "phase", p),
                number(n, stage, "index", i),
            );
            (at, number(n, stage, "uid", uid), action)
        };
        let mut change = |r, i, uid, make: fn(usize, u32) -> Change| {
            let round = number(n, stage, "round", r);
            let i = number(n, stage, "position", i);
            let uid = number(n, stage, "uid", uid);
            oracle.changes.push_back((round, make(i, uid)));
        };
        match fields.as_slice() {
            ["A", f, p, i, uid, slot] => {
                let slot = number(n, stage, "slot", slot);
                replay
                    .inputs
                    .push_back(input(f, p, i, uid, Input::Allocate(slot)));
            }
            ["B", f, p, i, uid] => replay.inputs.push_back(input(f, p, i, uid, Input::Born)),
            ["R", f, p, i, uid] => replay.inputs.push_back(input(f, p, i, uid, Input::Recycle)),
            ["+", r, i, uid] => change(r, i, uid, Change::Insert),
            ["-", r, i, uid] => change(r, i, uid, Change::Remove),
            ["X", r, i, uid, "0"] => change(r, i, uid, |i, uid| Change::Override(i, uid, false)),
            ["X", r, i, uid, "1"] => change(r, i, uid, |i, uid| Change::Override(i, uid, true)),
            ["X", _, _, _, flag] => {
                panic!("fixture line {n} {stage}: invalid borned {flag:?}; expected 0 or 1")
            }
            _ => panic!(
                "fixture line {n} {stage}: invalid kind or field count {line:?}; expected A frame phase index uid slot, B/R frame phase index uid, +/- round position uid, or X round position uid borned"
            ),
        }
    }
    if let Some(&(n, line)) = lines.peek() {
        let Some(next) = next_stage else {
            panic!("fixture line {n}: unexpected header {line:?}, expected EOF after {stage}");
        };
        parse_header((n, line), next);
    }

    let mut battle = BattleController::with_global_counter(0, reset.wrapping_add(preloads));
    replay.apply(&mut battle, (0, 0, -1), stage, totals);
    totals.battles += 1;
    totals.preloads += preloads;
    for frame in 1..=ticks {
        let mut phase = 0;
        let mut index = 0;
        battle.on_tick(|battle, event| {
            let actual = match event {
                TickEvent::Phase(_) => None,
                TickEvent::Tick(id) | TickEvent::LateTick(id) => Some((battle.instance_uid(id), battle.borned(id))),
            };
            let expected = if matches!(phase, 3 | 9) && index < oracle.snapshot.len() {
                let uid = oracle.snapshot[index];
                let id = replay.instances[&uid];
                let call = if phase == 3 { TickEvent::Tick(id) } else { TickEvent::LateTick(id) };
                Some((call, Some(oracle.dispatch[index])))
            } else {
                PHASES.get(phase).map(|&p| (TickEvent::Phase(p), None))
            };
            assert_eq!(
                (battle.fixed_frame_cnt(), Some((event, actual))),
                (frame, expected),
                "{stage} frame {frame} phase {phase} index {index}: frame, instance, (uid, borned); left actual/right expected"
            );
            let at = if actual.is_none() {
                phase += 1;
                index = 0;
                if matches!(phase, 3 | 9) {
                    oracle.build(stage, frame, phase);
                    totals.rounds[usize::from(phase == 9)] += 1;
                    totals.empty_main += usize::from(phase == 3 && oracle.snapshot.is_empty());
                }
                -1
            } else {
                totals.calls[usize::from(phase == 9)] += 1;
                totals.changed += usize::from(oracle.snapshot[index] != oracle.dispatch[index].0);
                index += 1;
                index as i32 - 1
            };
            replay.apply(battle, (frame, phase, at), stage, totals);
        });
        assert_eq!(phase, 9, "{stage} frame {frame}: missing phase");
        if let Some(&uid) = oracle.snapshot.get(index) {
            panic!(
                "{stage} frame {frame} phase 9 index {index}: expected LateTick({:?}) (uid, borned) {:?}, actual end of frame",
                replay.instances[&uid], oracle.dispatch[index]
            );
        }
        totals.frames += 1;
    }
    assert!(
        replay.inputs.is_empty() && oracle.changes.is_empty(),
        "{stage}: unconsumed fixture rows"
    );
    assert_eq!(battle.global_counter(), final_counter, "{stage}");
}

#[test]
fn native_object_replay() {
    let mut lines = (1..).zip(TRACE.lines()).peekable();
    assert_eq!(
        lines.next(),
        Some((1, "V 1")),
        "fixture line 1: invalid version, expected V 1"
    );
    let mut totals = Totals::default();
    let mut stages = ["main_01-07", "act46side_06", "act55side_01", "wk_fly_5"]
        .into_iter()
        .peekable();
    while let Some(stage) = stages.next() {
        replay(&mut lines, stage, stages.peek().copied(), &mut totals);
    }
    assert_eq!(
        totals,
        Totals {
            battles: 4,
            frames: 19948,
            rounds: [19948, 19948],
            calls: [259836, 259859],
            allocations: 1135,
            births: 1134,
            recycles: 1097,
            preloads: 120,
            empty_main: 1,
            changed: 8,
        }
    );
    assert_eq!(totals.calls.iter().sum::<usize>(), 519695);
}
