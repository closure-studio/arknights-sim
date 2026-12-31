//! FUNC_ANGLE_AND_TIME, FuncTimeToStepedAngleAndTimeCalculator: along its first direction with a wave about it, which
//! grows by the way it has flown.
use super::*;

/// `_moveTypeData`. The board of the calculator is that of the movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wave {
    pub interval: Fp,
    /// `cnt`: no shipped projectile has it, and `count` is read by nobody.
    pub most: i32,
    pub scale: Fp,
}
/// FuncTimeBasedMovementCalculator, from its first Init on.
#[derive(Clone)]
pub(super) struct Own {
    /// `move_speed`, which only OnInit writes (2ED17A8).
    speed: Fp,
    time: Fp,
    start: Vec3,
    at: Vec3,
    direction: Vec3,
    sin: bool,
}

const PI_TIMES_2: i64 = 0x6_487e_d511;
const PI: i64 = 0x3_243f_6a88;
const PI_OVER_2: i64 = 0x1_921f_b544;
const LUT_SIZE: i64 = 205_887;

/// FP.Sin 99EEDC4. The entries of FP.SinLut (99F0FD8) are the sines cut to an FP.
fn sin(x: Fp) -> Fp {
    let turn = x.raw_value().rem_euclid(PI_TIMES_2);
    let half = turn % PI;
    let falls = half >= PI_OVER_2;
    let quarter = Fp::from_raw(if falls { half - PI_OVER_2 } else { half });
    let step = Fp::from(LUT_SIZE as i32 - 1) / Fp::from_raw(PI_OVER_2);
    let index = i64::from((quarter * step).round().as_int());
    let index = if falls { LUT_SIZE - 1 - index } else { index };
    let angle = index as f64 * std::f64::consts::PI * 0.5 / (LUT_SIZE - 1) as f64;
    let value = Fp::from_raw((angle.sin() * (1_i64 << 32) as f64) as i64);
    if turn >= PI { -value } else { value }
}
/// FP.Cos 99EF224.
fn cos(x: Fp) -> Fp {
    let by = if x.raw_value() > 0 {
        -PI - PI_OVER_2
    } else {
        PI_OVER_2
    };
    sin(x + Fp::from_raw(by))
}
/// FP.Ceiling 99EE840.
fn ceiling(x: Fp) -> Fp {
    let floor = Fp::from(x.as_int());
    if floor == x { x } else { floor + Fp::from(1) }
}

impl Wave {
    /// GetYFromXValue 2EDFA5C.
    fn height(&self, x: Fp, sine: bool) -> Fp {
        let turns = ceiling(x / self.interval / Fp::from_raw(PI_TIMES_2));
        let turns = if turns.at_most(Fp::from(0)) {
            Fp::from(1)
        } else {
            turns
        };
        let wave = if sine {
            sin(x)
        } else {
            cos(x + Fp::from_raw(PI_OVER_2))
        };
        wave * turns.min(Fp::from(self.most)) * self.scale
    }
    /// OnTickInline 2EE1128: the next place, and the direction to it.
    pub(super) fn next(&self, own: &mut Own, dt: Fp) -> (Vec3, Vec3) {
        let mut shown = own.direction;
        if !dt.near(Fp::from(0)) {
            own.time = own.time + dt;
            let x = own.time * own.speed;
            let y = self.height(x, own.sin);
            let angle = own.direction[1].atan2(own.direction[0]) * 57.295_78 * 0.017_453_292;
            let half = (angle * 0.5).sin_cos();
            let by = orbit::rotate_z(half, [x.as_float(), y.as_float(), 0.]);
            let at = [0, 1, 2].map(|i| own.start[i] + by[i]);
            shown = difference(at, own.at);
            own.at = at;
        }
        (own.at, normalized(shown).0)
    }
}
impl Own {
    /// Init 2ED3DEC, InitInline 2EDF8A4, and 2EDF6C8, by which an even number is a sine.
    pub(super) fn start(speed: Fp, at: Vec3, direction: Vec3, drawn: i32) -> Self {
        Self {
            speed,
            time: Fp::from(0),
            start: at,
            at,
            direction: normalized(direction).0,
            sin: drawn & 1 == 0,
        }
    }
}
/// AdvancedMovement.OnMovementSwitched 2ED2768: from where it is now, with another number.
pub(super) fn switched(b: &mut BattleController, me: PartRef) {
    let own = &b.shot(me.projectile).parts[me.index].own;
    if own.find::<Moved>().is_none_or(|own| own.wave.is_none()) {
        return;
    }
    let (at, direction) = (
        b.shot(me.projectile).position,
        b.shot_part::<Motion>(me).direction,
    );
    let drawn = b.random_imp().next();
    if let Some(own) = &mut b.shot_part_mut::<Moved>(me).wave {
        *own = Own::start(own.speed, at, direction, drawn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 99EEDC4: whole numbers of a table without interpolation, and the zero of the second half is not signed.
    #[test]
    fn oblvns_sine_is_the_one_of_the_table() {
        let one = 1_i64 << 32;
        for (x, y) in [
            (0, 0),
            (PI_OVER_2, one),
            (PI, 0),
            (PI + PI_OVER_2, -one),
            (PI_TIMES_2, 0),
            (-PI_OVER_2, -one),
            // The second entry begins at half a step of the table.
            (16_383, 0),
            (16_385, 32_768),
        ] {
            assert_eq!(sin(Fp::from_raw(x)).raw_value(), y, "{x}");
        }
        assert_eq!(cos(Fp::from(0)).raw_value(), one);
        assert_eq!(cos(Fp::from_raw(PI)).raw_value(), -one);
    }
}
