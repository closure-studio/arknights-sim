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
    /// How long the half has run.
    pub time: Fp,
}
impl Turn {
    /// Tween.Tick 3A51F58 of the running half. The second starts in the tick that ends the first and
    /// runs from the next one on (26A8FC0, 3A51E78). `None` once the graphic is at rest.
    pub fn tick(mut self, half: Fp, dt: Fp) -> Option<Self> {
        self.time = self.time + dt;
        if self.time >= half {
            self.from.take()?;
            self.time = Fp::from(0);
        }
        Some(self)
    }
}

/// How a unit shows.
#[derive(Clone, Copy)]
pub(crate) struct Pose {
    pub left: bool,
    pub back: bool,
    /// The turn under way, and which part of its half has passed.
    pub turn: Option<(Turn, f32)>,
}

/// `v` turned by a quaternion as Transform.GetPosition does it (2D388C, 2D392C-2D3944), whose order
/// of operations decides the last digits.
fn rotate([x, y, z, w]: [f32; 4], v: [f32; 3]) -> [f32; 3] {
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

/// The node an animation draws under, which places its baked points.
#[derive(Clone, Copy)]
pub(crate) struct Graphic {
    pub holder_tilt: Option<(f32, f32)>,
    pub offset: [f32; 3],
    pub scale: f32,
    /// z of the rotation the FaceSwitcher rests in, beside which w is 1.
    pub roll: f32,
    pub height: f32,
}
impl Graphic {
    /// The rotation of the FaceSwitcher.
    fn rotation(&self, turn: Option<(Turn, f32)>) -> [f32; 4] {
        let rest = [0., 0., self.roll, 1.];
        let Some((turn, part)) = turn else {
            return rest;
        };
        // Quaternion.Euler 10C920 of a quarter: `roll` is so small that it is its own sine.
        let quarter = |clockwise: bool| {
            let y = if clockwise {
                FRAC_1_SQRT_2
            } else {
                -FRAC_1_SQRT_2
            };
            [y * self.roll, y, FRAC_1_SQRT_2 * self.roll, FRAC_1_SQRT_2]
        };
        let (from, to) = match turn.from {
            Some(_) => (rest, quarter(turn.clockwise)),
            None => (quarter(!turn.clockwise), rest),
        };
        // Quaternion.Lerp 10C818, then Transform.SetLocalRotation 2D7458: each normalizes.
        let q = [0, 1, 2, 3].map(|i| from[i] + (to[i] - from[i]) * part);
        let [x, y, z, w] = q.map(|v| v * v);
        let q = q.map(|v| v / (x + y + z + w).sqrt());
        let [x, y, z, w] = q.map(|v| v * v);
        q.map(|v| v / ((x + y) + (z + w)).sqrt())
    }

    /// Where a point of the shown face lies from the unit.
    pub fn point(&self, point: [f32; 3], pose: Pose) -> [f32; 3] {
        let q = self.rotation(pose.turn);
        // FlipSkeletonAnimation (26B0CA4): half a turn, whose cosine in f32 is not zero.
        let point = if pose.left {
            rotate([0., 1., 0., -4.371139e-8], point)
        } else {
            point
        };
        let scaled = |v: [f32; 3]| v.map(|v| v * self.scale);
        let [ox, oy, oz] = self.offset;
        // 26AF768 → 2779150: camera X = 330°, sin/cos of the f32 half-angle.
        let (c, d) = (0.25881913_f32, -0.9659258_f32);
        // The skin of an operator has the scale at its FaceSwitcher, an enemy above it.
        if let Some((g, h)) = self.holder_tilt {
            let [x, y, z] = rotate(q, scaled(point));
            // SpineAnimator.DoUpdateFaceSign (26B0B58-BBC) also mirrors x of the FaceSwitcher.
            let ox = if pose.left { -ox } else { ox };
            // SetupSkin (2B683CC): apply inverse(holder) × camera, then holder separately.
            let tilt = [h * c - g * d, 0., 0., h * d + g * c];
            rotate([g, 0., 0., h], rotate(tilt, [ox + x, oy + y, oz + z]))
        } else {
            let [x, y, z] = rotate([c, 0., 0., d], scaled(rotate(q, point)));
            [x, y, z + oz - self.height]
        }
    }
}

/// The baked position of one mount point in one face of an animation.
pub(crate) struct Track {
    step: Fp,
    samples: Vec<[f32; 3]>,
}
impl Track {
    /// `interval` samples are baked per fixed frame. Neither argument is empty or zero.
    pub fn new(interval: i32, samples: Vec<[f32; 3]>) -> Self {
        Self {
            step: FIXED_DELTA_TIME_FP / Fp::from(interval),
            samples,
        }
    }

    /// BakeMuzzleController 2706944–2706C10 and 2706D8C–2706F0C.
    fn at(&self, time: f32) -> [f32; 3] {
        let last = self.samples.len() - 1;
        let index = (Fp::from_float(time) / self.step).as_int() as usize;
        if index >= last {
            return self.samples[last];
        }
        let step = self.step.as_float();
        let ratio = ((time - index as f32 * step) / step).clamp(0., 1.);
        let [a, b] = [self.samples[index], self.samples[index + 1]];
        [0, 1, 2].map(|i| a[i] + ratio * (b[i] - a[i]))
    }
}

/// Where an animation launches from.
pub(crate) struct Muzzle {
    pub graphic: Graphic,
    /// Front, then Back for a unit that has one.
    pub faces: Vec<Arc<Track>>,
}
impl Muzzle {
    /// The offset from the unit `time` seconds into the animation.
    pub fn point(&self, time: f32, pose: Pose) -> [f32; 3] {
        let point = self.faces[usize::from(pose.back)].at(time);
        self.graphic.point(point, pose)
    }
}

/// An enemy has its scale above the FaceSwitcher. The quaternions are those of libunity in an
/// emulator (10C920, 10C818), the points come from its order of operations.
#[test]
fn an_enemy_turns_below_its_scale() {
    let graphic = Graphic {
        holder_tilt: None,
        offset: [0.; 3],
        scale: f32::from_bits(0x3e8a_3d71),
        roll: 0.,
        height: 0.,
    };
    let half = Fp::from_float(0.15) / Fp::from(2);
    let mut turn = Turn {
        from: Some((false, false)),
        clockwise: true,
        time: Fp::from(0),
    };
    for point in [
        [0x3e54_a1c3, 0x3e17_1487, 0xbe91_a405_u32],
        [0x3d32_72df, 0x3dce_0530, 0xbebb_4544],
        [0x3213_719b, 0x3dca_65b2, 0xbebc_d6e2],
        [0xbe30_b78a, 0x3e05_1f69, 0xbea1_313d],
        [0xbe88_6db3, 0x3e59_21f2, 0xbe30_e015],
    ] {
        turn = turn.tick(half, FIXED_DELTA_TIME_FP).unwrap();
        let pose = Pose {
            left: turn.from.is_none(),
            back: false,
            turn: Some((turn, (turn.time / half).as_float())),
        };
        assert_eq!(graphic.point([1., 1., 0.], pose).map(f32::to_bits), point);
    }
    assert!(turn.tick(half, FIXED_DELTA_TIME_FP).is_none());
}

/// 2706EE4-F0C interpolates z like x and y. No exported muzzle has one.
#[test]
fn a_muzzle_launches_from_all_three_axes_of_its_track() {
    let graphic = Graphic {
        holder_tilt: None,
        offset: [0.; 3],
        scale: 1.,
        roll: 0.,
        height: 0.,
    };
    let track = Track::new(1, vec![[1., 4., -2.], [3., 8., 2.]]);
    let muzzle = Muzzle {
        graphic,
        faces: vec![Arc::new(track)],
    };
    let pose = Pose {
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
        assert_eq!(muzzle.point(time, pose), graphic.point(point, pose));
    }
}
