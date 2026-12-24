use crate::engine::{FIXED_DELTA_TIME_FP, Fp};
use std::sync::Arc;

/// The node an animation draws under, which places its baked points.
#[derive(Clone, Copy)]
pub(crate) struct Graphic {
    pub holder_tilt: Option<(f32, f32)>,
    pub offset: [f32; 3],
    pub scale: f32,
    pub roll: f32,
    pub height: f32,
}
impl Graphic {
    pub fn point(&self, [x, y, z]: [f32; 3], left: bool) -> [f32; 3] {
        // SpineAnimator.DoUpdateFaceSign (26B0B58-BBC) also mirrors x of the FaceSwitcher.
        let [ox, oy, oz] = self.offset;
        let ox = if left { -ox } else { ox };
        // FlipSkeletonAnimation (26B0CA4): -sin(180° in f32) is not zero.
        let (sin, cos) = if left { (-8.742278e-8, -1.) } else { (0., 1.) };
        let (x, z) = (cos * x + sin * z, cos * z - sin * x);
        let (x, y, z) = (x * self.scale, y * self.scale, z * self.scale);
        // 26AF768 → 2779150: camera X = 330°, sin/cos of the f32 half-angle.
        let (q, w) = (0.25881913_f32, -0.9659258_f32);
        // libunity 2D392C–2D3944 adds the quaternion correction before translation.
        let tilt = |y: f32, z: f32, q: f32, w: f32| {
            let s = 2. * q * w;
            let c = -2. * q * q;
            (y + (c * y - s * z), z + (s * y + c * z))
        };
        // SetupSkin (2B683CC): apply inverse(holder) × camera, then holder separately.
        if let Some((g, h)) = self.holder_tilt {
            let px = x - self.roll * y + ox;
            let py = y + self.roll * x + oy;
            let (y, z) = tilt(py, z + oz, h * q - g * w, h * w + g * q);
            let (y, z) = tilt(y, z, g, h);
            [px, y, z]
        } else {
            let (y, z) = tilt(y, z, q, w);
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
    pub fn point(&self, time: f32, back: bool, left: bool) -> [f32; 3] {
        let track = &self.faces[usize::from(back)];
        self.graphic.point(track.at(time), left)
    }
}
