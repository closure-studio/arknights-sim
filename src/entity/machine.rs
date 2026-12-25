//! StateMachine (cs 1069327): the state that a unit is in, and the order in which its changes come.
use std::collections::VecDeque;

/// The one owner of the state of a unit. Every change of a unit that is in a battle goes through
/// `BattleController::switch_state`.
#[derive(Clone)]
pub(crate) struct StateMachine {
    /// currentStateId: a state of the unit, or [`Self::STOPPED`].
    current: i32,
    /// m_switchLocked.
    locked: bool,
    /// m_pendingQueue, each with whether it is forced.
    pending: VecDeque<(i32, bool)>,
}

impl StateMachine {
    pub const STOPPED: i32 = -1;
    /// m_defaultStateId: IDLE of an operator, MOVE of an enemy.
    pub const DEFAULT: i32 = 1;

    /// Of a unit that is not born yet.
    pub fn new() -> Self {
        Self {
            current: Self::STOPPED,
            locked: false,
            pending: VecDeque::new(),
        }
    }
    pub fn current(&self) -> i32 {
        self.current
    }
    /// 462C088.
    pub fn is_running(&self) -> bool {
        self.current != Self::STOPPED
    }
    /// The first part of _SwitchStateInternal 462C364: whether the request can go on now. One that comes
    /// within a change waits for the end of that (462C3C0), and is judged only then.
    pub fn begin(&mut self, next: i32, force: bool) -> bool {
        if self.locked {
            self.pending.push_back((next, force));
        }
        !std::mem::replace(&mut self.locked, true)
    }
    /// 462C480, between the exit of the old state and the entry of the new one. A machine that stops drops all
    /// that waits (OnTerminate 462CAA0), also what the exit has asked for.
    pub fn enter(&mut self, next: i32) {
        self.current = next;
        if next == Self::STOPPED {
            self.pending.clear();
        }
    }
    /// _FinishSwitchState 462CBE4: the request that has waited for the longest time comes next.
    pub fn end(&mut self) -> Option<(i32, bool)> {
        let next = self.pending.pop_front();
        self.locked = next.is_some();
        next
    }
    /// The first part of Start 462C190.
    pub fn forget(&mut self) {
        self.pending.clear();
    }
}
