//! SectorFarthestPointMovement: the attack rotates the root *after* OnInitPose's zero tick.
use super::orbit::{half_angle, rotate_z};
use super::*;

#[derive(Debug)]
pub(crate) struct Sector {
    pub base: Advanced,
    pub direction: Option<u8>,
}
#[derive(Clone, Default)]
struct Rotated(bool);

impl Moving for Sector {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Rotated::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    // 2EF25D8, 2EF2680. E_NUM and a lost source preserve the inherited direction.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)?;
        b.shot_part_mut::<Rotated>(c.me).0 = false;
        if let Some(source) = b.shot_source(c.me.projectile) {
            let direction = self.direction.unwrap_or(b.unit(source).direction);
            if let Some(&(x, y)) = DIRECTIONS.get(direction as usize) {
                let own = c.own_mut(b);
                own.target = own.origin;
                own.direction = [x, y, 0.];
            }
        }
        Ok(())
    }
    // 2EF2AD4. A nonzero Z rotation differs from both zero and the XY cardinal offset.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        if !b.shot_part::<Rotated>(c.me).0 {
            let (x, y) = b.shot(c.me.projectile).facing;
            let mut degrees = y.atan2(x).to_degrees();
            if degrees < -0.005729578 {
                // Internal_MakePositive 9C87740
                degrees += 360.;
            }
            if degrees * degrees >= 9.9999994e-11 {
                b.shot_mut(c.me.projectile).facing = (1., 0.);
                let own = c.own_mut(b);
                own.direction = normalized(rotate_z(half_angle(degrees), own.direction)).0;
                b.shot_part_mut::<Rotated>(c.me).0 = true;
            }
        }
        self.base.tick(b, c, dt);
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
}
