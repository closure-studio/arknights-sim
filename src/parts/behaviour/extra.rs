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

/// The loader links this behaviour's list after the ability's own slots.
#[derive(Debug)]
pub(crate) struct Extra {
    pub named: bool,
    pub count: usize,
}
#[derive(Clone, Copy)]
pub(crate) struct ConfigCount(pub usize);

impl BehaviourClass for Extra {
    fn init(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        let own = b.ability_mut(a);
        own.own.add(ConfigCount(own.children.len() - self.count));
    }
    /// 3142200
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        let own = b.ability(a);
        let mut data = Assignment {
            family: own.family,
            signal: own.signal.clone(),
            board: Arc::new(b.board(Some(&own.board)).clone()),
            range: own.range.clone(),
        };
        let owner = b.ability_owner(a);
        for i in own.children.len() - self.count..own.children.len() {
            let child = b.ability(a).children[i].0.clone();
            if self.named {
                // 314230C: Object.name, not the ability's search name.
                let signal = b.ability(a).signal.as_deref().unwrap_or_default();
                let name = &b.ability(&child).meta.object_name;
                data.signal = Some(format!("{signal}.{name}").into());
            }
            b.give_ability(&child, owner, &data);
        }
    }
    /// 31423CC
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if !matches!(event, AbilityEvent::Attached | AbilityEvent::Detached) {
            return;
        }
        let owner = b.ability(a).owner.lock(b);
        let end = b.ability(a).children.len();
        for i in end - self.count..end {
            let child = b.ability(a).children[i].0.clone();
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
