//! The movements of AdvancedMovement by a function, whose curves a FuncCurveMovementData on the same object has:
//! FuncCurveAndXLengthMovementCalculator and FuncTurnAndWaveToTargetMovementCalculator. Between two ticks they keep
//! a place of their own, which nothing rounds.
use super::{Vec3, difference, length, normalized};
use crate::math::EPS;
use crate::parts::projectile::keyframes::Keyframes;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Curves {
    pub(in crate::parts::projectile) speed: (Keyframes, f32),
    pub(in crate::parts::projectile) offset: (Keyframes, f32),
    pub(in crate::parts::projectile) height: (Keyframes, f32),
    /// `_distanceX`.
    pub distance: f32,
}

/// The fields of a calculator.
#[derive(Clone, Debug, Default)]
pub(super) struct Course {
    pub at: Vec3,
    start: Vec3,
    target: Vec3,
    direction: Vec3,
    /// m_showedDirection.
    shown: Vec3,
    /// m_waveDirection and m_waveNormal.
    way: Vec3,
    normal: Vec3,
    /// How far it has come, of `long`: m_maxDistance or m_waveDistance.
    done: f32,
    long: f32,
    time: f32,
    ended: bool,
    /// m_waveSign, m_offsetRatio and m_distanceAttenuation.
    sign: f32,
    ratio: f32,
    fades: f32,
}

/// MathUtil.IsZero(Vector3) 99EBB0C.
fn zero(v: Vec3) -> bool {
    v.iter().all(|v| v.abs() <= EPS)
}
fn ahead(from: Vec3, by: Vec3, long: f32) -> Vec3 {
    [0, 1, 2].map(|i| from[i] + by[i] * long)
}
fn share(done: f32, long: f32) -> f32 {
    (done / long).clamp(0., 1.)
}

impl Course {
    /// v4 direction 2EDDB74 and 2EDFE38.
    pub fn direction(&self) -> Vec3 {
        if zero(self.shown) {
            self.direction
        } else {
            normalized(self.shown).0
        }
    }

    /// FuncCurveAndXLength.InitInline 2EDDD4C.
    pub fn along(curves: &Curves, at: Vec3, direction: Vec3) -> Self {
        let direction = normalized(direction).0;
        Self {
            at,
            start: at,
            direction,
            shown: direction,
            long: curves.distance,
            ..Self::default()
        }
    }
    /// 2EDDF6C.
    pub fn go_along(&mut self, curves: &Curves, dt: f32) {
        if dt.abs() <= EPS || self.ended {
            return;
        }
        let (speed, scale) = &curves.speed;
        let next = if self.long > 0. {
            let left = self.long - self.done;
            if left > 0. {
                let step = dt * (speed.evaluate(share(self.done, self.long)) * scale);
                self.done += if step < left { step } else { left };
            }
            if left <= 0. || self.done >= self.long {
                // _SnapToMaxDistance 2EDE264.
                self.ended = true;
                self.done = self.long;
                self.at = self.raised(curves);
                self.shown = self.direction;
                return;
            }
            self.raised(curves)
        } else {
            let step = dt * (speed.evaluate(self.time) * scale);
            self.time += dt;
            ahead(self.at, self.direction, step)
        };
        let moved = difference(next, self.at);
        if !zero(moved) {
            self.shown = moved;
        }
        self.at = next;
    }
    fn raised(&self, curves: &Curves) -> Vec3 {
        let (height, scale) = &curves.height;
        let mut at = ahead(self.start, self.direction, self.done);
        at[2] += height.evaluate(share(self.done, self.long)) * scale;
        at
    }

    /// FuncTurnAndWaveToTarget.InitInline 2EE0010, of which the caller has drawn the side.
    pub fn to_target(
        curves: &Curves,
        at: Vec3,
        direction: Vec3,
        [x, y, _]: Vec3,
        side: bool,
    ) -> Self {
        let target = [x, y, at[2]];
        // _GetDirectionToTarget 2EE0DAC and _RefreshWaveParams 2EE0728.
        let to = difference(target, at);
        let way = if zero(to) { [0.; 3] } else { normalized(to).0 };
        let long = length(to);
        // _GetDirectionWithFixedZ 2EE0450.
        let flat = [direction[0], direction[1], 0.];
        let direction = match (zero(way), zero(flat)) {
            (false, _) => way,
            (_, true) => [0.; 3],
            _ => normalized(flat).0,
        };
        let normal = [-way[1], way[0], 0.];
        // _CalcOffsetRatio 2EE05F4.
        let (dx, dy) = (to[0].abs(), to[1].abs());
        let ratio = if dx <= EPS || dy <= EPS {
            0.
        } else {
            (dy / dx).min(dx / dy).min(1.)
        };
        Self {
            at,
            start: at,
            target,
            direction,
            shown: direction,
            way,
            normal: if zero(normal) { [0., 1., 0.] } else { normal },
            long,
            sign: if side { 1. } else { -1. },
            ratio,
            fades: if curves.distance.abs() <= EPS {
                1.
            } else {
                share(long, curves.distance)
            },
            ..Self::default()
        }
    }
    /// _UpdateWave 2EE09F8.
    pub fn go_to_target(&mut self, curves: &Curves, dt: f32) {
        if dt.abs() <= EPS {
            return;
        }
        if self.long.abs() <= EPS {
            (self.at, self.shown) = (self.target, self.way);
            return;
        }
        let (speed, scale) = &curves.speed;
        let step = scale * speed.evaluate(share(self.done, self.long)) * dt;
        self.done = (self.done + step).min(self.long);
        let part = share(self.done, self.long);
        let next = if part >= 1. - EPS {
            self.target
        } else {
            let (offset, scale) = &curves.offset;
            // _EvaluateOffset 2EE0CE0.
            let aside = offset.evaluate(part) * self.sign * scale * self.ratio * self.fades;
            let on_way = ahead(self.start, difference(self.target, self.start), part);
            ahead(on_way, self.normal, aside)
        };
        self.shown = difference(next, self.at);
        if !zero(self.shown) {
            self.direction = normalized(self.shown).0;
        }
        self.at = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curves(speed: f32, distance: f32) -> Curves {
        Curves {
            speed: (Keyframes::line([1., 1.]), speed),
            offset: (Keyframes::line([0., 1.]), 1.),
            height: (Keyframes::line([0., 1.]), 2.),
            distance,
        }
    }

    /// 2EDE114 and 2EDE264: the last step ends at the distance, and the height goes by the part of the way.
    #[test]
    fn a_curve_ends_at_its_distance() {
        let own = curves(8., 4.);
        let mut c = Course::along(&own, [1., 2., 0.5], [0., 3., 0.]);
        assert_eq!(c.direction(), [0., 1., 0.]);
        c.go_along(&own, 0.);
        assert_eq!(c.at, [1., 2., 0.5]);
        c.go_along(&own, 0.25);
        assert_eq!(c.at, [1., 4., 1.5]);
        c.go_along(&own, 0.125);
        assert_eq!(c.at, [1., 5., 2.]);
        // Two of the length 1 that is left.
        c.go_along(&own, 0.25);
        assert_eq!((c.at, c.direction()), ([1., 6., 2.5], [0., 1., 0.]));
        c.go_along(&own, 0.25);
        assert_eq!(c.at, [1., 6., 2.5]);
        // 2EDE190: without a distance it goes on and never rises.
        let own = curves(8., 0.);
        let mut c = Course::along(&own, [1., 2., 0.5], [0., 3., 0.]);
        for _ in 0..4 {
            c.go_along(&own, 0.25);
        }
        assert_eq!(c.at, [1., 10., 0.5]);
    }

    /// 2EE0B80: aside of the straight way to the target by the drawn side.
    #[test]
    fn a_wave_leaves_the_straight_way_and_comes_to_its_target() {
        let own = curves(2.5, 0.);
        let at = [1., 1., 0.5];
        for side in [true, false] {
            // A way of (3, 4): 5 long, aside (-4/5, 3/5), and a ratio of 3/4.
            let mut c = Course::to_target(&own, at, [1., 0., 0.], [4., 5., 9.], side);
            assert_eq!(c.direction(), [0.6, 0.8, 0.]);
            c.go_to_target(&own, 1.);
            // Half the way is (2.5, 3), and the offset 0.5 * 0.75.
            let far = if side { 0.375 } else { -0.375 };
            let want = [2.5 - 0.8 * far, 3. + 0.6 * far, 0.5];
            assert!(zero(difference(c.at, want)), "{side} {:?}", c.at);
            c.go_to_target(&own, 1.);
            assert_eq!(c.at, [4., 5., 0.5]);
        }
        // 2EE06CC: no offset along an axis, although the curve has one.
        let mut c = Course::to_target(&own, at, [1., 0., 0.], [1., 6., 0.], true);
        c.go_to_target(&own, 1.);
        assert_eq!(c.at, [1., 3.5, 0.5]);
        // 2EE0AAC: nothing is left to go, and the direction stays.
        let mut c = Course::to_target(&own, at, [0., 2., 3.], at, true);
        c.go_to_target(&own, 1.);
        assert_eq!((c.at, c.direction()), (at, [0., 1., 0.]));
    }

    /// 2EE032C: a shorter way than `_distanceX` waves less.
    #[test]
    fn a_short_wave_fades() {
        for (distance, aside) in [(10., 0.1875), (5., 0.375), (2., 0.375)] {
            let own = curves(2.5, distance);
            let mut c = Course::to_target(&own, [0.; 3], [1., 0., 0.], [3., 4., 0.], true);
            c.go_to_target(&own, 1.);
            let want = [1.5 - 0.8 * aside, 2. + 0.6 * aside, 0.];
            assert!(zero(difference(c.at, want)), "{distance} {:?}", c.at);
        }
    }
}
