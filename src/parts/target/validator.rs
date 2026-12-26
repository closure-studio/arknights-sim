//! The classes of validator that a run executes (appendix B of P5_BATTLE_FRAMEWORK.md).
use super::options::target_options;
use crate::engine::{
    BattleController, Blackboard, Fp, InstanceId, ObjectPtr, Validator, ValidatorClass,
};
use crate::entity::States;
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
        children: Vec::new(),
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

#[derive(Debug)]
struct Multi(bool);
impl ValidatorClass for Multi {
    fn combine(&self) -> Option<bool> {
        Some(self.0)
    }
}
pub(in crate::parts) fn multi(f: &mut dyn Fields) -> Result<Validator> {
    let and = f.truth("_isAnd")?;
    options(f, Arc::new(Multi(and)))
}

#[derive(Debug)]
struct Cooldown(Fp);
type Expiry = Vec<(ObjectPtr, Fp)>;
impl ValidatorClass for Cooldown {
    fn set_data(&self, _: &Blackboard, state: &mut States) {
        state.add(Expiry::new());
    }
    fn tick(&self, b: &BattleController, state: &mut States, _: Fp) {
        state
            .get_mut::<Expiry>()
            .retain(|(p, _)| p.lock(b).is_some_and(|id| b.alive(id)));
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let times = state.get_mut::<Expiry>();
        let target = ObjectPtr::new(b, id);
        let now = b.fixed_play_time();
        if let Some((_, until)) = times.iter_mut().find(|(p, _)| *p == target) {
            if now.below(*until) {
                return false;
            }
            *until = now + self.0;
        } else {
            times.push((target, now + self.0));
        }
        true
    }
}
pub(in crate::parts) fn cooldown(f: &mut dyn Fields) -> Result<Validator> {
    let period = Fp::from_float(f.real("_cooldown")?);
    options(f, Arc::new(Cooldown(period)))
}

#[derive(Debug)]
struct Mode(i32, Option<String>);
impl ValidatorClass for Mode {
    fn set_data(&self, board: &Blackboard, state: &mut States) {
        state.add(
            self.1
                .as_deref()
                .and_then(|k| board.int(k))
                .unwrap_or(self.0),
        );
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        b.unit(id).mode_index() as i32 == *state.get::<i32>()
    }
}
pub(in crate::parts) fn mode(f: &mut dyn Fields) -> Result<Validator> {
    let mode = Mode(f.whole("_targetModeIndex")?, f.word("_loadCurModeBbKey")?);
    options(f, Arc::new(mode))
}

#[derive(Debug)]
struct Overlap {
    tags: Vec<String>,
    exclude: bool,
}
impl ValidatorClass for Overlap {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        if b.is_enemy(owner)
            || b.is_enemy(id)
            || self.exclude && owner == id
            || !b.has_group_tag(id, &self.tags)
        {
            return false;
        }
        let first = b.attack_range_tiles(owner, true);
        b.attack_range_tiles(id, true)
            .iter()
            .any(|tile| first.contains(tile))
    }
}
pub(in crate::parts) fn overlap(f: &mut dyn Fields) -> Result<Validator> {
    let class = Overlap {
        tags: f.words("_tags")?,
        exclude: f.truth("_excludeSelf")?,
    };
    options(f, Arc::new(class))
}
