use super::*;
use crate::engine::{Fp, Panel};
use crate::entity::Shot;
use crate::math::{norm, round4, within};

#[derive(Clone, Copy)]
pub(super) struct Projectile {
    source: u32,
    target: ObjectPtr,
    atk: Fp,
    shot: Shot,
    position: [f32; 3],
    destination: [f32; 3],
    time: Fp,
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
    fn hit_point(&self, id: InstanceId) -> [f32; 3] {
        let origin = self.root_position(id);
        let offset = self.unit(id).body.unwrap().hit;
        std::array::from_fn(|i| origin[i] + offset[i])
    }
    pub(in crate::engine) fn face_target(&mut self, owner: InstanceId, target: InstanceId) {
        let [x, y, _] = self.root_position(owner);
        let [a, b, _] = self.root_position(target);
        // Facing changes at cast, not launch, and never within 0.2 (Entity.FaceToTarget 27B67C4).
        if within((x, y), (a, b), 0.2) {
            return;
        }
        let (dx, dy) = (a - x, b - y);
        let enemy = self.is_enemy(owner);
        let u = self.unit_mut(owner);
        if enemy {
            return u.face((dx, dy));
        }
        // CharacterAnimator 26A5E8C, 26A60F0.
        if dx.abs() > 0.2 {
            u.left = dx < 0.;
        }
        let (x, y) = norm((dx, dy));
        if y.abs() > x.abs() + 0.25 {
            u.back = y > 0.;
        }
    }
    pub(in crate::engine) fn launch(&mut self, owner: InstanceId, target: InstanceId, shot: Shot) {
        let source = self.instance_uid(owner);
        let atk = Fp::from_raw(self.unit(owner).panel.0[Panel::ATK]);
        let [x, y, z] = self.root_position(owner);
        let unit = self.unit(owner);
        let [dx, dy, dz] = shot.muzzle[usize::from(unit.back)];
        let position = [if unit.left { x - dx } else { x + dx }, y + dy, z + dz].map(round4);
        let p = Projectile {
            source,
            target: ObjectPtr::new(self, target),
            atk,
            shot,
            position,
            destination: self.hit_point(target),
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
        let delta = |pos: [f32; 3]| {
            let [x, y, z] = std::array::from_fn(|i| p.destination[i] - pos[i]);
            let d = x * x + y * y;
            (if p.shot.tracks_height { d + z * z } else { d }, [x, y, z])
        };
        let (sq, d) = delta(p.position);
        let length = sq.sqrt();
        let h = dt.as_float();
        let speed = p.shot.speed;
        p.position = if length <= h * speed {
            p.destination
        } else {
            std::array::from_fn(|i| p.position[i] + (d[i] / length * h) * speed)
        }
        .map(round4);
        if delta(p.position).0 > 0.1 * 0.1 {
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
            self.damage(p.source, t, p.atk, p.shot.arts);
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
