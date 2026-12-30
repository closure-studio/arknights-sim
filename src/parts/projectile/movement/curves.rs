//! Paracurve variants whose arrival and tick order differ from the ordinary flight.
use super::*;
use crate::engine::{OptionsData, TargetOptions};

#[derive(Debug)]
pub(in crate::parts) struct Brigid {
    pub base: Paracurve,
    pub options: Arc<OptionsData>,
}

#[derive(Clone, Default)]
struct Hold {
    options: Option<TargetOptions>,
    cached: Option<ObjectPtr>,
    elapsed: f32,
    delaying: bool,
    left: bool,
}

impl Moving for Brigid {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Hold::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)
    }
    // Init 2EDB7FC resets after base Init, not on Comeback's OnInit.
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.pose(b, c);
        let id = c.me.projectile;
        let options = b
            .shot_source(id)
            .map(|_| b.shot_options(id, self.options.clone()));
        *b.shot_part_mut(c.me) = Hold {
            options,
            ..Hold::default()
        };
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
    // 2EDB954 / 2EDB9E4: the hold includes the arrival tick. No delayed coroutine.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        Paracurve::advance(b, c, dt);
        let id = c.me.projectile;
        let after = b.shot_part::<Curve>(c.me).after;
        if c.reaches(b) {
            let hold = b.shot_part::<Hold>(c.me);
            if b.shot(id).stopped || after <= EPS || hold.left {
                c.stop(b);
                return;
            }
            if !hold.delaying {
                let cached = b.shot(id).trace;
                let hold = b.shot_part_mut::<Hold>(c.me);
                hold.cached = cached;
                hold.delaying = true;
                b.ensure_life(id, Fp::from_float(after), true);
            }
        }
        let hold = b.shot_part_mut::<Hold>(c.me);
        if !hold.delaying {
            return;
        }
        hold.elapsed += dt.as_float();
        let expired = hold.elapsed >= after;
        let hold = b.shot_part::<Hold>(c.me);
        let cached = hold.cached.and_then(|ptr| ptr.lock(b));
        // 2EDBDD4: losing the target can start the return before expiry.
        let miss = cached.is_none_or(|t| {
            !b.alive(t)
                || b.unit(t).disappeared
                || !hold.options.as_ref().is_some_and(|o| o.verify(b, t))
        });
        if (expired || miss) && self.base.comes_back && !b.shot_part::<Curve>(c.me).back {
            let hold = b.shot_part_mut::<Hold>(c.me);
            (hold.delaying, hold.left) = (false, true);
            self.base.go_back(b, c);
        } else if expired {
            c.stop(b);
            return;
        }
        // 2EDBCD8: even on the return tick follow GetMountPoint(HIT), without rounding.
        let Some(t) = cached.filter(|_| !b.shot(id).stopped) else {
            return;
        };
        if let Ok(Some(at)) = b.aim_point(&b.aim_at(t, MountKind::HIT)) {
            b.shot_mut(id).position = at;
            b.moved_colliders(id);
        }
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        c.stopped(b);
        b.shot_part_mut::<Hold>(c.me).cached = None;
    }
}

#[derive(Clone, Debug)]
pub(in crate::parts) struct BouncedCurve {
    pub base: Bounced,
    pub raise: f32,
    pub first_only: bool,
    pub fixed: bool,
}
impl Moving for BouncedCurve {
    fn bounces(&self) -> bool {
        true
    }
    // 2E9C49C / 2EDA244: a movement with comeback skips _StopProjectile even without a delay.
    fn end_bounce(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        let base = &self.base.base;
        if !base.comes_back {
            return false;
        }
        // 2EDA2C0: restore the launch speed before Comeback applies its scale.
        Advanced::own(b, c.me).speed = b.shot_part::<Bounce>(c.me).origin_speed;
        let after = b.shot_part::<Moved>(c.me).after;
        if !b.shot(c.me.projectile).stopped && after.above(Fp::from(0)) {
            b.ensure_life(c.me.projectile, after, base.untrace);
            if !base.once || !std::mem::replace(&mut Advanced::own(b, c.me).waited, true) {
                base.end_later(b, c, self.clone());
            }
        }
        true
    }
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Curve::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    // 2EDAB90: each segment has its own apex, even after a zero-height first hop.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)?;
        let own = c.own_mut(b);
        let delta = difference(own.target, own.origin);
        own.direction = normalized(delta).0;
        let (oz, tz) = (own.origin[2], own.target[2]);
        let distance = length([delta[0], delta[1], 0.]);
        let raise = if self.first_only && b.shot_part::<Bounce>(c.me).first {
            0.
        } else {
            self.raise.min(distance)
        };
        let speed = b.shot_part::<Moved>(c.me).speed;
        let gravity = Paracurve::gravity(distance / speed, raise, oz, tz);
        *b.shot_part_mut(c.me) = Curve {
            speed,
            gravity,
            velocity: (2. * raise * gravity).sqrt(),
            ..Curve::default()
        };
        Ok(())
    }
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        Paracurve::next(b, c, 0.033, true);
        c.turn(b);
    }
    // 2EDB4B8: unfixed runs AdvancedMovement first, then takes an additional step.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let step = dt.as_float();
        let own = Paracurve::own(b, c.me);
        own.velocity -= step * own.gravity;
        if !self.fixed {
            self.base.tick(b, c, dt);
        }
        if !c.own(b).reached {
            Paracurve::own(b, c.me).speed = b.shot_part::<Moved>(c.me).speed;
            if let Some(next) = Paracurve::next(b, c, step, false) {
                c.place(b, next);
            }
        }
        if self.fixed {
            c.turn(b);
            b.shot_part_mut::<Bounce>(c.me).waits = false;
            self.check(b, c);
        }
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        if b.shot_part::<Moved>(c.me).back {
            self.base.base.check(b, c);
        } else {
            self.base.check(b, c);
        }
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        if !self.fixed {
            return self.base.arrives(b, c);
        }
        // 2EDB704 checks only the plane.
        let arrived = near_flat(c.own(b).target, c.position(b));
        if arrived {
            self.arrive(b, c);
        }
        arrived
    }
    fn arrive(&self, b: &mut BattleController, c: Call<'_>) {
        if b.shot_part::<Moved>(c.me).back {
            c.arrive(b);
        } else {
            self.base.arrive(b, c);
        }
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.stopped(b, c);
    }
}
