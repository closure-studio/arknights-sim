//! Torappu.Battle.TakeDamageMoveBackEnemy (cs 1089720): damage moves it back.
use super::enemy::EnemyClass;
use crate::engine::{BattleController, Fp, InstanceId, Modifier, UnitClass};
use crate::math::{DIRECTIONS, norm};
use crate::read::{Fields, Result};
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct MoveBack {
    /// `_damageThreshold`, `_moveStep` and `_maxOffsetPerSecond`.
    threshold: Fp,
    step: Fp,
    speed: Fp,
}

#[derive(Clone)]
struct Owed {
    /// m_cumulativeValue and m_offsetRemain.
    damage: Fp,
    way: Fp,
}

impl MoveBack {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        Ok(Arc::new(Self {
            threshold: Fp::from_float(d.real("_damageThreshold")?),
            step: Fp::from_float(d.real("_moveStep")?),
            speed: Fp::from_float(d.real("_maxOffsetPerSecond")?),
        }))
    }
}

impl UnitClass for MoveBack {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 2BBD1CC.
    fn bear_unit(&self, battle: &mut BattleController, id: InstanceId) {
        let zero = Fp::from(0);
        let none = Owed {
            damage: zero,
            way: zero,
        };
        battle.unit_mut(id).own.add(none);
        EnemyClass.bear_unit(battle, id);
    }

    /// 2BBD2B0. The quotient keeps its fraction, so that any damage counts at once and its rest again.
    fn write_modifier(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        modifier: &mut Modifier,
        force: bool,
    ) -> bool {
        if !EnemyClass.write_modifier(battle, id, modifier, force) {
            return false;
        }
        let zero = Fp::from(0);
        if self.threshold.above(zero) && self.step.above(zero) && modifier.is_damage() {
            let own = battle.unit_mut(id).own.get_mut::<Owed>();
            let delta = modifier.real_delta;
            own.damage = own.damage + delta.max(zero - delta);
            let share = own.damage / self.threshold;
            if share > zero {
                own.way = own.way + self.step * share;
                own.damage = Fp::from_raw(own.damage.raw_value() % self.threshold.raw_value());
            }
        }
        true
    }

    /// 2BBD53C, then _MoveByInverseDirection 2BBD60C.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        EnemyClass.tick_unit(battle, id, dt);
        if !battle.alive(id) {
            return;
        }
        let own = battle.unit_mut(id).own.get_mut::<Owed>();
        let way = own.way.min(dt * self.speed);
        own.way = (own.way - way).max(Fp::from(0));
        let (u, v) = DIRECTIONS[usize::from((battle.unit(id).direction + 2) % 4)];
        let way = way.as_float();
        let (x, y) = battle.enemy(id).map_position();
        let (mut dx, mut dy) = (u * way, v * way);
        let from = GridPosition::from_vector_position(x, y);
        let to = GridPosition::from_vector_position(dx + x, dy + y);
        if to != from && !battle.map().passable(to, battle.enemy(id).path) {
            // Off the tile, and of that only what lies along its own line.
            let (a, b) = to.center();
            let (a, b) = norm((a - x, b - y));
            let along = dy * b + dx * a;
            let twice = along + along;
            let along = u * (dx - a * twice) + v * (dy - b * twice);
            (dx, dy) = (u * along, v * along);
        }
        battle.set_position(id, (dx + x, dy + y));
    }
}
