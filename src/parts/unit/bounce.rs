//! Torappu.Battle.BounceEnemy (cs 286880): it loses the material of its collider while something pulls it.
use super::enemy::EnemyClass;
use crate::engine::{BattleController, InstanceId, ObjectPtr, UnitClass};
use crate::entity::Material;
use crate::math::Vec2;

#[derive(Debug)]
pub(super) struct Bounce;

fn coat(battle: &mut BattleController, id: InstanceId, material: Option<Material>) {
    if let Some(solid) = &mut battle.enemy_mut(id).body.solid {
        solid.material = material.unwrap_or_default();
    }
}

impl UnitClass for Bounce {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 2B59FE8.
    fn begin_pull(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        source: ObjectPtr,
        direction: Vec2,
        force: f32,
    ) -> bool {
        coat(battle, id, None);
        EnemyClass.begin_pull(battle, id, source, direction, force)
    }
    /// 2B5A0C8, also if another one still pulls it.
    fn end_pull(&self, battle: &mut BattleController, id: InstanceId, source: ObjectPtr) {
        EnemyClass.end_pull(battle, id, source);
        let own = battle
            .enemy(id)
            .prefab
            .body
            .solid
            .map(|solid| solid.material);
        coat(battle, id, own);
    }
}
