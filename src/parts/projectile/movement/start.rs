use super::{
    Advanced, Aim, BattleController, Call, EPS, Fp, Moving, PartRef, States, Vec3, difference,
    normalized,
};
use crate::engine::Tween;

#[derive(Debug)]
pub(crate) struct Amiya {
    pub s2: bool,
    pub distance: f32,
    pub z: f32,
    pub duration: Fp,
    pub time: f32,
}

impl Moving for Amiya {
    fn adjustable(&self) -> bool {
        false
    }
    fn state(&self, own: &mut States) {
        own.add(None::<f32>);
    }
    /// 2ED5634, 2ED5F44. S2 draws its visual phase even when the offset is zero.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        c.set_up(b, start, target)?;
        let me = c.me;
        let id = me.projectile;
        let random = if b.shot(id).only_graphic {
            BattleController::random_trivial
        } else {
            BattleController::random_imp
        };
        let (x, y) = random(b).vector2((1., 1.));
        let ([x, y, _], _) = normalized([x, y, 0.]);
        let [a, d, _] = b.shot_world_position(id);
        let [dx, dy, _] = b
            .mount_vector(start, [x * self.distance, y * self.distance, self.z])?
            .ok_or(())?;
        if self.s2 {
            random(b).range_float(0., std::f32::consts::TAU);
        }
        *b.shot_part_mut::<Option<f32>>(me) = None;
        // 29E3AB8 doesn't kill the tween. Its delegates still point to the same pooled component.
        let host = b.shot(id).host;
        let current = move |b: &BattleController| {
            if b.instance_uid(id) != 0 && b.is_projectile(id) && b.shot(id).host == host {
                return Some(id);
            }
            b.shots()
                .into_iter()
                .filter_map(|p| p.lock(b))
                .find(|&p| b.shot(p).host == host)
        };
        let time = self.time;
        let delta = [(a + dx) - a, (d + dy) - d];
        let tween = Tween::new(Fp::from(0), Fp::from(1), self.duration, move |b, t| {
            if let Some(id) = current(b) {
                let t = t.as_float().clamp(0., 1.);
                b.set_shot_world_position(id, [a + delta[0] * t, d + delta[1] * t, 0.]);
            }
        })
        .ease_out_expo()
        .on_stop(move |b| {
            if let Some(projectile) = current(b) {
                *b.shot_part_mut(PartRef { projectile, ..me }) = Some(time);
            }
        });
        b.start_tween(tween);
        Ok(())
    }
    /// 2ED5B04, 2ED6580. Check the last point before refreshing it. Only S2 reaches on timeout.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        c.turn(b);
        let Some(left) = *b.shot_part::<Option<f32>>(c.me) else {
            return;
        };
        let dt = dt.as_float();
        if !c.own(b).reached {
            if c.reaches(b) {
                c.stop(b);
                if self.s2 {
                    return;
                }
            }
            let Some(target) = c.trace_point(b) else {
                return;
            };
            let at = c.position(b);
            let (dir, length) = normalized(difference(target, at));
            let own = c.own_mut(b);
            own.target = target;
            own.direction = dir;
            c.place(
                b,
                [0, 1, 2].map(|i| at[i] + (length / left) * (dt * dir[i])),
            );
        } else if self.s2 {
            return;
        }
        *b.shot_part_mut(c.me) = Some((left - dt).max(0.));
        if left <= dt {
            if self.s2 {
                b.reach(c.me.projectile);
            }
            c.stop(b);
        }
    }
}

#[derive(Debug)]
pub(crate) struct Bombd {
    pub base: Advanced,
    pub time: f32,
    pub speed: f32,
}
#[derive(Clone, Default)]
struct Fall {
    left: f32,
    direction: Vec3,
}
impl Moving for Bombd {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Fall::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    /// 2ED8AC8. The launch socket rotates the fall, but doesn't scale it.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)?;
        let down = [0., -1., 0.];
        let direction = b
            .mount_direction(start, down)?
            .map_or(down, |v| normalized(v).0);
        *b.shot_part_mut(c.me) = Fall {
            left: self.time,
            direction,
        };
        Ok(())
    }
    /// 2ED8DB4. The last falling step is not split with AdvancedMovement.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let dt = dt.as_float();
        let fall = b.shot_part_mut::<Fall>(c.me);
        if fall.left > EPS {
            fall.left -= dt;
            let dir = fall.direction;
            let at = c.position(b);
            c.place(b, [0, 1, 2].map(|i| at[i] + dir[i] * (dt * self.speed)));
        } else {
            self.base.tick(b, c, Fp::from_float(dt));
        }
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
}
