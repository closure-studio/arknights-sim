//! The classes of validator that a run executes (appendix B of P5_BATTLE_FRAMEWORK.md).
use super::options::target_options;
use crate::engine::{BattleController, InstanceId, Validator, ValidatorClass};
use crate::read::{Fields, Result};
use std::sync::Arc;

/// Reads the fields of its class.
pub(crate) type ValidatorReader = fn(&mut dyn Fields) -> Result<Validator>;

/// TargetValidator 2B4B840: the conditions of its options alone.
#[derive(Debug)]
struct Plain;

impl ValidatorClass for Plain {}

fn options(f: &mut dyn Fields, class: Arc<dyn ValidatorClass>) -> Result<Validator> {
    let mut options = None;
    f.below("_targetOptions", &mut |f| {
        options = Some(target_options(f)?);
        Ok(())
    })?;
    Ok(Validator {
        class,
        options: Arc::new(options.expect("it has been read")),
    })
}

pub(in crate::parts) fn target(f: &mut dyn Fields) -> Result<Validator> {
    options(f, Arc::new(Plain))
}

/// FilterGroupTagTargetValidator 2B4E5F0: an operator that has one of the `_tags` as its groupTag (307F5E4).
#[derive(Debug)]
struct Tagged(Vec<String>);

impl ValidatorClass for Tagged {
    fn validates(&self, battle: &BattleController, id: InstanceId) -> bool {
        battle.has_group_tag(id, &self.0)
    }
}

pub(in crate::parts) fn group_tag(f: &mut dyn Fields) -> Result<Validator> {
    let tags = f.words("_tags")?;
    options(f, Arc::new(Tagged(tags)))
}
