//! The state machine of a unit. What its states do is a matter of its class. OnStateChanged 462C8E0 tells nobody
//! in a battle.
use super::{BattleController, ability::Channel};
use crate::engine::InstanceId;
use crate::entity::StateMachine;
use crate::trace::Event;

impl BattleController {
    /// StateMachine.SwitchState 462C734.
    pub(crate) fn request_state(&mut self, id: InstanceId, next: i32) {
        self.switch_state(id, next, false);
    }
    /// StateMachine.Stop 462C6D0, which no state refuses.
    pub(super) fn stop_state(&mut self, id: InstanceId) {
        self.switch_state(id, StateMachine::STOPPED, true);
    }
    /// Unit.OnSwitchMode 2BCEE24 with `restartFSM`: the state of the unit `id` starts again.
    pub(crate) fn restart_state(&mut self, id: InstanceId) {
        let unit = self.unit(id);
        let state = unit.machine.current();
        // Restarting the FSM does not stop Spine: the new idle can mix from the old one.
        let source = unit
            .playback
            .as_ref()
            .filter(|_| state == StateMachine::DEFAULT && !unit.clips.2.is_empty())
            .cloned();
        self.stop_state(id);
        if source.is_some() {
            self.unit_mut(id).playback = source;
        }
        self.start_state(id, state);
    }
    /// StateMachine.Start 462C190.
    pub(super) fn start_state(&mut self, id: InstanceId, state: i32) {
        self.unit_mut(id).machine.forget();
        self.switch_state(id, state, true);
    }
    /// _SwitchStateInternal 462C364. The state 0 means the default one (462C3B4).
    fn switch_state(&mut self, id: InstanceId, next: i32, force: bool) {
        let next = if next == 0 {
            StateMachine::DEFAULT
        } else {
            next
        };
        if !self.unit_mut(id).machine.begin(next, force) {
            return;
        }
        let mut request = Some((next, force));
        while let Some((next, force)) = request {
            self.change_state(id, next, force);
            request = self.unit_mut(id).machine.end();
        }
    }
    fn change_state(&mut self, id: InstanceId, next: i32, force: bool) {
        let last = self.unit(id).machine.current();
        let runs = last != StateMachine::STOPPED;
        if next == last || !(force || runs && self.lets_out(id, last, next)) {
            return;
        }
        if runs {
            self.leave_state(id, next);
        }
        // 462C364: validate the destination only after the exit callback. Stopping clears pending requests.
        let last_one = if self.is_enemy(id) { 16 } else { 13 };
        let next = if (1..=last_one).contains(&next) {
            next
        } else {
            StateMachine::STOPPED
        };
        self.unit_mut(id).machine.enter(next);
        let uid = self.instance_uid(id);
        let event = if self.is_enemy(id) {
            Event::enemy_state(uid, last, next)
        } else {
            // References hold no row for the state in which an operator is born.
            (runs || self.borned(id)).then_some(Event::CharState {
                uid,
                from: last,
                to: next,
            })
        };
        if let Some(event) = event {
            self.record(event);
        }
        if next == StateMachine::STOPPED {
            self.unit_mut(id).playback = None;
        } else {
            self.enter_state(id, last);
        }
    }
    /// The first cast of ATTACK, on what the state before it has found. One that starts again searches by
    /// itself (2B7351C, 2B926E4), and without any target the state ends at once.
    pub(crate) fn enter_attack(&mut self, id: InstanceId, last: i32) {
        if (last == StateMachine::STOPPED && !self.search_attack(id))
            || !self.start_channel(id, Channel::Attack, true)
        {
            self.request_state(id, StateMachine::DEFAULT);
        }
    }
}
