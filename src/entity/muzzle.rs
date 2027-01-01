use crate::engine::{FIXED_DELTA_TIME_FP, Fp};
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

/// A turn of the FaceSwitcher that is under way (26A85BC): by a quarter until the graphic stands
/// edge-on, then from the opposite quarter back to rest.
#[derive(Clone, Copy)]
pub(crate) struct Turn {
    /// Left and back as they show in the first half; `None` in the second.
    pub from: Option<(bool, bool)>,
    pub clockwise: bool,
    /// Which part of the half has passed.
    pub part: f32,
}

/// How a unit shows.
#[derive(Clone, Copy)]
pub(crate) struct Pose {
    pub left: bool,
    pub back: bool,
    pub turn: Option<Turn>,
    pub holder: Option<[f32; 3]>,
}

/// `v` turned by a quaternion as Transform.GetPosition does it (2D388C, 2D392C-2D3944), whose order
/// of operations decides the last digits.
pub(crate) fn rotate([x, y, z, w]: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let a = [
        y * (-2. * y) - z * (2. * z),
        x * (2. * y) - w * (-2. * z),
        w * (-2. * y) - x * (-2. * z),
    ];
    let b = [
        w * (-2. * z) - y * (-2. * x),
        z * (-2. * z) - x * (2. * x),
        y * (2. * z) - w * (-2. * x),
    ];
    let c = [
        z * (2. * x) - w * (-2. * y),
        w * (-2. * x) - z * (-2. * y),
        x * (-2. * x) - y * (2. * y),
    ];
    [0, 1, 2].map(|i| (v[i] + a[i] * v[0]) + (b[i] * v[1] + c[i] * v[2]))
}

/// A node between the one that faces the camera and a mount point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Joint {
    pub part: Hinge,
    pub at: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}
/// What of it a turn moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hinge {
    Still,
    /// The FaceSwitcher.
    Face,
    /// The skeleton, whose rotation about y is that of its side.
    Skeleton,
}

/// The nodes an animation draws under, which place its baked points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Graphic {
    /// A mount whose parent is the unit itself, above the animator.
    Root,
    Animator {
        /// The node that holds the animator of a character: where it is, and x and w of its rotation.
        holder: ([f32; 3], [f32; 2]),
        offset: [f32; 3],
        scale: [f32; 3],
        /// From the animator down to the parent of the mount.
        below: Arc<[Joint]>,
    },
}
/// FlipSkeletonAnimation (26B0CA4): half a turn, whose cosine in f32 is not zero.
const FLIPPED: [f32; 2] = [1., -4.371139e-8];
impl Graphic {
    // 26AF768 → 2779150: camera X = 330°, sin/cos of the f32 half-angle.
    pub(crate) const CAMERA_X: (f32, f32) = (0.25881913, -0.9659258);

    /// Quaternion.Euler 10C920 → 6F0098: Y × X × Z, with unit cosines for the tiny pitch and roll.
    fn yaw([pitch, _, roll, _]: [f32; 4], [y, w]: [f32; 2]) -> [f32; 4] {
        if pitch == 0. {
            return [y * roll, y, w * roll, w];
        }
        let x = w * pitch;
        let z = -y * pitch;
        [y * roll + x, y - x * roll, w * roll + z, w - z * roll]
    }
    /// The rotation of a FaceSwitcher that rests in this one.
    fn rotation(rest: [f32; 4], turn: Option<Turn>) -> [f32; 4] {
        let Some(turn) = turn else {
            return rest;
        };
        let quarter = |clockwise: bool| {
            let y = if clockwise {
                FRAC_1_SQRT_2
            } else {
                -FRAC_1_SQRT_2
            };
            Self::yaw(rest, [y, FRAC_1_SQRT_2])
        };
        let (from, to) = match turn.from {
            Some(_) => (rest, quarter(turn.clockwise)),
            None => (quarter(!turn.clockwise), rest),
        };
        // Quaternion.Lerp 10C818, then Transform.SetLocalRotation 2D7458: each normalizes.
        let q = [0, 1, 2, 3].map(|i| from[i] + (to[i] - from[i]) * turn.part);
        let [x, y, z, w] = q.map(|v| v * v);
        let q = q.map(|v| v / (x + y + z + w).sqrt());
        let [x, y, z, w] = q.map(|v| v * v);
        q.map(|v| v / ((x + y) + (z + w)).sqrt())
    }

    /// Where a point of the shown face lies from the unit.
    pub fn point(&self, point: [f32; 3], pose: Pose) -> [f32; 3] {
        self.transform(point, pose, true, true)
    }
    pub(crate) fn up(&self, pose: Pose) -> [f32; 3] {
        self.transform([0., 1., 0.], pose, false, false)
    }
    fn transform(&self, point: [f32; 3], pose: Pose, position: bool, scale: bool) -> [f32; 3] {
        let Self::Animator {
            holder,
            offset,
            scale: size,
            below,
        } = self
        else {
            return point;
        };
        let sized = |v: [f32; 3], by: [f32; 3]| {
            if scale {
                [0, 1, 2].map(|i| v[i] * by[i])
            } else {
                v
            }
        };
        let moved = |v: [f32; 3], at: [f32; 3]| {
            if position {
                [0, 1, 2].map(|i| at[i] + v[i])
            } else {
                v
            }
        };
        let below = below.iter().rev().fold(point, |point, joint| {
            let [mut x, y, z] = joint.at;
            let turn = match joint.part {
                Hinge::Still => joint.rotation,
                // DoUpdateFaceSign 26B0A34 mirrors its x as well.
                Hinge::Face => {
                    x = if pose.left { -x } else { x };
                    Self::rotation(joint.rotation, pose.turn)
                }
                Hinge::Skeleton => {
                    Self::yaw(joint.rotation, if pose.left { FLIPPED } else { [0., 1.] })
                }
            };
            moved(rotate(turn, sized(point, joint.scale)), [x, y, z])
        });
        let (c, d) = Self::CAMERA_X;
        // Transform.set_rotation (2B683CC): the animator turns by inverse(holder) × camera, then its holder does.
        let (at, [g, h]) = *holder;
        let tilt = [h * c - g * d, 0., 0., h * d + g * c];
        let held = moved(rotate(tilt, sized(below, *size)), *offset);
        moved(rotate([g, 0., 0., h], held), pose.holder.unwrap_or(at))
    }
}

/// Local channels of one baked socket. Constant channels use one frame.
pub(crate) struct Track {
    step: Fp,
    samples: Vec<[f32; 3]>,
    rotation: Vec<[f32; 4]>,
    scale: Vec<[f32; 3]>,
}

#[derive(Clone, Copy)]
struct Socket {
    at: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
}
impl Socket {
    // SafeLerpQuaternion 2707738: a missing quaternion denotes identity, not a zero rotation matrix.
    fn lerp(self, to: Self, t: f32) -> Self {
        let q = |v| if v == [0.; 4] { [0., 0., 0., 1.] } else { v };
        let (a, mut b) = (q(self.rotation), q(to.rotation));
        if a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>() < 0. {
            b = b.map(|x| -x);
        }
        let q = [0, 1, 2, 3].map(|i| a[i] + t * (b[i] - a[i]));
        let norm = q.iter().map(|x| x * x).sum::<f32>().sqrt();
        Self {
            at: [0, 1, 2].map(|i| self.at[i] + t * (to.at[i] - self.at[i])),
            rotation: q.map(|x| x / norm),
            scale: [0, 1, 2].map(|i| self.scale[i] + t * (to.scale[i] - self.scale[i])),
        }
    }
}
impl Track {
    #[cfg(test)]
    pub fn new(interval: i32, samples: Vec<[f32; 3]>) -> Self {
        Self::baked(interval, samples, vec![[0., 0., 0., 1.]], vec![[1.; 3]])
    }
    pub fn baked(
        interval: i32,
        samples: Vec<[f32; 3]>,
        rotation: Vec<[f32; 4]>,
        scale: Vec<[f32; 3]>,
    ) -> Self {
        Self {
            step: FIXED_DELTA_TIME_FP / Fp::from(interval),
            samples,
            rotation,
            scale,
        }
    }
    /// The one point that it stays at, if it does.
    pub fn constant(&self) -> Option<[f32; 3]> {
        match self.samples[..] {
            [point] => Some(point),
            _ => None,
        }
    }

    /// BakeMuzzleController 2706944–2706C10 and 2706D8C–2706F0C.
    fn at(&self, time: f32) -> Socket {
        let last = self
            .samples
            .len()
            .max(self.rotation.len())
            .max(self.scale.len())
            - 1;
        let index = ((Fp::from_float(time) / self.step).as_int() as usize).min(last);
        let frame = |i: usize| Socket {
            at: self.samples[i.min(self.samples.len() - 1)],
            rotation: self.rotation[i.min(self.rotation.len() - 1)],
            scale: self.scale[i.min(self.scale.len() - 1)],
        };
        if index == last {
            return frame(last);
        }
        let step = self.step.as_float();
        let ratio = ((time - index as f32 * step) / step).clamp(0., 1.);
        frame(index).lerp(frame(index + 1), ratio)
    }
}

/// Where one mount point is during an animation.
pub(crate) struct MountTrack {
    pub graphic: Graphic,
    /// Front, Back, Down. Only a face that plays this clip can supply its track.
    pub faces: [Option<Arc<Track>>; 3],
}
impl MountTrack {
    /// 2706614–6714: interpolate the two local samples, then transform just once.
    fn mixed(&self, time: f32, kind: super::MountKind, from: &super::Mixing) -> Option<Socket> {
        let old = from.clip.mounts.get(&kind)?.faces[from.face].as_ref()?;
        let a = old.at(from.time.as_float());
        let b = self.faces[from.face].as_ref()?.at(time);
        Some(a.lerp(b, (time / from.duration.as_float()).clamp(0., 1.)))
    }
    pub fn mixed_point(
        &self,
        kind: super::MountKind,
        time: f32,
        pose: Pose,
        from: &super::Mixing,
    ) -> Option<[f32; 3]> {
        Some(self.graphic.point(self.mixed(time, kind, from)?.at, pose))
    }
    pub fn vector(
        &self,
        sample: (super::MountKind, f32, usize, Option<&super::Mixing>),
        pose: Pose,
        mut v: [f32; 3],
        scaled: bool,
    ) -> Option<[f32; 3]> {
        let (kind, time, face, from) = sample;
        let socket = match from {
            Some(from) => self.mixed(time, kind, from)?,
            None => self.faces[face].as_ref()?.at(time),
        };
        if scaled {
            v = [0, 1, 2].map(|i| v[i] * socket.scale[i]);
        }
        let [x, y, z, w] = socket.rotation.map(|v| v * v);
        let norm = ((x + y) + (z + w)).sqrt();
        if norm > 0. {
            v = rotate(socket.rotation.map(|q| q / norm), v);
        }
        Some(self.graphic.transform(v, pose, false, scaled))
    }
    /// The offset from the unit `time` seconds into the animation.
    pub fn point(&self, time: f32, pose: Pose, down: bool) -> Option<[f32; 3]> {
        let face = if down { 2 } else { usize::from(pose.back) };
        let track = self.faces[face].as_ref()?;
        Some(self.graphic.point(track.at(time).at, pose))
    }
}

#[cfg(test)]
impl Graphic {
    /// That of an enemy of this scale whose nodes are where most prefabs have them.
    pub fn upright(scale: [f32; 3]) -> Self {
        let joint = |part| Joint {
            part,
            at: [0.; 3],
            rotation: [0., 0., 0., 1.],
            scale: [1.; 3],
        };
        Self::Animator {
            holder: ([0.; 3], [0., 1.]),
            offset: [0.; 3],
            scale,
            below: [Hinge::Face, Hinge::Skeleton].map(joint).into(),
        }
    }
}

#[test]
fn a_quarter_turn_keeps_pitch_before_yaw() {
    let pitch = f32::from_bits(0x333f_ffff);
    let turn = Turn {
        from: Some((false, false)),
        clockwise: true,
        part: 1.,
    };
    let [x, y, z, w] = Graphic::rotation([pitch, 0., 0., 1.], Some(turn));
    assert!(x > 0. && y > 0.);
    assert_eq!((x, y), (-z, w));
}

/// An enemy has its scale above the FaceSwitcher. The quaternions are those of libunity in an
/// emulator (10C920, 10C818), the points come from its order of operations.
#[test]
fn an_enemy_turns_below_its_scale() {
    let graphic = Graphic::upright([f32::from_bits(0x3e8a_3d71); 3]);
    let half = Fp::from_float(0.15) / Fp::from(2);
    for (first, steps, point) in [
        (true, 1, [0x3e54_a1c3, 0x3e17_1487, 0xbe91_a405_u32]),
        (true, 2, [0x3d32_72df, 0x3dce_0530, 0xbebb_4544]),
        (false, 0, [0x3213_719b, 0x3dca_65b2, 0xbebc_d6e2]),
        (false, 1, [0xbe30_b78a, 0x3e05_1f69, 0xbea1_313d]),
        (false, 2, [0xbe88_6db3, 0x3e59_21f2, 0xbe30_e015]),
    ] {
        let pose = Pose {
            left: !first,
            holder: None,
            back: false,
            turn: Some(Turn {
                from: first.then_some((false, false)),
                clockwise: true,
                part: (FIXED_DELTA_TIME_FP * Fp::from(steps) / half).as_float(),
            }),
        };
        assert_eq!(graphic.point([1., 1., 0.], pose).map(f32::to_bits), point);
    }
}

/// 2706EE4-F0C interpolates z like x and y. No exported muzzle has one.
#[test]
fn a_muzzle_launches_from_all_three_axes_of_its_track() {
    let graphic = Graphic::upright([1.; 3]);
    let track = Track::new(1, vec![[1., 4., -2.], [3., 8., 2.]]);
    let muzzle = MountTrack {
        graphic: graphic.clone(),
        faces: [Some(Arc::new(track)), None, None],
    };
    let pose = Pose {
        holder: None,
        left: false,
        back: false,
        turn: None,
    };
    let step = FIXED_DELTA_TIME_FP.as_float();
    for (time, point) in [
        (0., [1., 4., -2.]),
        (0.75 * step, [2.5, 7., 1.]),
        (step, [3., 8., 2.]),
    ] {
        assert_eq!(
            muzzle.point(time, pose, false),
            Some(graphic.point(point, pose))
        );
    }
    assert_eq!(muzzle.point(0., Pose { back: true, ..pose }, false), None);
    assert_eq!(muzzle.point(0., pose, true), None);
}
