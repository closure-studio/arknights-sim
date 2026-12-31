//! Act43sideMoveScaleBehaviour (cs 79970): the speed of a projectile within the filmed area.
use super::read::Row;
use crate::engine::{BattleController, Fp, projectile::ProjectilePart};
use crate::entity::{PartRef, States};
use crate::parts::env::shooting as film;
use crate::read::Result;
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
struct ShootingScale;
#[derive(Clone, Copy, Default)]
struct Scale {
    by: Fp,
    on: bool,
}

pub(in crate::parts) fn read(_: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(ShootingScale))
}

impl ShootingScale {
    // 2E96AE8 / 2E96904
    fn set(&self, b: &mut BattleController, me: PartRef, on: bool) {
        let own = b.shot_part_mut::<Scale>(me);
        if own.on == on {
            return;
        }
        own.on = on;
        let by = own.by;
        if on {
            b.add_move_scale(me.projectile, by);
        } else {
            b.remove_move_scale(me.projectile, by);
        }
    }
}
impl ProjectilePart for ShootingScale {
    fn init_state(&self, own: &mut States) {
        own.add(Scale::default());
    }
    // 2E967F0: the new scale is there before an old one is let go.
    fn born(&self, b: &mut BattleController, me: PartRef) {
        let by = film::area(b).map_or(Fp::from(1), |area| area.speed);
        b.shot_part_mut::<Scale>(me).by = by;
        self.set(b, me, false);
    }
    // 2E96994
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        if film::area(b).is_none() {
            return;
        }
        let [x, y, _] = b.shot(me.projectile).position;
        let on = film::lit(b, GridPosition::from_vector_position(x, y));
        self.set(b, me, on);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.set(b, me, false);
    }
}
