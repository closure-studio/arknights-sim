//! UnitManager (2BD442C, 2BD467C): the units of the battle by side and by type.
use super::{BattleController, InstanceId};
use crate::engine::tree::{Aabb, Tree};
use crate::entity::BattleSide;
use crate::math::Vec2;

/// Each in the order of its own entries. Whoever leaves one has its last entry take the place.
#[derive(Clone, Default)]
pub(crate) struct UnitTables {
    all: Vec<InstanceId>,
    /// By [`BattleSide`].
    sides: [Vec<InstanceId>; 3],
    /// The operators, then the enemies.
    types: [Vec<InstanceId>; 2],
    /// TPhysicManager (cs 1088820): the same by where they are.
    trees: [Tree<InstanceId>; 2],
}

impl UnitTables {
    pub fn all(&self) -> &[InstanceId] {
        &self.all
    }
    pub fn of_side(&self, side: BattleSide) -> &[InstanceId] {
        &self.sides[side as usize]
    }
    pub fn of_type(&self, enemy: bool) -> &[InstanceId] {
        &self.types[usize::from(enemy)]
    }
    fn tables(&mut self, side: BattleSide, enemy: bool) -> [&mut Vec<InstanceId>; 3] {
        let (sides, types) = (&mut self.sides, &mut self.types);
        let of_type = &mut types[usize::from(enemy)];
        [&mut self.all, &mut sides[side as usize], of_type]
    }
}

impl BattleController {
    pub(crate) fn tables(&self) -> &UnitTables {
        &self.object_manager.tables
    }

    /// RegisterUnit 2BD442C, from Unit.OnBorn 2BCFA7C: once the unit has heard of its birth, and before its
    /// common abilities.
    pub(crate) fn register_unit(&mut self, id: InstanceId) {
        let (side, enemy) = (self.unit(id).side, self.is_enemy(id));
        if !enemy && side == BattleSide::Ally {
            self.change_occupied(id, 1);
        }
        for table in self.object_manager.tables.tables(side, enemy) {
            table.push(id);
        }
        let aabb = self.unit_box(id);
        self.object_manager.tables.trees[usize::from(enemy)].add(id, aabb);
        self.mode.clone().on_unit_registered(self, id);
        self.grant_globals(id);
    }
    /// CHAR_COMMON_AABB and ENEMY_COMMON_AABB around the unit in the world (2D92128).
    fn unit_box(&self, id: InstanceId) -> Aabb {
        let [x, y, _] = self.root_position(id);
        Aabb::around(self.world((x, y)), 0.5)
    }
    /// Map.MapToWorldPosition.
    fn world(&self, (x, y): Vec2) -> Vec2 {
        let (a, b) = self.map().anchor();
        (x + a, y + b)
    }
    /// VisualObject.SetPosition 2BD805C. Only enemies update the unit tree (273C2FC).
    pub(crate) fn set_position(&mut self, id: InstanceId, to: Vec2) {
        if let Some(preview) = self.any_preview_mut(id) {
            preview.position = to;
            return;
        }
        self.enemy_mut(id).place(to);
        self.follow_position(id);
    }
    pub(super) fn follow_position(&mut self, id: InstanceId) {
        let aabb = self.unit_box(id);
        self.object_manager.tables.trees[1].shift(id, aabb);
    }

    /// QueryEntity 2C44390 with a circle around a place of the map: the enemies in the order of their tree, and
    /// after them the operators, unless only the `enemies` are asked for (QueryEnemy 2C444B0).
    pub(crate) fn query_circle(&self, at: Vec2, radius: f32, enemies: bool) -> Vec<InstanceId> {
        let at = self.world(at);
        self.query_trees(enemies, |aabb| aabb.touches(at, radius))
    }
    /// QueryEntity 2C441D4 with a square of half the side `reach`.
    pub(crate) fn query_square(&self, at: Vec2, reach: f32) -> Vec<InstanceId> {
        let square = Aabb::around(self.world(at), reach);
        self.query_trees(false, |aabb| aabb.overlaps(square))
    }
    fn query_trees(&self, enemies: bool, meets: impl Fn(Aabb) -> bool) -> Vec<InstanceId> {
        let [operators, own] = &self.object_manager.tables.trees;
        let mut found = own.query(&meets);
        if !enemies {
            found.extend(operators.query(&meets));
        }
        found
    }

    /// UnregisterUnit 2BD467C, as the unit is recycled: one that has only left is still among them.
    pub(crate) fn unregister_unit(&mut self, id: InstanceId) {
        let (side, enemy) = (self.unit(id).side, self.is_enemy(id));
        let mut removed = false;
        for table in self.object_manager.tables.tables(side, enemy) {
            if let Some(index) = table.iter().position(|&other| other == id) {
                table.swap_remove(index);
                removed = true;
            }
        }
        self.object_manager.tables.trees[usize::from(enemy)].remove(id);
        if removed {
            self.mode.clone().on_unit_unregistered(self, id);
        }
        if removed && !enemy && side == BattleSide::Ally {
            self.change_occupied(id, -1);
        }
    }
}
