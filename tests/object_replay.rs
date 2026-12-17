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
                    let id = battle.allocate(PlayerSide::Default, reuse);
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

fn replay(trace: &str, totals: &mut Totals) {
    let mut lines = trace.lines();
    let mut header = lines.next().unwrap().split_ascii_whitespace();
    let stage = header.next().unwrap();
    let [ticks, reset, preloads, final_counter]: [u32; 4] = header
        .map(|s| s.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let mut replay = Replay::default();
    let mut oracle = Oracle::default();
    for line in lines {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        match fields.as_slice() {
            [kind @ ("A" | "B" | "R"), f, p, i, uid, rest @ ..] => {
                let at = (f.parse().unwrap(), p.parse().unwrap(), i.parse().unwrap());
                let input = match (*kind, rest) {
                    ("A", [slot]) => Input::Allocate(slot.parse().unwrap()),
                    ("B", []) => Input::Born,
                    ("R", []) => Input::Recycle,
                    _ => panic!("invalid input: {line}"),
                };
                replay.inputs.push_back((at, uid.parse().unwrap(), input));
            }
            [kind, r, i, uid, rest @ ..] => {
                let i = i.parse().unwrap();
                let uid = uid.parse().unwrap();
                let change = match (*kind, rest) {
                    ("+", []) => Change::Insert(i, uid),
                    ("-", []) => Change::Remove(i, uid),
                    ("X", [flag @ ("0" | "1")]) => Change::Override(i, uid, *flag == "1"),
                    _ => panic!("invalid change: {line}"),
                };
                oracle.changes.push_back((r.parse().unwrap(), change));
            }
            _ => panic!("invalid fixture row: {line}"),
        }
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
    let mut battles = TRACE.split("\nH ");
    assert_eq!(battles.next(), Some("V 1"));
    let mut totals = Totals::default();
    for stage in ["main_01-07", "act46side_06", "act55side_01", "wk_fly_5"] {
        let battle = battles.next().expect("missing battle");
        assert_eq!(battle.split_ascii_whitespace().next(), Some(stage));
        replay(battle, &mut totals);
    }
    assert!(battles.next().is_none());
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
