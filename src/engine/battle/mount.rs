//! Where units, their mount points and whatever a projectile flies to are.
use super::{BattleController, BattleError};
use crate::engine::{InstanceId, ObjectPtr};
use crate::entity::{Aim, MountKind, MountSample, MountTrack, Pose};
use crate::stage::GridPosition;

impl BattleController {
    /// Entity.mapPositionV3.
    pub(crate) fn root_position(&self, id: InstanceId) -> [f32; 3] {
        if self.is_enemy(id) {
            let (x, y) = self.enemy(id).map_position();
            [x, y, -self.enemy(id).high]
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
            // extraSpineControl, the parent of its graphic, moves all of its points.
            let spine = self.enemy(id).height.spine;
            return self.through_world([dx + x + spine[0], dy + y + spine[1], dz + z + spine[2]]);
        }
        self.through_world([dx + x, dy + y, dz + z])
    }
    pub(super) fn through_world(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let (a, b) = self.game().unwrap().stage().map.anchor();
        [x + a - a, y + b - b, z]
    }
    #[cfg(test)]
    pub(crate) fn mount_point(&self, id: InstanceId, kind: MountKind) -> [f32; 3] {
        self.aim_point(&self.aim_at(id, kind)).unwrap().unwrap()
    }

    fn baked_mount(&self, id: InstanceId, kind: MountKind) -> Option<(&MountTrack, &MountSample)> {
        let sample = self.unit(id).mount_sample.as_ref()?;
        Some((sample.clip.mounts.get(&kind)?, sample))
    }

    // 2705554–90 allocates missing points before 2706BC8 parents them to a skeleton.
    fn unparented_mount(&self, id: InstanceId, kind: MountKind) -> bool {
        let unit = self.unit(id);
        unit.mount_sample.as_ref().is_none_or(|s| s.face.is_none())
            && (self.baked_mount(id, kind).is_some()
                || unit
                    .playback
                    .as_ref()
                    .is_some_and(|p| p.clip.mounts.contains_key(&kind)))
    }

    /// Unit.GetMountPoint 2BC8BC4, 2705D84. Also used for the enemy's steering foot.
    pub(super) fn mount_local(&self, id: InstanceId, kind: MountKind) -> Result<[f32; 3], ()> {
        let unit = self.unit(id);
        if let Some(mesh) = unit.clips.mesh() {
            let moved = unit.moved.get(&kind);
            if let (None, Some(point)) = (moved, mesh.points.get(&kind)) {
                return Ok(*point);
            }
            let mount = match kind.0 {
                0 => "FOOT".into(),
                1 => "HIT".into(),
                2 => "MUZZLE".into(),
                3 => "HEAD".into(),
                4 => "UI".into(),
                k => format!("SPECIAL_{}", k - if k < 7 { 5 } else { 6 }),
            };
            self.refuse_action(BattleError::Mount {
                frame: self.fixed_frame_cnt(),
                unit: self.unit_key(id).into(),
                uid: self.instance_uid(id),
                mount,
                clip: moved
                    .cloned()
                    .unwrap_or_else(|| "missing prefab transform".into()),
            });
            return Err(());
        }
        let pose = unit.pose();
        let baked = self.baked_mount(id, kind).and_then(|(track, sample)| {
            let face = sample.face?;
            if let Some(from) = &sample.from {
                return track.mixed_point(kind, sample.time, pose, from);
            }
            // Without a matching clip a turn keeps the previous cache until OnUpdate (26B4474).
            let sampled = Pose {
                back: face == 1,
                ..pose
            };
            track.point(sample.time, sampled, face == 2)
        });
        let still = || {
            let body = unit.body.as_ref()?;
            let points = (*body.mounts.get(usize::from(kind.0))?)?;
            let point = points[usize::from(pose.back)];
            let frame = body.frame(kind);
            Some(frame.map_or(point, |frame| frame.point(point, pose)))
        };
        Ok(baked.or_else(still).unwrap_or([0.; 3]))
    }

    fn socket_vector(&self, aim: &Aim, v: [f32; 3], scaled: bool) -> Result<Option<[f32; 3]>, ()> {
        let Aim::Mount(ptr, kind) = *aim else {
            return Ok(None);
        };
        let Some(id) = ptr.lock(self) else {
            return Ok(None);
        };
        if kind == MountKind::GROUND || self.unparented_mount(id, kind) {
            return Ok(Some(v));
        }
        let unit = self.unit(id);
        let pose = unit.pose();
        if let Some(v) = self.baked_mount(id, kind).and_then(|(track, sample)| {
            track.vector(
                (kind, sample.time, sample.face?, sample.from.as_ref()),
                pose,
                v,
                scaled,
            )
        }) {
            return Ok(Some(v));
        }
        self.refuse_action(BattleError::Mount {
            frame: self.fixed_frame_cnt(),
            unit: self.unit_key(id).into(),
            uid: self.instance_uid(id),
            mount: format!("{} TRS", kind.0),
            clip: unit
                .playback
                .as_ref()
                .map_or_else(|| "missing bake".into(), |p| p.face.name.clone()),
        });
        Err(())
    }
    /// TransformVector 2ED58E0/2ED61F8 includes socket and parent scales.
    #[allow(dead_code, reason = "W3 x1 movement")]
    pub(crate) fn mount_vector(&self, aim: &Aim, v: [f32; 3]) -> Result<Option<[f32; 3]>, ()> {
        self.socket_vector(aim, v, true)
    }
    /// TransformDirection 2ED8C18: no scale, None only for an absent mount.
    #[allow(dead_code, reason = "W3 x2 movement")]
    pub(crate) fn mount_direction(&self, aim: &Aim, v: [f32; 3]) -> Result<Option<[f32; 3]>, ()> {
        self.socket_vector(aim, v, false)
    }
    /// 2ED58B0: read the transform, not the projectile's mapPositionV3.
    #[allow(dead_code, reason = "W3 x1 movement")]
    pub(crate) fn shot_world_position(&self, id: InstanceId) -> [f32; 3] {
        let (a, b) = self.stage().map.anchor();
        let [x, y, z] = self.shot(id).position;
        [x + a, y + b, z]
    }
    /// 2ED5EA0/2ED6904: tween writes world coordinates without movement rounding.
    #[allow(dead_code, reason = "W3 x1 movement")]
    pub(crate) fn set_shot_world_position(&mut self, id: InstanceId, [x, y, z]: [f32; 3]) {
        let (a, b) = self.stage().map.anchor();
        self.shot_mut(id).position = [x - a, y - b, z];
        self.moved_colliders(id);
    }

    /// Tile.mapPositionV3.
    pub(crate) fn tile_point(&self, tile: GridPosition) -> [f32; 3] {
        let game = self.game().expect("units exist only in a game");
        let (x, y) = tile.center();
        if !self.on_map(tile) {
            return [x, y, 0.];
        }
        let cell = self.tile(tile);
        [
            x,
            y,
            cell.overlap_height.map_or(
                if cell.highland {
                    -game.run.highland
                } else {
                    0.
                },
                |h| -h,
            ),
        ]
    }

    /// A vanished target permits a cached position; an unreadable one does not.
    pub(crate) fn aim_point(&self, aim: &Aim) -> Result<Option<[f32; 3]>, ()> {
        Ok(match *aim {
            Aim::None => None,
            Aim::Unit(ptr) => ptr.lock(self).map(|id| self.root_position(id)),
            Aim::Mount(ptr, kind) => {
                let Some(id) = ptr.lock(self) else {
                    return Ok(None);
                };
                // 27B6EE0 uses the unit itself, without its graphic.
                Some(if kind == MountKind::GROUND {
                    self.through_world(self.root_position(id))
                } else if self.unparented_mount(id, kind) {
                    let (x, y) = self.stage().map.anchor();
                    [-x, -y, 0.]
                } else {
                    self.mount(id, self.mount_local(id, kind)?)
                })
            }
            Aim::Tile(tile) => Some(self.tile_point(tile)),
            Aim::Shot(ptr) => ptr.lock(self).map(|id| self.shot(id).position),
            Aim::Fixed(at) | Aim::Directed(at, _) => Some(at),
        })
    }
    pub(crate) fn aim_at(&self, id: InstanceId, kind: MountKind) -> Aim {
        Aim::Mount(ObjectPtr::new(self, id), kind)
    }
}
