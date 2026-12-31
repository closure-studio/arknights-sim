//! MarblesMoveController (cs 662666): what steers it gets weaker the faster and the heavier it is.
use super::*;
use crate::parts::card::fixed;

#[derive(Debug)]
pub(crate) struct Marbles {
    base: MoveController,
    most: f32,
    by_mass: f32,
    by_speed: f32,
    least: f32,
    pub acceleration: Fp,
    pub max_speed: Fp,
    /// `_maxUnbalanceSpeed`, which its body has at most while something pushes it.
    pub max_pushed: f32,
    pub speed_loss: Fp,
    pub velocity_loss: Fp,
    /// The force from which on a collision stops it (`_velocityClearForce`).
    pub clear_force: i32,
}

impl Marbles {
    pub(super) fn read(f: &mut dyn Fields) -> Result<Self> {
        Ok(Self {
            base: MoveController::read(f)?,
            most: f.real("_maxSteeringFactor")?,
            by_mass: f.real("_steeringMassLevelFactor")?,
            by_speed: f.real("_steeringMoveSpeedFactor")?,
            least: f.real("_minSteeringFactor")?,
            acceleration: fixed(f, "_accelerationFactor")?,
            max_speed: fixed(f, "_maxMoveSpeed")?,
            max_pushed: f.real("_maxUnbalanceSpeed")?,
            speed_loss: fixed(f, "_speedLossFactor")?,
            velocity_loss: fixed(f, "_velocityLossFactor")?,
            clear_force: f.whole("_velocityClearForce")?,
        })
    }
}

impl MoveControllerClass for Marbles {
    fn base(&self) -> &MoveController {
        &self.base
    }
    fn marbles(&self) -> Option<&Marbles> {
        Some(self)
    }
    /// 269B5EC: Reset(-1, true) as it is born. A count below zero is never due.
    fn obstacle_ticker(&self) -> PeriodicTicker {
        PeriodicTicker::waiting(-1)
    }
    /// 269B5F4 and 269B81C, whatever the options say of steering.
    fn steer(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        (fx, fy): Vec2,
        (dx, dy): Vec2,
    ) -> Vec2 {
        const MOST: f32 = 100.;
        let enemy = battle.enemy(id);
        let (speed, (vx, vy)) = (enemy.speed(battle.stage()), enemy.steering.velocity);
        let mass = enemy.unit.mass_level() as f32;
        let factor = self.most - (speed + self.by_mass * mass) / self.by_speed;
        let factor = Fp::from_float(self.least)
            .max(Fp::from_float(factor))
            .as_float();
        let x = fx + (dx * speed - vx) * factor;
        let y = fy + (dy * speed - vy) * factor;
        let squared = x * x + y * y;
        if squared <= MOST * MOST {
            return (x, y);
        }
        let length = squared.sqrt();
        ((x / length) * MOST, (y / length) * MOST)
    }
}
