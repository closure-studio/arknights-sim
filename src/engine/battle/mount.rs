//! Where units, their mount points and whatever a projectile flies to are.
use super::BattleController;
use crate::engine::{InstanceId, ObjectPtr};
use crate::entity::{Aim, MountKind};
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
    fn through_world(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let (a, b) = self.game().unwrap().stage().map.anchor();
        [x + a - a, y + b - b, z]
    }
    /// Unit.GetMountPoint 2BC8BC4, 2705D84: the cached local point follows the current graphic.
    /// GROUND is the unit itself, without its graphic (27B6EE0).
    pub(crate) fn mount_point(&self, id: InstanceId, kind: MountKind) -> [f32; 3] {
        if kind == MountKind::GROUND {
            return self.through_world(self.root_position(id));
        }
        let unit = self.unit(id);
        let pose = unit.pose();
        // shortcut: before the first refresh use playback, not pooled points or origin (2708024), until recorded.
        let sample = unit
            .mount_sample
            .as_ref()
            .map(|s| (&s.clip, s.time, s.from.as_ref()))
            .or_else(|| unit.playback.as_ref().map(|p| (&p.clip, p.elapsed, None)));
        let baked = sample.and_then(|(clip, time, from)| {
            let track = clip.mounts.get(&kind)?;
            let Some(from) = from else {
                return track.point(time, pose, unit.animation_face() == 2);
            };
            track.mixed(kind, time, pose, from)
        });
        let still = || {
            let body = unit.body.as_ref()?;
            let points = (*body.mounts.get(usize::from(kind.0))?)?;
            let point = points[usize::from(pose.back)];
            let frame = body.frame(kind);
            Some(frame.map_or(point, |frame| frame.point(point, pose)))
        };
        self.mount(id, baked.or_else(still).unwrap_or([0.; 3]))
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

    /// ILocatable.mapPositionV3, unless it is of a unit that is gone.
    pub(crate) fn aim_point(&self, aim: &Aim) -> Option<[f32; 3]> {
        match *aim {
            Aim::None => None,
            Aim::Unit(ptr) => Some(self.root_position(ptr.lock(self)?)),
            Aim::Mount(ptr, kind) => Some(self.mount_point(ptr.lock(self)?, kind)),
            Aim::Tile(tile) => Some(self.tile_point(tile)),
            Aim::Shot(ptr) => Some(self.shot(ptr.lock(self)?).position),
            Aim::Fixed(at) | Aim::Directed(at, _) => Some(at),
        }
    }
    pub(crate) fn aim_at(&self, id: InstanceId, kind: MountKind) -> Aim {
        Aim::Mount(ObjectPtr::new(self, id), kind)
    }
}
