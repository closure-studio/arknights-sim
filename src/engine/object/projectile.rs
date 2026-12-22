use super::*;
use crate::engine::{Fp, Panel};
use crate::entity::Shot;
use crate::math::{EPS, round4};

#[derive(Clone, Copy)]
pub(super) struct Projectile {
    source: u32,
    target: ObjectPtr,
    atk: Fp,
    speed: f32,
    arts: bool,
    arc: Option<ArcMotion>,
    position: [f32; 3],
    destination: [f32; 3],
    time: Fp,
}
#[derive(Clone, Copy)]
struct ArcMotion {
    velocity: f32,
    gravity: f32,
    descending: bool,
}

fn xy_squared([x, y, _]: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = x - b[0];
    let dy = y - b[1];
    dx * dx + dy * dy
}

impl ArcMotion {
    // ParacurveMovement.OnInit (2EEDDB0, 2EEDFA4): unrounded mount positions.
    fn new(shot: &Shot, start: [f32; 3], end: [f32; 3]) -> Option<Self> {
        let arc = shot.arc?;
        let distance = xy_squared(start, end).sqrt();
        let raise = if distance > arc.threshold + EPS {
            arc.raise
        } else {
            0.
        };
        let t = distance / shot.speed;
        let gravity = if t < 0.05 {
            0.
        } else {
            let drop = (raise - start[2] + end[2]).max(0.);
            2. * (raise + drop + 2. * (raise * drop).sqrt()) / (t * t)
        };
        Some(Self {
            velocity: (2. * raise * gravity).sqrt(),
            gravity,
            descending: false,
        })
    }

    // 2EEF164, 2EEF3A4, 2EEF54C: retime the descent before updating velocity.
    fn advance(&mut self, [x, y, z]: [f32; 3], end: [f32; 3], speed: f32, dt: f32) -> f32 {
        self.descending |= self.velocity <= 0.;
        let dz = self.velocity * dt;
        let z = if self.descending && (end[2] - z).abs() <= dz.abs() {
            end[2]
        } else {
            z - dz
        };
        if self.descending {
            let t = (xy_squared([x, y, z], end).sqrt() / speed).max(0.01);
            self.gravity = 2. * (end[2] - z + t * self.velocity) / (t * t);
        }
        self.velocity -= dt * self.gravity;
        z
    }
}
impl BattleController {
    fn root_position(&self, id: InstanceId) -> [f32; 3] {
        if self.is_enemy(id) {
            let (x, y) = self.enemy(id).map_position();
            [x, y, 0.]
        } else {
            let c = self.character(id);
            let (x, y) = c.tile.center();
            [x, y, -c.height]
        }
    }
    // MountPoint.mapPositionV3 (29D32A8 → 296F394) goes through world space.
    fn mount(&self, id: InstanceId, [mut dx, mut dy, dz]: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = self.root_position(id);
        if self.is_enemy(id) {
            let holder = self.enemy(id).holder;
            dx += holder.0;
            dy += holder.1;
        }
        let (a, b) = self.game().unwrap().stage().map.anchor();
        [(dx + x) + a - a, (dy + y) + b - b, dz + z]
    }
    fn hit_point(&self, id: InstanceId) -> [f32; 3] {
        self.mount(id, self.unit(id).body.unwrap().hit)
    }
    pub(in crate::engine) fn face_target(&mut self, owner: InstanceId, target: InstanceId) {
        let [x, y, _] = self.root_position(owner);
        let [a, b, _] = self.root_position(target);
        // CharacterAnimator 26A5E8C, 26A60F0: facing changes at cast, not launch.
        let (dx, dy) = (a - x, b - y);
        let u = self.unit_mut(owner);
        if dx.abs() > 0.2 {
            u.left = dx < 0.;
        }
        let (x, y) = crate::math::norm((dx, dy));
        if y.abs() > x.abs() + 0.25 {
            u.back = y > 0.;
        }
    }
    pub(in crate::engine) fn launch(&mut self, owner: InstanceId, target: InstanceId, shot: Shot) {
        let source = self.instance_uid(owner);
        let atk = Fp::from_raw(self.unit(owner).panel.0[Panel::ATK]);
        let unit = self.unit(owner);
        let muzzle = self.mount(
            owner,
            shot.muzzle[usize::from(unit.back)][usize::from(unit.left)],
        );
        let position = muzzle.map(round4);
        let destination = self.hit_point(target);
        let p = Projectile {
            source,
            target: ObjectPtr::new(self, target),
            atk,
            speed: shot.speed,
            arts: shot.arts,
            arc: ArcMotion::new(&shot, muzzle, destination),
            position,
            destination,
            time: Fp::from(0),
        };
        let id = self.allocate(PlayerSide::Default, None);
        let uid = self.instance_uid(id);
        self.record(Event::Allocate { uid });
        self.born(id, |b, id| {
            b.object_manager.instances[id.0].payload = Payload::Projectile(p)
        });
        if self.trace().is_some() {
            self.record(Event::Launch {
                uid,
                source,
                key: shot.key.into(),
            });
        }
    }
    pub(super) fn fly(&mut self, id: InstanceId, mut p: Projectile) {
        let uid = self.instance_uid(id);
        let dt = self.delta_play_time_fp();
        p.time = p.time + dt;
        let time = p.time.raw_value();
        let target = p.target.lock(self);
        if let Some(t) = target {
            p.destination = self.hit_point(t);
        }
        // ParacurveMovement (2EEF070) advances and checks XY; AdvancedMovement (2ED0768) uses XYZ.
        let end = p.destination;
        let straight = p.arc.is_none();
        let squared = |pos: [f32; 3]| {
            let d = xy_squared(pos, end);
            let dz = end[2] - pos[2];
            if straight { d + dz * dz } else { d }
        };
        let length = squared(p.position).sqrt();
        let h = dt.as_float();
        let step = |i: usize| {
            let pos = p.position[i];
            if length <= h * p.speed {
                end[i]
            } else if length > EPS {
                pos + ((end[i] - pos) / length * h) * p.speed
            } else {
                pos
            }
        };
        let (x, y) = (step(0), step(1));
        let z = match &mut p.arc {
            Some(arc) => arc.advance([x, y, p.position[2]], end, p.speed, h),
            None => step(2),
        };
        p.position = [x, y, z].map(round4);
        if squared(p.position) > 0.1 * 0.1 {
            self.object_manager.instances[id.0].payload = Payload::Projectile(p);
            self.record(Event::Fly {
                uid,
                time,
                position: (p.position[0].to_bits(), p.position[1].to_bits()),
            });
            return;
        }
        self.record(Event::ProjReached { uid });
        let hit = target.filter(|&t| self.valid_target(t));
        if let Some(t) = hit {
            self.damage(p.source, t, p.atk, p.arts);
        }
        self.record(Event::ProjStop { uid });
        self.record(Event::ProjRecycle { uid });
        self.recycle_slot(id);
        if let Some(t) = hit {
            self.record(Event::Impact {
                uid,
                target: self.instance_uid(t),
                force: 1,
                result: 1,
            });
        }
        self.record(Event::FlyEnd { uid, time });
    }
}
