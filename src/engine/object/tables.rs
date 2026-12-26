//! UnitManager (2BD442C, 2BD467C): the units of the battle by side and by type.
use super::{BattleController, InstanceId};
use crate::entity::BattleSide;

/// Each in the order of its own entries. Whoever leaves one has its last entry take the place.
#[derive(Clone, Default)]
pub(crate) struct UnitTables {
    all: Vec<InstanceId>,
    /// By [`BattleSide`].
    sides: [Vec<InstanceId>; 3],
    /// The operators, then the enemies.
    types: [Vec<InstanceId>; 2],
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
    pub(in crate::engine) fn register_unit(&mut self, id: InstanceId) {
        let (side, enemy) = (self.unit(id).side, self.is_enemy(id));
        if !enemy && side == BattleSide::Ally {
            self.change_occupied(id, 1);
        }
        for table in self.object_manager.tables.tables(side, enemy) {
            table.push(id);
        }
    }

    /// UnregisterUnit 2BD467C, as the unit is recycled: one that has only left is still among them.
    pub(in crate::engine) fn unregister_unit(&mut self, id: InstanceId) {
        let (side, enemy) = (self.unit(id).side, self.is_enemy(id));
        let mut removed = false;
        for table in self.object_manager.tables.tables(side, enemy) {
            if let Some(index) = table.iter().position(|&other| other == id) {
                table.swap_remove(index);
                removed = true;
            }
        }
        if removed && !enemy && side == BattleSide::Ally {
            self.change_occupied(id, -1);
        }
    }
}
