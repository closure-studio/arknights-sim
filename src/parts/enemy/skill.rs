//! The classes of the skills of enemies and of what is beside them: one implementation here and one line in a
//! table each.
use crate::engine::{BattleController, InstanceId};
use crate::entity::{EnemySkill, EnemySkillBehaviour, EnemySkillClass, FinishReason};
use crate::read::{Fields, Result};
use std::sync::Arc;

pub(in crate::parts) type ClassReader = fn(&mut dyn Fields) -> Result<Arc<dyn EnemySkillClass>>;
pub(in crate::parts) type BehaviourReader =
    fn(&mut dyn Fields) -> Result<Arc<dyn EnemySkillBehaviour>>;

pub(in crate::parts) fn plain(_: &mut dyn Fields) -> Result<Arc<dyn EnemySkillClass>> {
    Ok(Arc::new(Plain))
}
pub(in crate::parts) fn variable(_: &mut dyn Fields) -> Result<Arc<dyn EnemySkillClass>> {
    Ok(Arc::new(Variable))
}
pub(in crate::parts) fn recover_sp(f: &mut dyn Fields) -> Result<Arc<dyn EnemySkillBehaviour>> {
    Ok(Arc::new(RecoverSp(f.truth("_recoverSpIfNoTarget")?)))
}

#[derive(Debug)]
struct Plain;
impl EnemySkillClass for Plain {}

/// EnemySkillWithCooldownVariable: `cooldown_0` and so on of its board, one for each cast, and the usual one after
/// them (27AE778, 27AE944).
#[derive(Debug)]
struct Variable;
impl EnemySkillClass for Variable {
    fn next_cooldown(&self, own: &mut EnemySkill) -> Option<f32> {
        // The list ends at the first number that is not there.
        let listed = (0..=own.step).map(|i| own.spec.board.number(&format!("cooldown_{i}")));
        let next = listed.reduce(|before, next| before.and(next)).flatten();
        own.step += usize::from(next.is_some());
        Some(next.unwrap_or(own.spec.cooldown))
    }
}

/// 27A9AEC: what a cast has cost, if its target has gone before its effect.
#[derive(Debug)]
struct RecoverSp(bool);
impl EnemySkillBehaviour for RecoverSp {
    fn cast_finish(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        i: usize,
        reason: FinishReason,
    ) {
        let spec = &battle.enemy(id).skills[i];
        let (cost, ability) = (spec.spec.cost, spec.ability.clone());
        let lost = reason == FinishReason::TargetDead && self.0 && battle.at_precast(&ability);
        if lost && cost != 0 {
            battle.change_own_sp(id, cost.into(), true);
        }
    }
}
