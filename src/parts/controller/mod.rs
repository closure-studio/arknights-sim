//! What moves an enemy along its way. [`super::registry`] names each class: another one is an implementation
//! here and a line there.
use crate::engine::{BattleController, Fp, InstanceId, PeriodicTicker};
use crate::math::{Vec2, norm};
use crate::read::{Fields, Result};
use crate::stage::GridPosition;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) trait MoveControllerClass:
    Debug + Send + Sync + UnwindSafe + RefUnwindSafe
{
    /// The fields of MoveController, which every class extends.
    fn base(&self) -> &MoveController;
    /// `_separationTickPeriod`.
    fn separation_period(&self) -> i32 {
        1
    }
    /// How often the obstacles around it are looked at (m_obstacleAvoidTicker).
    fn obstacle_ticker(&self) -> PeriodicTicker {
        PeriodicTicker::new(3)
    }
    /// `this as MarblesMoveController`.
    fn marbles(&self) -> Option<&Marbles> {
        None
    }
    /// CalculateMoveDelta: how far the enemy `id` goes in `dt` towards the `direction`.
    fn delta(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        direction: Vec2,
        dt: f32,
    ) -> Vec2 {
        battle.common_move_delta(id, direction, dt)
    }
    /// _CalculateSteeringForce: the `force` on it with that which turns it to the normalized `direction`.
    fn steer(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        force: Vec2,
        direction: Vec2,
    ) -> Vec2 {
        battle.common_steer(id, force, direction)
    }
    /// What CalculateIsHanging adds to the force that keeps the enemy `id` away from obstacles, at the
    /// `speed` that it has at most.
    fn force(&self, _: &mut BattleController, _: InstanceId, _speed: f32) -> Vec2 {
        (0., 0.)
    }
}

mod marbles;
pub(crate) use marbles::Marbles;

pub(in crate::parts) type Reader = fn(&mut dyn Fields) -> Result<Arc<dyn MoveControllerClass>>;

pub(in crate::parts) fn plain(f: &mut dyn Fields) -> Result<Arc<dyn MoveControllerClass>> {
    Ok(Arc::new(MoveController::read(f)?))
}
pub(in crate::parts) fn separate(f: &mut dyn Fields) -> Result<Arc<dyn MoveControllerClass>> {
    Ok(Arc::new(Separate::read(f)?))
}

pub(in crate::parts) fn marbles(f: &mut dyn Fields) -> Result<Arc<dyn MoveControllerClass>> {
    Ok(Arc::new(Marbles::read(f)?))
}

/// Torappu.Battle.MoveController.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MoveController {
    pub steering_factor: f32,
    pub max_force: f32,
    pub half_width: f32,
}

impl MoveController {
    fn read(f: &mut dyn Fields) -> Result<Self> {
        Ok(Self {
            steering_factor: f.real("_steeringFactor")?,
            max_force: f.real("_maxSteeringForce")?,
            half_width: f.real("_halfBodyWidth")?,
        })
    }
}

impl MoveControllerClass for MoveController {
    fn base(&self) -> &MoveController {
        self
    }
}

/// SeparateMoveController (cs 1006020), which also keeps away from others that move.
#[derive(Debug)]
struct Separate {
    base: MoveController,
    factor: f32,
    radius: f32,
    least: f32,
    period: i32,
}

impl Separate {
    fn read(f: &mut dyn Fields) -> Result<Self> {
        let period = f.whole("_separationTickPeriod")?;
        Ok(Self {
            base: MoveController::read(f)?,
            factor: f.real("_separationForceFactor")?,
            radius: f.real("_separationRadius")?,
            least: f.real("_minSeparationSumDelta")?,
            period,
        })
    }

    /// _CalculateSeparationForce 2A4D1C0.
    fn separation(&self, battle: &mut BattleController, id: InstanceId) -> Vec2 {
        let (x, y) = battle.enemy(id).map_position();
        let near = if battle.remote().dynamic_tree {
            battle.query_circle((x, y), self.radius, true)
        } else {
            // GetAdjacentTilesEnemies 2972284 of its tile (2A4D78C).
            let around = [
                (0, 0),
                (0, 1),
                (1, 1),
                (1, 0),
                (1, -1),
                (0, -1),
                (-1, -1),
                (-1, 0),
                (-1, 1),
            ];
            let tiles = battle.root_tile(id).into_iter().flat_map(|own| {
                around.map(|(row, col)| GridPosition {
                    row: own.row + row,
                    col: own.col + col,
                })
            });
            let units = tiles.flat_map(|tile| battle.enemies_on(tile));
            units.copied().collect()
        };
        let mut sum = (0., 0.);
        for other in near {
            let (a, b) = battle.enemy(other).map_position();
            let (dx, dy) = (a - x, b - y);
            if dx.abs() >= self.radius
                || dy.abs() >= self.radius
                || !battle.moves_by_itself(other)
                || other == id
                || battle.follows_in_range(other)
            {
                continue;
            }
            let far = (dx.abs() + dy.abs()).max(self.least);
            sum = (sum.0 + dx / far, sum.1 + dy / far);
        }
        let (x, y) = norm(sum);
        (x * -self.factor, y * -self.factor)
    }
}

impl MoveControllerClass for Separate {
    fn base(&self) -> &MoveController {
        &self.base
    }
    fn separation_period(&self) -> i32 {
        self.period
    }
    /// 2A4D02C.
    fn force(&self, battle: &mut BattleController, id: InstanceId, speed: f32) -> Vec2 {
        if battle.enemy_mut(id).steering.separation_due.due() {
            let force = self.separation(battle, id);
            battle.enemy_mut(id).steering.separation = force;
        }
        let own = &battle.enemy(id).steering;
        let ((x, y), (vx, vy)) = (own.separation, own.velocity);
        let now = (vx * vx + vy * vy).sqrt();
        ((x * now) / speed, (y * now) / speed)
    }
}
