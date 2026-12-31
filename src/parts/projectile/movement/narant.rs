//! The boomerangs of char_4138_narant.
use super::*;
use crate::engine::PeriodicTimer;
use crate::engine::projectile::Scaling;
use crate::parts::projectile::hit::{Dealing, Hit};

/// _CalculateNextPosition 2EEADF8, 2EEBDEC. The offset of the body in the second only shows.
fn next(b: &mut BattleController, c: Call<'_>, dt: f32, speed: f32) -> Option<Vec3> {
    let target = c.top.trace_point(b, c)?;
    c.own_mut(b).target = target;
    let [x, y, z] = c.position(b);
    let (dx, dy) = (target[0] - x, target[1] - y);
    let long = (dx * dx + dy * dy).sqrt();
    let next = if long <= speed * dt {
        [target[0], target[1], z]
    } else if long <= EPS {
        [x, y, z]
    } else {
        [x + dx / long * dt * speed, y + dy / long * dt * speed, z]
    };
    let way = difference(next, [x, y, z]);
    // IsAlmostZero 2BFF1E0 asks each axis: after so short a last step it has no direction.
    let still = way.iter().all(|v| v.abs() <= 0.01);
    c.own_mut(b).direction = if still { [0.; 3] } else { normalized(way).0 };
    Some(next)
}

/// NarantS2Movement (cs 698570): to the target, on past it for a time, and back.
#[derive(Debug)]
pub(in crate::parts) struct Overshoot {
    pub base: Advanced,
    pub time: f32,
    pub time_key: String,
    pub speed: f32,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Leg {
    #[default]
    Normal,
    Ahead,
    Comeback,
}
#[derive(Clone)]
struct Overshot {
    leg: Leg,
    timer: PeriodicTimer,
}
impl Moving for Overshoot {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Overshot {
            leg: Leg::Normal,
            timer: PeriodicTimer::new(Fp::from(0)),
        });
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
    /// Init 2EEA8B8 resets the leg only after the base: the pose still sees that of the last flight.
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        self.tick(b, c, Fp::from(0));
        let time = Fp::from_float(c.number(b, &self.time_key, self.time));
        *b.shot_part_mut(c.me) = Overshot {
            leg: Leg::Normal,
            timer: PeriodicTimer::new(time),
        };
    }
    /// 2EEABCC.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let step = dt.as_float();
        match b.shot_part::<Overshot>(c.me).leg {
            Leg::Normal => {
                let speed = b.shot_part::<Moved>(c.me).speed;
                let Some(next) = next(b, c, step, speed) else {
                    return;
                };
                c.place(b, next);
                c.turn(b);
                c.top.check(b, c);
            }
            Leg::Ahead => {
                let (at, way) = (c.position(b), c.own(b).direction);
                c.place(b, [0, 1, 2].map(|i| at[i] + self.speed * (step * way[i])));
                let own = b.shot_part_mut::<Overshot>(c.me);
                own.timer.update(dt);
                if own.timer.ready() {
                    own.leg = Leg::Comeback;
                    Returning::switch(b, c.me.projectile);
                    self.base.go_back(b, c);
                }
            }
            Leg::Comeback => self.base.tick(b, c, dt),
        }
    }
    /// 2EEB450, whose first arrival only begins the next leg.
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        let leg = b.shot_part::<Overshot>(c.me).leg;
        if !c.reaches(b) || b.instance_uid(c.me.projectile) == 0 {
            return;
        }
        if leg == Leg::Normal {
            let own = b.shot_part_mut::<Overshot>(c.me);
            own.leg = Leg::Ahead;
            own.timer.restart();
        } else {
            c.stop(b);
        }
    }
    /// 2EEB4F8.
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        arrives_flat(b, c)
    }
}
fn arrives_flat(b: &mut BattleController, c: Call<'_>) -> bool {
    let arrived = near_flat(c.own(b).target, c.position(b));
    if arrived {
        c.top.arrive(b, c);
    }
    arrived
}

/// NarantS2HitBehaviour (cs 698540): it hits only on the way back.
#[derive(Debug)]
pub(in crate::parts) struct Returning {
    pub scale_key: String,
}
#[derive(Clone, Default)]
struct Returned {
    active: bool,
    scale: f32,
}
impl Returning {
    /// SwitchToComebackState 2EAFAC4 of the first such part of the projectile (2EEA9A8).
    fn switch(b: &mut BattleController, id: InstanceId) {
        let mut parts = b.shot(id).data.parts.iter();
        let Some(index) = parts.position(|(name, _)| *name == "NarantS2HitBehaviour") else {
            return;
        };
        let me = PartRef {
            projectile: id,
            index,
        };
        b.shot_mut(id).hits.clear();
        let scale = Fp::from_float(b.shot_part::<Returned>(me).scale);
        let how = Scaling {
            element: false,
            overwrite: true,
            once: true,
        };
        b.scale_damage(id, scale, how);
        b.shot_part_mut::<Returned>(me).active = true;
    }
}
impl Dealing for Returning {
    fn state(&self, own: &mut States) {
        own.add(Returned::default());
    }
    /// 2EAF944.
    fn init(&self, b: &mut BattleController, me: PartRef) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let scale = board.number(&self.scale_key).unwrap_or(1.);
        *b.shot_part_mut(me) = Returned {
            active: false,
            scale,
        };
    }
    /// 2EAFBC0.
    fn stays(&self) -> bool {
        true
    }
    /// 2EAFA20.
    fn deal(&self, b: &mut BattleController, hit: &Hit, me: PartRef, target: InstanceId) {
        if b.shot_part::<Returned>(me).active {
            hit.deal(b, me, target);
        }
    }
}

/// NarantS3Movement (cs 698650): the flight of ParacurveMovement without its height.
#[derive(Clone, Debug)]
pub(in crate::parts) struct Boomerang(pub Paracurve);
impl Moving for Boomerang {
    fn state(&self, own: &mut States) {
        self.0.state(own);
    }
    /// 2EEB9C8.
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.0.reset(b, c);
    }
    /// 2EEBA7C.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.0.set_up(b, c, start, target)
    }
    /// 2EEBD6C.
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        let speed = b.shot_part::<Curve>(c.me).speed;
        next(b, c, 0.033, speed);
        c.turn(b);
    }
    /// 2EEC304.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        if c.own(b).reached {
            return;
        }
        let speed = b.shot_part::<Curve>(c.me).speed;
        let Some(next) = next(b, c, dt.as_float(), speed) else {
            return;
        };
        c.place(b, next);
        c.turn(b);
        // 2EEC4C8: a hit on arrival can have ended it.
        if c.reaches(b) && b.instance_uid(c.me.projectile) != 0 {
            self.0.check(b, c, self.clone());
        }
    }
    /// 2EECB2C.
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        arrives_flat(b, c)
    }
}
