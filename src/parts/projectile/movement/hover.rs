//! HoveringInPlaceMovement (cs 592141): half a small circle away from where it is, then round and round that place.
use super::*;

#[derive(Debug)]
pub(crate) struct Hover {
    pub speed: f32,
    pub radius: f32,
    /// `_initKeepLastDirection`
    pub keeps: bool,
}
#[derive(Clone, Default)]
struct Circling {
    speed: f32,
    radius: f32,
    /// None until its first step, 2EE350C.
    path: Option<Path>,
}
#[derive(Clone, Copy)]
struct Path {
    /// The angles on the half circle and on the circle.
    half: f32,
    full: f32,
    angular: f32,
    half_time: f32,
    spent: f32,
    half_center: Vec3,
    /// m_circleCenter, which is where it began.
    center: Vec3,
    previous: Vec3,
    circles: bool,
}

/// SetInitState 2EE350C.
pub(super) fn restart(b: &mut BattleController, me: PartRef) {
    b.shot_part_mut::<Circling>(me).path = None;
}

impl Hover {
    /// 2EE3220
    fn begin(&self, own: &Circling, at: Vec3, direction: Vec3) -> Path {
        use std::f32::consts::{FRAC_PI_2, PI};
        let full = if self.keeps {
            let [x, y, _] = direction.map(f64::from);
            y.atan2(x) as f32 + FRAC_PI_2
        } else {
            0.
        };
        let (sin, cos) = full.sin_cos();
        let angular = (own.speed + own.speed) / own.radius;
        let [x, y, z] = at;
        Path {
            half: full + PI,
            full,
            angular,
            half_time: PI / angular,
            spent: 0.,
            half_center: [
                (x + (x + cos * own.radius)) * 0.5,
                (y + (y + sin * own.radius)) * 0.5,
                z,
            ],
            center: at,
            previous: at,
            circles: false,
        }
    }
}
impl Moving for Hover {
    fn state(&self, own: &mut States) {
        own.add(Circling::default());
    }
    /// 2EE2FB4
    fn ready(&self, b: &mut BattleController, c: Call<'_>) {
        let speed = c.number(b, "projectile_move_speed", self.speed);
        let radius = c.number(b, "range_radius", self.radius);
        *b.shot_part_mut(c.me) = Circling {
            speed,
            radius,
            path: None,
        };
    }
    /// 2EE30EC
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let step = dt.as_float();
        if step.abs() <= EPS {
            return;
        }
        let own = b.shot_part::<Circling>(c.me).clone();
        let begin = || self.begin(&own, c.position(b), c.own(b).direction);
        let mut path = own.path.unwrap_or_else(begin);
        path.spent += step;
        if !path.circles && path.spent > path.half_time {
            path.circles = true;
            path.angular = own.speed / own.radius;
        }
        let [x, y] = if path.circles {
            path.full += step * path.angular;
            let (sin, cos) = path.full.sin_cos();
            let [x, y, _] = path.center;
            [x + cos * own.radius, y + sin * own.radius]
        } else {
            path.half += step * path.angular;
            let (sin, cos) = path.half.sin_cos();
            let [x, y, _] = path.half_center;
            [x + cos * own.radius * 0.5, y + sin * own.radius * 0.5]
        };
        let at = [x, y, path.center[2]];
        c.own_mut(b).direction = normalized(difference(at, path.previous)).0;
        path.previous = at;
        b.shot_part_mut::<Circling>(c.me).path = Some(path);
        c.place(b, at);
        c.turn(b);
    }
}
