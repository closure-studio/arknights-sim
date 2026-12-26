use std::collections::{HashMap, hash_map::Entry};
use std::mem;
use std::panic::{RefUnwindSafe, UnwindSafe};

use super::{BattleController, Fp};

/// CoroutineId.simulatorId (RVA 0x26FA8BC) identifies a start, not necessarily a live handler.
/// Use it only in the issuing controller and clones that inherited that start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CoroutineId(u64);

impl CoroutineId {
    /// CoroutineId.NULL (RVA 0x26FA918).
    pub const NULL: Self = Self(0);

    pub fn simulator_id(self) -> u64 {
        self.0
    }
}

/// RuntimeHandler.fakeHost (RVA 0x26FB0D8) is valid only in the issuing controller and clones that inherited the same host allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CoroutineHost(usize);

pub(super) trait Stored: Send + Sync + UnwindSafe + RefUnwindSafe + 'static {}
impl<T: Send + Sync + UnwindSafe + RefUnwindSafe + 'static> Stored for T {}

trait Advance: FnMut(&mut BattleController) -> Step + Stored {
    fn clone_box(&self) -> Box<dyn Advance>;
}

impl<F: FnMut(&mut BattleController) -> Step + Clone + Stored> Advance for F {
    fn clone_box(&self) -> Box<dyn Advance> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn Advance> {
    fn clone(&self) -> Self {
        (**self).clone_box()
    }
}

/// One iterator and its suspended local state, cloned by value.
#[derive(Clone)]
pub struct Routine(Box<dyn Advance>);

impl Routine {
    pub fn new(
        advance: impl FnMut(&mut BattleController) -> Step
        + Clone
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
    ) -> Self {
        Self(Box::new(advance))
    }
}

/// RuntimeHandler.MoveNext (RVA 0x26FAACC) distinguishes suspension, immediate descent and completion.
pub enum Step {
    Yield,
    Child(Routine),
    Done,
}

#[derive(Clone)]
struct RoutineFrame {
    routine: Routine,
    first_touch: bool,
}

impl RoutineFrame {
    fn new(routine: Routine) -> Self {
        Self {
            routine,
            first_touch: true,
        }
    }
}

#[derive(Clone)]
struct RuntimeHandler {
    host: Option<CoroutineHost>,
    routines: Vec<RoutineFrame>,
}

impl RuntimeHandler {
    /// RuntimeHandler.IsFinished (RVA 0x26FB530) checks activity only at handler entry.
    fn is_finished(&self, battle: &BattleController) -> bool {
        self.routines.is_empty()
            || self
                .host
                .is_some_and(|host| !battle.coroutine_host_active(host))
    }

    /// RuntimeHandler.MoveNext (RVA 0x26FAACC) defers the parent only on first-touch completion.
    fn move_next(
        &mut self,
        battle: &mut BattleController,
        registered: Option<CoroutineId>,
    ) -> bool {
        if self.is_finished(battle) {
            return false;
        }

        let mut cancelled = false;
        while let Some(mut frame) = self.routines.pop() {
            let step = (frame.routine.0)(battle);
            if !cancelled
                && registered
                    .is_some_and(|id| !battle.coroutine_simulator.handlers.contains_key(&id))
            {
                // Stop clears existing ancestors once, not children yielded by the popped iterator.
                self.routines.clear();
                cancelled = true;
            }
            match step {
                Step::Done if frame.first_touch => break,
                Step::Done => continue,
                Step::Yield => {
                    frame.first_touch = false;
                    self.routines.push(frame);
                    break;
                }
                Step::Child(child) => {
                    frame.first_touch = false;
                    self.routines.push(frame);
                    self.routines.push(RoutineFrame::new(child));
                }
            }
        }
        !cancelled && !self.routines.is_empty()
    }
}

#[derive(Clone, Default)]
pub(super) struct CoroutineSimulator {
    uid_counter: u64,
    /// Whether each is on below the object that it belongs to, and whether that one is.
    host_active: Vec<[bool; 2]>,
    pending: Vec<CoroutineId>,
    handlers: HashMap<CoroutineId, RuntimeHandler>,
    cached: Vec<CoroutineId>,
}

impl CoroutineSimulator {
    fn remove(&mut self, id: CoroutineId) -> bool {
        if self.handlers.remove(&id).is_none() {
            return false;
        }
        let index = self.pending.iter().position(|&other| other == id).unwrap();
        self.pending.remove(index);
        true
    }
}

impl BattleController {
    /// GameObject.activeInHierarchy (RVA 0x26FB5C8) is independent of allocation identity.
    pub fn create_coroutine_host(&mut self, active_in_hierarchy: bool) -> CoroutineHost {
        let hosts = &mut self.coroutine_simulator.host_active;
        let host = CoroutineHost(hosts.len());
        hosts.push([active_in_hierarchy, true]);
        host
    }

    #[cfg(test)]
    pub(crate) fn host_running(&self, host: CoroutineHost) -> bool {
        self.coroutine_simulator
            .handlers
            .values()
            .any(|h| h.host == Some(host))
    }

    pub(crate) fn coroutine_host_active(&self, host: CoroutineHost) -> bool {
        self.coroutine_simulator.host_active[host.0] == [true, true]
    }

    pub fn set_coroutine_host_active(&mut self, host: CoroutineHost, active_in_hierarchy: bool) {
        self.coroutine_simulator.host_active[host.0][0] = active_in_hierarchy;
    }

    /// The same for the whole object that it belongs to.
    pub(crate) fn set_coroutine_owner_active(&mut self, host: CoroutineHost, active: bool) {
        self.coroutine_simulator.host_active[host.0][1] = active;
    }

    /// CoroutineSimulator.StartCoroutine (RVA 0x26FAECC) registers after synchronous work. None denotes the global host.
    pub fn start_battle_coroutine(
        &mut self,
        host: Option<CoroutineHost>,
        routine: Routine,
    ) -> CoroutineId {
        let counter = &mut self.coroutine_simulator.uid_counter;
        *counter = counter.wrapping_add(1);
        let id = CoroutineId(*counter);
        let mut handler = RuntimeHandler {
            host,
            routines: vec![RoutineFrame::new(routine)],
        };
        if handler.move_next(self, None) {
            let simulator = &mut self.coroutine_simulator;
            let Entry::Vacant(slot) = simulator.handlers.entry(id) else {
                panic!("coroutine ID must be unique among live handlers, got {id:?}");
            };
            simulator.pending.push(id);
            slot.insert(handler);
        }
        id
    }

    /// CoroutineSimulator.StopCoroutine (RVA 0x26FB16C). An ID issued on another fork can stop unrelated work, including the fixed-event dispatcher.
    pub fn stop_battle_coroutine(&mut self, id: CoroutineId) -> bool {
        id != CoroutineId::NULL && self.coroutine_simulator.remove(id)
    }

    /// CoroutineSimulator.StopAllCoroutines (RVA 0x26FB274).
    pub fn stop_all_battle_coroutines(&mut self, host: CoroutineHost) {
        let simulator = &mut self.coroutine_simulator;
        for index in (0..simulator.pending.len()).rev() {
            let id = simulator.pending[index];
            if simulator.handlers[&id].host == Some(host) {
                simulator.pending.remove(index);
                simulator.handlers.remove(&id);
            }
        }
    }

    /// AsyncUtil.InvokeNextFixedFrame (RVA 0x784FAEC) resumes at the next eligible snapshot.
    pub fn invoke_next_fixed_frame(
        &mut self,
        host: Option<CoroutineHost>,
        callback: impl FnOnce(&mut BattleController)
        + Clone
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
    ) -> CoroutineId {
        self.start_battle_coroutine(host, invoke_after(None, callback))
    }

    /// AsyncUtil.InvokeAsyncFixedSeconds (RVA 0x784F628) yields a float wait as a child.
    pub fn invoke_async_fixed_seconds(
        &mut self,
        host: Option<CoroutineHost>,
        callback: impl FnOnce(&mut BattleController)
        + Clone
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
        delay: f32,
    ) -> CoroutineId {
        self.start_battle_coroutine(host, invoke_after(Some(delay), callback))
    }

    /// CoroutineSimulator.SimulateTick (RVA 0x26FA970) snapshots registration order, not creation order.
    pub(super) fn simulate_tick(&mut self) {
        let simulator = &mut self.coroutine_simulator;
        simulator.cached.clone_from(&simulator.pending);
        for index in 0..simulator.cached.len() {
            let simulator = &mut self.coroutine_simulator;
            let id = simulator.cached[index];
            let Some(slot) = simulator.handlers.get_mut(&id) else {
                // A stopped cached handler has no iterator work.
                continue;
            };
            // Leave membership visible to stop operations and the empty stack visible to clones.
            let mut handler = RuntimeHandler {
                host: slot.host,
                routines: mem::take(&mut slot.routines),
            };
            if handler.move_next(self, Some(id)) {
                *self.coroutine_simulator.handlers.get_mut(&id).unwrap() = handler;
            } else {
                self.coroutine_simulator.remove(id);
            }
        }
    }
}

fn invoke_after(
    delay: Option<f32>,
    callback: impl FnOnce(&mut BattleController) + Clone + Stored,
) -> Routine {
    let mut first = true;
    let mut callback = Some(callback);
    Routine::new(move |battle| {
        if mem::take(&mut first) {
            return match delay {
                None => Step::Yield,
                Some(time) => Step::Child(wait_for_fixed_seconds(time)),
            };
        }
        callback.take().unwrap()(battle);
        Step::Done
    })
}

/// AsyncUtil.WaitForFixedSeconds(float) (RVA 0x26F9884).
pub fn wait_for_fixed_seconds(time: f32) -> Routine {
    wait_while_for_fixed_seconds(|_| true, time)
}

/// AsyncUtil.WaitForFixedSeconds(FP) (RVA 0x26FA220).
pub fn wait_for_fixed_seconds_fp(time: Fp) -> Routine {
    wait_while_for_fixed_seconds_fp(|_| true, time)
}

/// AsyncUtil.WaitWhileForFixedSeconds(float) (RVA 0x26F9A8C).
pub fn wait_while_for_fixed_seconds(
    predicate: impl FnMut(&mut BattleController) -> bool
    + Clone
    + Send
    + Sync
    + UnwindSafe
    + RefUnwindSafe
    + 'static,
    time: f32,
) -> Routine {
    timed_wait(predicate, move |delta| resumes(time, delta))
}

/// AsyncUtil.WaitWhileForFixedSeconds(FP) (RVA 0x26FA3EC).
pub fn wait_while_for_fixed_seconds_fp(
    predicate: impl FnMut(&mut BattleController) -> bool
    + Clone
    + Send
    + Sync
    + UnwindSafe
    + RefUnwindSafe
    + 'static,
    time: Fp,
) -> Routine {
    timed_wait(predicate, move |delta| {
        let count = (time / Fp::from_float(delta)).round().as_int();
        count.max(1)
    })
}

fn timed_wait(
    mut predicate: impl FnMut(&mut BattleController) -> bool + Clone + Stored,
    count: impl Fn(f32) -> i32 + Clone + Stored,
) -> Routine {
    let mut remaining = None;
    Routine::new(move |battle| {
        let Some(n) = &mut remaining else {
            remaining = Some(count(battle.delta_play_time()));
            return Step::Yield;
        };
        if !predicate(battle) {
            return Step::Done;
        }
        *n -= 1;
        if *n == 0 { Step::Done } else { Step::Yield }
    })
}

/// AsyncUtil.WaitForConditionalFixedSeconds (RVA 0x26F9EDC): counts only the resumes at which the
/// `condition` holds. Any other neither counts nor ends the wait, unlike [`wait_while_for_fixed_seconds`].
pub fn wait_for_conditional_fixed_seconds(
    time: f32,
    mut condition: impl FnMut(&mut BattleController) -> bool
    + Clone
    + Send
    + Sync
    + UnwindSafe
    + RefUnwindSafe
    + 'static,
) -> Routine {
    let mut remaining = None;
    Routine::new(move |battle| {
        let Some(n) = &mut remaining else {
            remaining = Some(resumes(time, battle.delta_play_time()));
            return Step::Yield;
        };
        *n -= i32::from(condition(battle));
        if *n == 0 { Step::Done } else { Step::Yield }
    })
}

/// How often a float wait of `time` resumes, whatever the step becomes later (26F9928-26F99E8).
fn resumes(time: f32, delta: f32) -> i32 {
    crate::math::round_int(time / delta).max(1)
}

/// AsyncUtil.WaitWhileFixed (RVA 0x26FA110) yields before the first predicate check.
pub fn wait_while_fixed(
    mut predicate: impl FnMut(&mut BattleController) -> bool
    + Clone
    + Send
    + Sync
    + UnwindSafe
    + RefUnwindSafe
    + 'static,
) -> Routine {
    let mut first = true;
    Routine::new(move |battle| {
        if mem::take(&mut first) || predicate(battle) {
            Step::Yield
        } else {
            Step::Done
        }
    })
}
