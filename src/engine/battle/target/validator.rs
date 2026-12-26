//! Validator configuration is shared; SetData and OnTick belong to the assigned ability.
use super::super::BattleController;
use super::{OptionsData, TargetOptions};
use crate::engine::{Blackboard, Fp, InstanceId};
use crate::entity::{AbilityRef, States};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct Validator {
    pub class: Arc<dyn ValidatorClass>,
    pub options: Arc<OptionsData>,
    pub children: Vec<(bool, Validator)>,
}

pub(crate) trait ValidatorClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn set_data(&self, _: &Blackboard, _: &mut States) {}
    fn tick(&self, _: &BattleController, _: &mut States, _: Fp) {}
    fn combine(&self) -> Option<bool> {
        None
    }
    fn validates(&self, _: &BattleController, _: InstanceId) -> bool {
        true
    }
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        _: InstanceId,
        target: InstanceId,
    ) -> bool {
        self.validates(b, target)
    }
}

impl BattleController {
    pub(crate) fn set_validator(&mut self, a: &AbilityRef, v: &Validator) {
        let mut state = States::default();
        v.class
            .set_data(self.board(Some(&self.ability(a).board)), &mut state);
        self.ability_mut(a)
            .validators
            .push((v.class.clone(), state));
        for (_, child) in &v.children {
            self.set_validator(a, child);
        }
    }
    pub(crate) fn tick_validators(&mut self, a: &AbilityRef, dt: Fp) {
        let mut validators = std::mem::take(&mut self.ability_mut(a).validators);
        for (class, state) in &mut validators {
            class.tick(self, state, dt);
        }
        self.ability_mut(a).validators = validators;
    }
    pub(crate) fn validator_takes(
        &mut self,
        v: &Validator,
        a: &AbilityRef,
        id: InstanceId,
        ignore_side: bool,
    ) -> bool {
        // 2B51408: a composite delegates without first applying its own target options.
        if let Some(and) = v.class.combine() {
            for (inverse, child) in &v.children {
                if (self.validator_takes(child, a, id, ignore_side) != *inverse) != and {
                    return !and;
                }
            }
            return and;
        }
        let Some(owner) = self.ability(a).owner.lock(self) else {
            return false;
        };
        let options = TargetOptions::bind(v.options.clone(), self, owner);
        let allowed = if ignore_side {
            options.verify_any_side(self, id)
        } else {
            options.verify(self, id)
        };
        if !allowed {
            return false;
        }
        let validators = &mut self.ability_mut(a).validators;
        let i = validators
            .iter()
            .position(|(class, _)| Arc::ptr_eq(class, &v.class))
            .expect("assigned validator");
        let mut state = std::mem::take(&mut validators[i].1);
        let result = v.class.check(self, &mut state, owner, id);
        self.ability_mut(a).validators[i].1 = state;
        result
    }
    pub(crate) fn has_group_tag(&self, id: InstanceId, tags: &[String]) -> bool {
        if self.is_enemy(id) {
            return false;
        }
        let game = self.game().expect("units exist only in a game");
        let operator = &game.run.squad[self.character(id).card];
        operator.tags.iter().any(|tag| tags.contains(tag))
    }
}
