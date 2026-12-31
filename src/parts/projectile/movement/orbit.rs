//! RotateAroundMovement: Transform.position reads the projectile's local position through the map anchor.
use super::*;

// libunity 10CAD0: divide by 360 before multiplying by 2π, not by a degrees-to-radians constant.
pub(in crate::parts) fn half_angle(degrees: f32) -> (f32, f32) {
    (degrees / 360. * 2. * std::f32::consts::PI * 0.5).sin_cos()
}

// Quaternion * Vector3 (9C874A8) about Z forms the diagonal before multiplying the point.
pub(in crate::parts) fn rotate_z((z, w): (f32, f32), [x, y, depth]: Vec3) -> Vec3 {
    let diagonal = 1. - z * (z + z);
    let cross = w * (z + z);
    [diagonal * x - cross * y, cross * x + diagonal * y, depth]
}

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
    accumulated: f32,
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
            accumulated: 0.,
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
        // 2EF1EC8: clockwise only changes the transform's sign.
        state.accumulated += step;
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
        let degrees = if let Some(radius) = self.moving {
            let dir = normalized(c.own(b).direction).0;
            b.set_shot_world_position(id, std::array::from_fn(|i| at[i] + dir[i] * radius));
            step
        } else if self.clockwise {
            -step
        } else {
            step
        };
        // 9C9F354 / 2EF1D74: each transform read goes through localPosition again.
        let offset = rotate_z(
            half_angle(degrees),
            difference(b.shot_world_position(id), at),
        );
        b.set_shot_world_position(id, std::array::from_fn(|i| at[i] + offset[i]));
        if self.moving.is_some() {
            c.own_mut(b).direction = difference(b.shot_world_position(id), at);
        }
    }
    // 2EF1948: even a forced arrival on timeout is inert.
    fn arrive(&self, _: &mut BattleController, _: Call<'_>) {}
}

#[derive(Debug)]
pub(in crate::parts) struct SlowDown {
    pub factor: f32,
    pub limit: f32,
}
#[derive(Clone, Copy, Default)]
struct SlowState {
    orbit: usize,
    aura: usize,
    slowed: bool,
}
impl ProjectilePart for SlowDown {
    fn init_state(&self, own: &mut States) {
        own.add(SlowState::default());
    }
    // 2EACC8C
    fn born(&self, b: &mut BattleController, me: PartRef) {
        let parts = &b.shot(me.projectile).data.parts;
        let index = |name| {
            parts
                .iter()
                .position(|(key, _)| *key == name)
                .expect("checked on load")
        };
        *b.shot_part_mut(me) = SlowState {
            orbit: index("RotateAroundMovement"),
            aura: index("AuraHitBehaviour"),
            slowed: false,
        };
    }
    // 2EACD7C: Stop does not short-circuit the target transition.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let state = *b.shot_part::<SlowState>(me);
        let orbit = PartRef {
            index: state.orbit,
            ..me
        };
        if b.shot_part::<TurnState>(orbit).accumulated > self.limit {
            b.stop_shot(me.projectile);
        }
        let slowed = crate::parts::projectile::aura::AuraHit::occupied(
            b,
            PartRef {
                index: state.aura,
                ..me
            },
        );
        if slowed != state.slowed {
            let speed = &mut b.shot_part_mut::<TurnState>(orbit).speed;
            if slowed {
                *speed *= self.factor;
            } else {
                *speed /= self.factor;
            }
            b.shot_part_mut::<SlowState>(me).slowed = slowed;
        }
    }
    // 2EACF24 / 2B604C4
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        use crate::entity::{Character, StateMachine};
        let Some(id) = b
            .shot_source(me.projectile)
            .filter(|&id| b.is_character(id) && b.has_skill(id) && b.skill_affecting(id))
        else {
            return;
        };
        b.interrupt_skill(id);
        let a = b.main_skill(id);
        b.stop_affect(&a);
        b.reset_cooldown(&a, false);
        if b.character(id).state() == Character::SKILL {
            b.request_state(id, StateMachine::DEFAULT);
        }
    }
}
