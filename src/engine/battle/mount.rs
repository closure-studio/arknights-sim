//! Where units, their mount points and whatever a projectile flies to are.
use super::{BattleController, BattleError};
use crate::engine::{Fp, InstanceId, ObjectPtr, Tween};
use crate::entity::{Aim, Graphic, MountKind, MountSample, MountTrack, Pose};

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
    /// Unit.SetGraphicHolderHeightOffset 2BD1ED0. New offsets are absolute from the prefab,
    /// but a replacement tween starts at the last position written to the transform.
    pub(crate) fn set_graphic_holder_height(&mut self, id: InstanceId, offset: Fp, duration: Fp) {
        let unit = self.unit(id);
        let Some(Graphic::Animator {
            holder: (origin, _),
            ..
        }) = unit.body.as_ref().and_then(|body| body.graphic.as_ref())
        else {
            return;
        };
        let [x, y, z] = unit.holder_position.unwrap_or(*origin);
        let end = Fp::from_float(-origin[2]) + offset;
        if let Some(old) = unit.holder_tween {
            self.stop_tween(old);
        }
        // 2BD2658–275C, 2BD2890: keep local x/y and store the deterministic transform.
        let apply = move |b: &mut Self, height: Fp| {
            b.unit_mut(id).holder_position =
                Some([x, y, -height.as_float()].map(crate::math::round4));
        };
        if duration.above(Fp::from(0)) {
            let tween = Tween::new(Fp::from_float(-z), end, duration, apply)
                .ease_out_quad()
                .on_stop(move |b| b.unit_mut(id).holder_tween = None);
            let handle = self.start_tween(tween);
            self.unit_mut(id).holder_tween = Some(handle);
        } else {
            apply(self, end);
        }
    }

    // MountPoint.mapPositionV3 (29D32A8 → 296F394) goes through world space.
    fn mount(&self, id: InstanceId, kind: MountKind, [mut dx, mut dy, dz]: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = self.root_position(id);
        if self.is_enemy(id)
            && !matches!(
                self.unit(id).body.as_ref().and_then(|b| b.frame(kind)),
                Some(Graphic::Root)
            )
        {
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
        // 2BC8C98: FOOT always comes from the prefab, even after the cache is populated.
        if kind == MountKind(0) {
            return None;
        }
        let sample = self.unit(id).mount_sample.as_ref()?;
        Some((sample.clip.mounts.get(&kind)?, sample))
    }

    // 2705554–90 allocates missing points before 2706BC8 parents them to a skeleton.
    fn unparented_mount(&self, id: InstanceId, kind: MountKind) -> bool {
        let unit = self.unit(id);
        kind != MountKind(0)
            && unit.mount_sample.as_ref().is_none_or(|s| s.face.is_none())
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
            let point = unit
                .mesh_direction
                .and_then(|d| {
                    mesh.rotation
                        .as_ref()?
                        .get(&kind)
                        .map(|p| p[usize::from(d)])
                })
                .or_else(|| mesh.points.get(&kind).copied());
            if let (None, Some(point)) = (moved, point) {
                return Ok(point);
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

    /// MountPoint.faceTo 29D33DC: map-space Transform.up, without scale or translation.
    pub(crate) fn mount_face(&self, aim: &Aim) -> Option<[f32; 3]> {
        let (ptr, kind) = match *aim {
            Aim::Mount(ptr, kind) => (ptr, kind),
            Aim::FaceHit(ptr, _) => (ptr, MountKind::HIT),
            _ => return None,
        };
        let id = ptr.lock(self)?;
        let up = [0., 1., 0.];
        let unit = self.unit(id);
        if matches!(aim, Aim::Mount(..)) {
            if let Some(axis) = self.socket_axis(id, kind, up, false) {
                return Some(axis);
            }
        }
        // FOOT is the skeleton itself (26B3588); static points use their prefab parent.
        let frame = unit.body.as_ref().and_then(|body| match kind {
            MountKind(0) => body.graphic.as_ref(),
            _ => body.frame(kind),
        });
        Some(frame.map_or(up, |g| g.up(unit.pose())))
    }

    fn socket_axis(
        &self,
        id: InstanceId,
        kind: MountKind,
        v: [f32; 3],
        scaled: bool,
    ) -> Option<[f32; 3]> {
        if kind == MountKind::GROUND || self.unparented_mount(id, kind) {
            return Some(v);
        }
        let (track, sample) = self.baked_mount(id, kind)?;
        track.vector(
            (kind, sample.time, sample.face?, sample.from.as_ref()),
            self.unit(id).pose(),
            v,
            scaled,
        )
    }

    fn socket_vector(&self, aim: &Aim, v: [f32; 3], scaled: bool) -> Result<Option<[f32; 3]>, ()> {
        let Aim::Mount(ptr, kind) = *aim else {
            return Ok(None);
        };
        let Some(id) = ptr.lock(self) else {
            return Ok(None);
        };
        if let Some(axis) = self.socket_axis(id, kind, v, scaled) {
            return Ok(Some(axis));
        }
        let unit = self.unit(id);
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
    pub(crate) fn mount_vector(&self, aim: &Aim, v: [f32; 3]) -> Result<Option<[f32; 3]>, ()> {
        self.socket_vector(aim, v, true)
    }
    /// TransformDirection 2ED8C18: no scale, None only for an absent mount.
    pub(crate) fn mount_direction(&self, aim: &Aim, v: [f32; 3]) -> Result<Option<[f32; 3]>, ()> {
        self.socket_vector(aim, v, false)
    }
    /// 2ED58B0: read the transform, not the projectile's mapPositionV3.
    pub(crate) fn shot_world_position(&self, id: InstanceId) -> [f32; 3] {
        let (a, b) = self.stage().map.anchor();
        let [x, y, z] = self.shot(id).position;
        [x + a, y + b, z]
    }
    /// 2ED5EA0/2ED6904: tween writes world coordinates without movement rounding.
    pub(crate) fn set_shot_world_position(&mut self, id: InstanceId, [x, y, z]: [f32; 3]) {
        let (a, b) = self.stage().map.anchor();
        self.shot_mut(id).position = [x - a, y - b, z];
        self.moved_colliders(id);
    }

    /// A vanished target permits a cached position; an unreadable one does not.
    pub(crate) fn aim_point(&self, aim: &Aim) -> Result<Option<[f32; 3]>, ()> {
        Ok(match *aim {
            Aim::None => None,
            Aim::Unit(ptr) => ptr.lock(self).map(|id| self.root_position(id)),
            Aim::FaceHit(ptr, face) => {
                let Some(id) = ptr.lock(self) else {
                    return Ok(None);
                };
                let unit = self.unit(id);
                let body = unit.body.as_ref().expect("bound hit transform");
                let point = body
                    .hit
                    .as_ref()
                    .and_then(|hit| hit.points[face])
                    .expect("bound face");
                let at = body
                    .frame(MountKind::HIT)
                    .map_or(point, |frame| frame.point(point, unit.pose()));
                Some(self.mount(id, MountKind::HIT, at))
            }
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
                    self.mount(id, kind, self.mount_local(id, kind)?)
                })
            }
            Aim::Tile(tile) => Some(self.tile_point(tile)),
            Aim::Shot(ptr) => ptr.lock(self).map(|id| self.shot(id).position),
            Aim::Fixed(at) | Aim::Directed(at, _) => Some(at),
        })
    }
    /// 27B20E4 → 2BC5150 → 26A474C reads the active face, not GetMountPoint's bake (2BC8CAC).
    pub(crate) fn hit_mount(&self, id: InstanceId) -> Aim {
        let unit = self.unit(id);
        let Some(hit) = unit.body.as_ref().and_then(|body| body.hit.as_ref()) else {
            return self.aim_at(id, MountKind::HIT);
        };
        let face = hit.faces[unit.animation_face()];
        if hit.points[face].is_none() {
            return self.aim_at(id, MountKind(0));
        }
        Aim::FaceHit(ObjectPtr::new(self, id), face)
    }
    pub(crate) fn aim_at(&self, id: InstanceId, kind: MountKind) -> Aim {
        Aim::Mount(ObjectPtr::new(self, id), kind)
    }
}
