//! RotateAroundMovement: the transform moves in world space, not in rounded map coordinates.
use super::*;

#[derive(Debug)]
pub(crate) struct Orbit {
    pub speed: f32,
    pub clockwise: bool,
    /// Moving orbits project their direction onto this radius before each turn.
    pub moving: Option<f32>,
}
#[derive(Default, Clone)]
struct TurnState {
    speed: f32,
    initial: f32,
    end: f32,
    radius: f32,
    angle: f32,
    // RotateAround reads the last transform, without a world -> map -> world round trip.
    world: Vec3,
}

fn center(b: &BattleController, id: InstanceId, moving: bool) -> Option<Vec3> {
    let [x, y, z] = if moving {
        b.root_position(id)
    } else {
        b.tile_point(b.root_tile(id)?)
    };
    let (a, d) = b.stage().map.anchor();
    Some([x + a, y + d, z])
}
impl Moving for Orbit {
    fn state(&self, own: &mut States) {
        own.add(TurnState::default());
    }
    // 2EF15A8 / 2EF18E4: no zero-time movement in OnInitPose.
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        let initial = c.number(b, "default_radius", 0.);
        let end = c.number(b, "final_radius", 0.);
        let speed = c.number(b, "dynamic_spd", self.speed);
        let world = b.shot_world_position(c.me.projectile);
        let angle = c
            .target(b)
            .and_then(|id| center(b, id, false))
            .map_or(0., |at| {
                let [x, y, _] = difference(world, at);
                y.atan2(x)
            });
        *b.shot_part_mut(c.me) = TurnState {
            speed,
            initial,
            end,
            radius: initial,
            angle,
            world,
        };
    }
    // 2EF12A8
    fn born(&self, b: &mut BattleController, c: Call<'_>) {
        if let Some(id) = c.target(b).filter(|_| self.moving.is_some()) {
            let at = center(b, id, true).unwrap();
            c.own_mut(b).direction = difference(b.shot_world_position(c.me.projectile), at);
        }
    }
    // 2EF19AC / 9C9F320
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let Some(at) = c
            .target(b)
            .filter(|&id| b.alive(id))
            .and_then(|id| center(b, id, self.moving.is_some()))
        else {
            return c.stop(b);
        };
        let id = c.me.projectile;
        let state = b.shot_part_mut::<TurnState>(c.me);
        let step = state.speed * dt.as_float();
        if self.moving.is_none() && state.initial != 0. && state.end != 0. {
            // 2EF1FE0: the accumulator goes straight to cosf/sinf; only the comparison is FP.
            state.angle += step;
            if state.angle >= 360. {
                state.angle -= 360.;
            }
            state.radius = if Fp::from_float(state.initial - state.end) > Fp::from(0) {
                (state.radius - 0.01).max(state.end)
            } else {
                (state.radius + 0.01).min(state.end)
            };
            let (sin, cos) = state.angle.sin_cos();
            let to = [at[0] + state.radius * cos, at[1] + state.radius * sin, 0.];
            return b.set_shot_world_position(id, to);
        }
        let (from, degrees) = if let Some(radius) = self.moving {
            let dir = normalized(c.own(b).direction).0;
            (std::array::from_fn(|i| at[i] + dir[i] * radius), step)
        } else {
            (state.world, if self.clockwise { -step } else { step })
        };
        let (sin, cos) = (degrees.to_radians() * 0.5).sin_cos();
        let offset = rotate([0., 0., sin, cos], difference(from, at));
        let to = std::array::from_fn(|i| at[i] + offset[i]);
        b.shot_part_mut::<TurnState>(c.me).world = to;
        b.set_shot_world_position(id, to);
        if self.moving.is_some() {
            c.own_mut(b).direction = difference(to, at);
        }
    }
    // 2EF1948: even a forced arrival on timeout is inert.
    fn arrive(&self, _: &mut BattleController, _: Call<'_>) {}
}
