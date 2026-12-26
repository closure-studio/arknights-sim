//! The validators of a battle (chapter 21 of P5_BATTLE_FRAMEWORK.md): whom an aura takes of those that it meets.
use super::super::BattleController;
use super::{OptionsData, TargetOptions};
use crate::engine::InstanceId;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// A validator with the data of its prefab.
#[derive(Clone, Debug)]
pub(crate) struct Validator {
    pub class: Arc<dyn ValidatorClass>,
    pub options: Arc<OptionsData>,
}

/// The class of a validator. `crate::parts::target::validator` has them.
pub(crate) trait ValidatorClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// Validate (slot 5) beside the conditions of its options (2B4B840).
    fn validates(&self, _: &BattleController, _: InstanceId) -> bool {
        true
    }
}

impl BattleController {
    /// SetData 2B4C98C for `owner` and then Validate 2B4B840. The side that it had is that it has: no aura
    /// outlives a change of it.
    pub(crate) fn validator_takes(
        &self,
        validator: &Validator,
        owner: InstanceId,
        id: InstanceId,
    ) -> bool {
        let options = TargetOptions::bind(validator.options.clone(), self, owner);
        options.verify(self, id) && validator.class.validates(self, id)
    }

    /// CharacterData.CheckGroupTag of an operator. Nobody else has one.
    pub(crate) fn has_group_tag(&self, id: InstanceId, tags: &[String]) -> bool {
        if self.is_enemy(id) {
            return false;
        }
        let game = self.game().expect("units exist only in a game");
        let operator = &game.run.squad[self.character(id).card];
        operator.tags.iter().any(|tag| tags.contains(tag))
    }
}
