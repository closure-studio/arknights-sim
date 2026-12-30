//! ExtraAbilities: other abilities that have the data of this one and are attached as long as it is.
use crate::engine::ability::BehaviourClass;
use crate::engine::{BattleController, BlackboardValue};
use crate::entity::{AbilityEvent, AbilityRef, Assignment};
use std::sync::Arc;

/// DefaultBlackboardBehaviour 3118028: inserts missing DataPairs in order on SetData.
#[derive(Debug)]
pub(crate) struct DefaultBlackboard(pub(crate) Vec<(String, BlackboardValue)>);
impl BehaviourClass for DefaultBlackboard {
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        let board = b.ability(a).board.clone();
        for (key, value) in &self.0 {
            if !b.board(Some(&board)).has(key) {
                b.write(Some(&board), key, value.clone());
            }
        }
    }
}

/// The abilities are the children of the one beside it, which has no others.
#[derive(Debug)]
pub(crate) struct Extra;
impl BehaviourClass for Extra {
    /// 3142200
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        let own = b.ability(a);
        let data = Assignment {
            family: own.family,
            signal: own.signal.clone(),
            board: Arc::new(b.board(Some(&own.board)).clone()),
            range: own.range.clone(),
        };
        let owner = b.ability_owner(a);
        for (child, _) in b.ability(a).children.clone() {
            b.give_ability(&child, owner, &data);
        }
    }
    /// 31423CC
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if !matches!(event, AbilityEvent::Attached | AbilityEvent::Detached) {
            return;
        }
        let owner = b.ability(a).owner.lock(b);
        for (child, _) in b.ability(a).children.clone() {
            match owner {
                Some(owner) if event == AbilityEvent::Attached => {
                    b.attach_ability(&child, owner, false);
                }
                _ if event == AbilityEvent::Detached => b.detach_ability(&child),
                _ => {}
            }
        }
    }
}
