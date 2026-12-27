//! Buff behaviours share the ability board but not their armed flags or grant IDs.
use crate::engine::ability::{BehaviourClass, BuffList};
use crate::engine::{BattleController, BuffId, Fp};
use crate::entity::{AbilityEvent, AbilityRef, FinishReason, PartState};

fn grant(b: &mut BattleController, a: &AbilityRef, buffs: &BuffList) {
    if let Some(owner) = b.ability(a).owner.lock(b) {
        for data in buffs.iter() {
            b.give_ability_buff(a, owner, data);
        }
    }
}
#[derive(Debug)]
pub(crate) struct AfterAffecting {
    pub buffs: BuffList,
    pub stop_only: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Armed(pub bool);
impl BehaviourClass for AfterAffecting {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Armed::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Armed>(a, i).0 = false;
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::CastStart {
            b.behaviour_mut::<Armed>(a, i).0 = true;
        }
    }
    /// 3118B08: not OnCastFinish. An active buff can affect its owner long after that.
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        if self.stop_only || !b.behaviour::<Armed>(a, i).0 || b.affecting(a) {
            return;
        }
        b.behaviour_mut::<Armed>(a, i).0 = false;
        grant(b, a, &self.buffs);
    }
    fn stop_affect(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        if self.stop_only {
            grant(b, a, &self.buffs);
        }
    }
}
#[derive(Debug)]
pub(crate) enum Condition {
    Always,
    Fewer { maximum: i32, load: bool },
    Absent,
}
#[derive(Debug)]
pub(crate) struct BuffToOwner {
    pub buffs: BuffList,
    pub event: AbilityEvent,
    pub once: bool,
    pub condition: Condition,
    pub when: AbilityEvent,
}
#[derive(Clone, Default)]
struct Triggered {
    ran: bool,
    passed: bool,
    maximum: i32,
}
impl BehaviourClass for BuffToOwner {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Triggered::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if let Condition::Fewer { maximum, load } = self.condition {
            let board = b.board(Some(&b.ability(a).board));
            b.behaviour_mut::<Triggered>(a, i).maximum = if load {
                board.int("max_target").unwrap_or(maximum)
            } else {
                maximum
            };
        }
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Triggered>(a, i).ran = false;
    }
    /// 311A6DC: sample the condition at its own event and consume it even on a suppressed repeat.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == self.when {
            let passed = match self.condition {
                Condition::Always => true,
                Condition::Fewer { .. } => {
                    let n = b
                        .ability(a)
                        .cast
                        .targets
                        .iter()
                        .filter(|p| p.lock(b).is_some_and(|id| b.alive(id)))
                        .count();
                    (n as i32) < b.behaviour::<Triggered>(a, i).maximum
                }
                Condition::Absent => !self.buffs.iter().any(|data| {
                    b.enabled_buffs(b.ability_owner(a), &data.key, crate::engine::By::Anyone)
                        .next()
                        .is_some()
                }),
            };
            b.behaviour_mut::<Triggered>(a, i).passed = passed;
        }
        if event != self.event {
            return;
        }
        let state = b.behaviour_mut::<Triggered>(a, i);
        if !matches!(self.condition, Condition::Always) && !std::mem::take(&mut state.passed) {
            return;
        }
        if self.once && state.ran {
            return;
        }
        grant(b, a, &self.buffs);
        b.behaviour_mut::<Triggered>(a, i).ran = true;
    }
}
#[derive(Debug)]
pub(crate) struct During {
    pub buffs: BuffList,
    pub start: AbilityEvent,
    pub end: AbilityEvent,
    pub force: bool,
}
#[derive(Clone, Default)]
struct Owned {
    added: bool,
    buffs: Vec<BuffId>,
}
/// Each is known as soon as it is there: what its start sets off can already take it back.
fn give_owned(b: &mut BattleController, a: &AbilityRef, i: usize, buffs: &BuffList) {
    if let Some(id) = b.ability(a).owner.lock(b) {
        for data in buffs.iter() {
            if let Some(buff) = b.give_ability_buff(a, id, data) {
                b.behaviour_mut::<Owned>(a, i).buffs.push(buff);
            }
        }
    }
}
fn take_owned(b: &mut BattleController, a: &AbilityRef, i: usize) {
    for buff in std::mem::take(b.behaviour_mut::<Owned>(a, i)).buffs {
        b.remove_buff(buff);
    }
}
impl BehaviourClass for During {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Owned::default())
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == self.start && !b.behaviour::<Owned>(a, i).added {
            give_owned(b, a, i, &self.buffs);
            // 311B134: an unsuccessful grant still consumes this start.
            b.behaviour_mut::<Owned>(a, i).added = true;
        }
        if event == self.end
            || event == AbilityEvent::Detached
            || self.force && event == AbilityEvent::CastEnd
        {
            take_owned(b, a, i);
        }
    }
}
/// BuffDuringCasting (3118ED4, 31190AC) and BuffDuringCastingFixed (31191F4, 3119448). A cast that starts anew
/// replaces those of the last one.
#[derive(Debug)]
pub(crate) struct WhileCasting {
    pub buffs: BuffList,
    /// 31195F8: whether a detach ends them too, which can discard a cast without finishing it.
    pub detach: bool,
}
impl BehaviourClass for WhileCasting {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Owned::default())
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        take_owned(b, a, i);
        give_owned(b, a, i, &self.buffs);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        take_owned(b, a, i);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if self.detach && event == AbilityEvent::Detached {
            take_owned(b, a, i);
        }
    }
}
