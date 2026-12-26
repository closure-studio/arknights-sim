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
    fn uses_options(&self) -> bool {
        true
    }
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
        _: Option<InstanceId>,
        target: InstanceId,
    ) -> bool {
        self.validates(b, target)
    }
}

/// What validators keep from SetData on, for the ability or the part of a projectile that has them.
pub(crate) type Checks = Vec<(Arc<dyn ValidatorClass>, States)>;
impl Validator {
    pub fn set_data(&self, board: &Blackboard, checks: &mut Checks) {
        let mut state = States::default();
        self.class.set_data(board, &mut state);
        checks.push((self.class.clone(), state));
        for (_, child) in &self.children {
            child.set_data(board, checks);
        }
    }
}

impl BattleController {
    pub(crate) fn set_validator(&mut self, a: &AbilityRef, v: &Validator) {
        let mut checks = std::mem::take(&mut self.ability_mut(a).validators);
        v.set_data(self.board(Some(&self.ability(a).board)), &mut checks);
        self.ability_mut(a).validators = checks;
    }
    pub(crate) fn tick_validators(&mut self, a: &AbilityRef, dt: Fp) {
        let mut checks = std::mem::take(&mut self.ability_mut(a).validators);
        self.tick_checks(&mut checks, dt);
        self.ability_mut(a).validators = checks;
    }
    pub(crate) fn tick_checks(&self, checks: &mut Checks, dt: Fp) {
        for (class, state) in checks {
            class.tick(self, state, dt);
        }
    }
    pub(crate) fn validator_takes(
        &mut self,
        v: &Validator,
        a: &AbilityRef,
        id: InstanceId,
        ignore_side: bool,
    ) -> bool {
        let owner = self.ability(a).owner.lock(self);
        let bind = |b: &Self, data| Some(TargetOptions::bind(data, b, owner?));
        let mut checks = std::mem::take(&mut self.ability_mut(a).validators);
        let result = self.checks_take(v, &mut checks, &bind, owner, id, ignore_side);
        self.ability_mut(a).validators = checks;
        result
    }
    /// `bind` gives no options if whoever they are for is gone.
    pub(crate) fn checks_take(
        &mut self,
        v: &Validator,
        checks: &mut Checks,
        bind: &dyn Fn(&Self, Arc<OptionsData>) -> Option<TargetOptions>,
        owner: Option<InstanceId>,
        id: InstanceId,
        ignore_side: bool,
    ) -> bool {
        // 2B51408: a composite delegates without first applying its own target options.
        if let Some(and) = v.class.combine() {
            for (inverse, child) in &v.children {
                let takes = self.checks_take(child, checks, bind, owner, id, ignore_side);
                if (takes != *inverse) != and {
                    return !and;
                }
            }
            return and;
        }
        let allowed = !v.class.uses_options()
            || bind(self, v.options.clone()).is_some_and(|options| {
                if ignore_side {
                    options.verify_any_side(self, id)
                } else {
                    options.verify(self, id)
                }
            });
        let own =
            |(class, _): &&mut (Arc<dyn ValidatorClass>, States)| Arc::ptr_eq(class, &v.class);
        allowed && {
            let (_, state) = checks.iter_mut().find(own).expect("SetData came first");
            v.class.check(self, state, owner, id)
        }
    }
    pub(crate) fn has_group_tag(&self, id: InstanceId, tags: &[String]) -> bool {
        if self.is_enemy(id) {
            return false;
        }
        let operator = self.character_data(id);
        operator
            .tags
            .iter()
            .chain(operator.token.iter().flat_map(|t| &t.filter_tags))
            .any(|tag| tags.contains(tag))
    }
}
