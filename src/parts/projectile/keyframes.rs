//! An unweighted UnityEngine.AnimationCurve.
use crate::read::{
    Fields, Result,
    Rule::{self, Projectiles},
    Unused,
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    time: f32,
    value: f32,
    left: f32,
    right: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Keyframes(Vec<Key>);

impl Keyframes {
    /// `endless`: whether it is asked for more than 0..1.
    pub fn read<D: Fields + ?Sized>(d: &mut D, name: &'static str, endless: bool) -> Result<Self> {
        let mut keys = Vec::new();
        d.below(name, &mut |curve| {
            curve.each("m_Curve", &mut |key| {
                if key.whole("weightedMode")? != 0 {
                    let rule = Projectiles("require an unweighted curve");
                    return Err(key.reject("weightedMode", rule));
                }
                key.ignore(Unused::Native, &["inWeight", "outWeight"]);
                keys.push(Key {
                    time: key.real("time")?,
                    value: key.real("value")?,
                    left: key.real("inSlope")?,
                    right: key.real("outSlope")?,
                });
                Ok(())
            })?;
            let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
                return Err(curve.reject("m_Curve", Projectiles("require keys")));
            };
            let grows = keys.windows(2).all(|p| p[0].time < p[1].time);
            if !grows {
                return Err(curve.reject("m_Curve", Projectiles("require increasing keys")));
            }
            // Beyond its keys the wrap mode decides, of which 2 holds the last value.
            const CLAMP: Rule = Projectiles("require 2, or keys that cover 0..1");
            for (mode, beyond) in [
                ("m_PreInfinity", first.time > 0.),
                ("m_PostInfinity", last.time < 1. || endless),
            ] {
                let clamps = curve.whole(mode)? == 2;
                if beyond && !clamps {
                    return Err(curve.reject(mode, CLAMP));
                }
            }
            curve.ignore(Unused::Native, &["m_RotationOrder"]);
            Ok(())
        })?;
        Ok(Self(keys))
    }

    /// AnimationCurve.Evaluate, unweighted Hermite segments.
    pub fn evaluate(&self, t: f32) -> f32 {
        let i = self.0.partition_point(|k| k.time <= t);
        let Some(a) = i.checked_sub(1).map(|i| &self.0[i]) else {
            return self.0[0].value;
        };
        let Some(b) = self.0.get(i) else {
            return a.value;
        };
        if a.right.is_infinite() || b.left.is_infinite() {
            return a.value;
        }
        // libunity 6FC190–6FC290, 6FD704–6FD740: normalizing x changes the last bits.
        let dx = (b.time - a.time).max(0.0001);
        let inv = 1. / dx;
        let inv2 = inv * inv;
        let dy = b.value - a.value;
        let d1 = dx * a.right;
        let d2 = dx * b.left;
        let c0 = (d1 + d2 - dy - dy) * inv2 * inv;
        let c1 = (dy + dy + dy - d1 - d1 - d2) * inv2;
        let x = t - a.time;
        ((x * c0 + c1) * x + a.right) * x + a.value
    }
}
#[cfg(test)]
impl Keyframes {
    /// From one value at 0 to the other at 1.
    pub(super) fn line([from, to]: [f32; 2]) -> Self {
        let key = |time, value| Key {
            time,
            value,
            left: to - from,
            right: to - from,
        };
        Self(vec![key(0., from), key(1., to)])
    }
}
