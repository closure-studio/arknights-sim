//! The replay retries failed logs. Live commands instead keep weak references until frame step 11.
use super::{
    BattleController, HALF_FIXED_DELTA_TIME_FP, InstanceId as Id, PlayerSide as Side,
    deploy::{Spawn, SpawnResult},
};
use crate::engine::{Blackboard, Fp, ObjectPtr};
use crate::stage::{
    GridPosition as Grid,
    squad::{Command, OpLog},
};
use std::collections::VecDeque;

#[derive(Clone)]
pub(super) enum Input {
    Spawn(u32, Grid, u8),
    Withdraw(ObjectPtr),
    Skill(ObjectPtr, Option<Blackboard>),
}
#[derive(Clone)]
pub(super) enum Operations {
    Replay {
        next: usize,
        pending: Vec<OpLog>,
    },
    Live {
        queue: VecDeque<Input>,
        log: Vec<OpLog>,
    },
}
impl Operations {
    pub fn new(replay: bool) -> Self {
        if replay {
            Self::Replay {
                next: 0,
                pending: Vec::new(),
            }
        } else {
            Self::Live {
                queue: VecDeque::new(),
                log: Vec::new(),
            }
        }
    }
}
impl BattleController {
    fn live_input(&self) -> bool {
        self.is_playing()
            && self
                .game()
                .is_some_and(|g| matches!(g.operations, Operations::Live { .. }))
    }
    fn enqueue(&mut self, entry: Input) -> bool {
        let Operations::Live { queue, .. } = &mut self.running_game().operations else {
            return false;
        };
        queue.push_back(entry);
        true
    }
    /// Requests a deployment in a live game. True means queued or handled by the mode, not deployed.
    pub fn player_op_spawn(&mut self, uid: u32, tile: Grid, direction: u8) -> bool {
        if !self.live_input()
            || direction > 3
            || !self.on_map(tile)
            || self.find_card(Side::Default, uid).is_none()
        {
            return false;
        }
        self.mode.clone().hook_spawn(self, uid, tile, direction)
            || self.enqueue(Input::Spawn(uid, tile, direction))
    }
    /// Requests a withdrawal. The queued reference cannot withdraw a later incarnation.
    pub fn player_op_withdraw(&mut self, id: Id) -> bool {
        if !self.live_input() || !self.is_character(id) || !self.alive_or_dying(id) {
            return false;
        }
        self.mode.clone().hook_withdraw(self, id)
            || self.enqueue(Input::Withdraw(ObjectPtr::new(self, id)))
    }
    /// Requests a skill click, copying the operation's extra board at submission.
    pub fn player_op_trig_skill(&mut self, id: Id, extra: Option<&Blackboard>) -> bool {
        if !self.live_input() || !self.is_character(id) {
            return false;
        }
        self.mode.clone().hook_trig_skill(self, id, extra)
            || self.alive(id)
                && self.enqueue(Input::Skill(ObjectPtr::new(self, id), extra.cloned()))
    }
    fn log_player(&mut self, mut log: OpLog) {
        log.stamp = self.user_fixed_play_time().0.as_float();
        if let Operations::Live { log: logs, .. } = &mut self.running_game().operations {
            logs.push(log);
        }
    }
    fn controlled(&self, ptr: ObjectPtr) -> Option<Id> {
        let id = ptr.lock(self)?;
        let g = self.game()?;
        (g.players.resolve(self.unit(id).player_side) == g.players.current).then_some(id)
    }
    fn manual(&mut self, entry: Input) {
        let (id, command, extra) = match entry {
            Input::Spawn(uid, tile, direction) => {
                let Some(c) = self.find_card(Side::Default, uid) else {
                    return;
                };
                let character = self.card_data(c).member.character.as_str().into();
                if matches!(
                    self.spawn_card(
                        c,
                        tile,
                        direction,
                        Spawn {
                            manual: true,
                            strict: true,
                            ..Spawn::default()
                        }
                    ),
                    SpawnResult::Succeeded(_)
                ) {
                    self.log_player(OpLog {
                        stamp: 0.,
                        uid,
                        character,
                        tile,
                        direction,
                        command: Command::Spawn,
                        extra: None,
                    });
                }
                return;
            }
            Input::Withdraw(ptr) => (self.controlled(ptr), Command::Withdraw, None),
            Input::Skill(ptr, extra) => (self.controlled(ptr), Command::Skill, extra),
        };
        let Some(id) = id else {
            return;
        };
        let c = self.character(id);
        let m = &self.character_data(id).member;
        let log = OpLog {
            stamp: 0.,
            uid: m.card,
            character: m.character.as_str().into(),
            tile: c.tile,
            direction: c.unit.direction,
            command,
            extra,
        };
        let success = match command {
            Command::Withdraw => self.alive_or_dying(id) && self.withdraw(id, false, false, true),
            Command::Skill => {
                let hidden = self.has_skill(id) && self.skill(id).fields.hidden;
                let retrigger = log
                    .extra
                    .as_ref()
                    .and_then(|b| b.truth("skill_retrigger"))
                    .unwrap_or(false);
                self.op_trig_skill(id, false, retrigger) && !hidden
            }
            Command::Spawn => unreachable!(),
        };
        if success {
            self.log_player(log);
        }
    }
    pub(in crate::engine) fn execute_operations(&mut self) {
        let now = self.fixed_play_time() + HALF_FIXED_DELTA_TIME_FP;
        let g = self.running_game();
        let Operations::Replay { next, pending } = &mut g.operations else {
            while let Operations::Live { queue, .. } = &mut self.running_game().operations {
                let Some(entry) = queue.pop_front() else {
                    break;
                };
                self.manual(entry);
            }
            return;
        };
        let mut ready = std::mem::take(pending);
        while let Some(log) = g.run.operations.get(*next) {
            if Fp::from_float(log.stamp).above(now) {
                break;
            }
            *next += 1;
            ready.push(log.clone());
        }
        let clean = !g.run.disable_auto_replay_cleanup;
        let mut i = 0;
        while i < ready.len() {
            if !self.execute_replay(&ready[i]) {
                i += 1;
                continue;
            }
            let op = ready.remove(i);
            if clean && op.command == Command::Spawn {
                for j in (0..i).rev() {
                    let old = &ready[j];
                    if old.uid == op.uid
                        && old.character == op.character
                        && old.command == Command::Withdraw
                    {
                        ready.remove(j);
                        i -= 1;
                    }
                }
            }
        }
        let g = self.running_game();
        if let (true, Operations::Replay { pending, .. }) = (g.retry_failed_logs, &mut g.operations)
        {
            *pending = ready;
        }
    }
    /// 270BCC8: a failed deployment can still have withdrawn the previous occupant.
    fn execute_replay(&mut self, op: &OpLog) -> bool {
        let bottom = self.bottom(op.tile);
        if op.command == Command::Spawn {
            let card = self.find_card(Side::Default, op.uid);
            if let Some(id) = bottom.filter(|&id| {
                self.withdrawable(id)
                    && self.alive(id)
                    && card.is_none_or(|c| {
                        !self.can_overlap(op.tile, self.card_data(c), &self.card(c).condition, true)
                    })
            }) {
                self.withdraw(id, false, false, true);
            }
            let Some(c) = card else {
                return false;
            };
            return matches!(
                self.spawn_card(
                    c,
                    op.tile,
                    op.direction,
                    Spawn {
                        manual: true,
                        strict: true,
                        ..Spawn::default()
                    }
                ),
                SpawnResult::Succeeded(_)
            );
        }
        let found = bottom
            .filter(|&id| self.character_data(id).member.card == op.uid)
            .or_else(|| self.first_character(op.uid));
        let Some(id) = found else {
            return false;
        };
        if op.command == Command::Withdraw {
            return self.alive_or_dying(id) && self.withdraw(id, false, false, true);
        }
        if op.extra.as_ref().and_then(|b| b.truth("skill_retrigger")) == Some(true) {
            return self.has_skill(id)
                && !self.skill(id).fields.hidden
                && self.op_trig_skill(id, false, true);
        }
        self.use_skill(id)
    }
}
