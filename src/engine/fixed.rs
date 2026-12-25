use std::ops::{Add, Div, Mul, Neg, Sub};

const FRACTIONAL_PLACES: i32 = 32;
const ONE: i64 = 1 << FRACTIONAL_PLACES;
const MAX_VALUE: i64 = i64::MAX - 1;
const MIN_VALUE: i64 = -MAX_VALUE;

/// Torappu.FP._serializedValue (offset 0x00), compared as signed Q32.32 (RVAs 0x99EEC70–0x99EECAC).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fp {
    serialized_value: i64,
}

impl Fp {
    pub(crate) const EN3: Self = Self::from_raw(4_294_967);
    pub(crate) const EN5: Self = Self::from_raw(42_950);
    /// MathUtil.LT (RVA 0x99E9828).
    pub(crate) fn below(self, other: Self) -> bool {
        self < other - Self::EN5
    }
    /// MathUtil.LE (RVA 0x99E98D4).
    pub(crate) fn at_most(self, other: Self) -> bool {
        self < other + Self::EN5
    }
    /// MathUtil.GT (RVA 0x99E95BC).
    pub(crate) fn above(self, other: Self) -> bool {
        self > other + Self::EN5
    }
    /// MathUtil.Equals (RVA 0x99EA090), and IsZero (RVA 0x99E9F3C) against zero.
    pub(crate) fn near(self, other: Self) -> bool {
        (self - other).raw_value().abs() < Self::EN5.raw_value()
    }
    /// Torappu.FP.FromRaw (RVA 0x99EDAF8).
    pub const fn from_raw(raw_value: i64) -> Self {
        Self {
            serialized_value: raw_value,
        }
    }

    /// Torappu.FP.RawValue (RVA 0x99F0CC0).
    pub const fn raw_value(self) -> i64 {
        self.serialized_value
    }

    /// Torappu.FP.FromFloat (RVA 0x99EFD24) and op_Implicit(float) (RVA 0x99EDD40).
    pub const fn from_float(value: f32) -> Self {
        // Scaling by 2^32 is exact for finite results. Native +infinity maps to i64::MIN.
        let scaled = value * ONE as f32;
        if scaled == f32::INFINITY {
            return Self::from_raw(i64::MIN);
        }
        Self::from_raw(scaled as i64)
    }

    /// Torappu.FP.AsFloat (RVA 0x99EDB6C).
    pub fn as_float(self) -> f32 {
        self.raw_value() as f32 / ONE as f32
    }

    /// Torappu.FP.Round (RVA 0x99EE8AC) rounds halfway values to the even integer.
    pub(crate) fn round(self) -> Self {
        let fraction = self.raw_value() & (ONE - 1);
        let floor = Self::from(self.as_int());
        if fraction > ONE / 2 || (fraction == ONE / 2 && floor.raw_value() & ONE != 0) {
            floor + Self::from(1)
        } else {
            floor
        }
    }

    /// Torappu.FP.AsInt (RVA 0x99EDC40).
    pub fn as_int(self) -> i32 {
        (self.raw_value() >> FRACTIONAL_PLACES) as i32
    }
}

/// Torappu.FP.op_Implicit(int) (RVA 0x99EF0A4).
impl From<i32> for Fp {
    fn from(value: i32) -> Self {
        Self::from_raw(i64::from(value) << FRACTIONAL_PLACES)
    }
}

/// Torappu.FP.op_Addition (RVA 0x99EDE6C).
impl Add for Fp {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::from_raw(self.raw_value().wrapping_add(rhs.raw_value()))
    }
}

/// Torappu.FP.op_Subtraction (RVA 0x99EDF04).
impl Sub for Fp {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::from_raw(self.raw_value().wrapping_sub(rhs.raw_value()))
    }
}

/// Torappu.FP.op_Multiply (RVA 0x99EDFB8).
impl Mul for Fp {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        let product = i128::from(self.raw_value()) * i128::from(rhs.raw_value());
        Self::from_raw((product >> FRACTIONAL_PLACES) as i64)
    }
}

/// Torappu.FP.op_Division (RVA 0x99EE078).
impl Div for Fp {
    type Output = Self;

    fn div(self, rhs: Self) -> Self {
        let (x, y) = (self.raw_value(), rhs.raw_value());
        if y == 0 {
            return Self::from_raw(-ONE);
        }

        let negative = (x ^ y) < 0;
        let mut remainder = x.unsigned_abs();
        let mut divisor = y.unsigned_abs();
        let mut quotient = 0_u64;
        let mut bit = FRACTIONAL_PLACES + 1;

        while divisor & 0xf == 0 && bit >= 4 {
            divisor >>= 4;
            bit -= 4;
        }

        while remainder != 0 && bit >= 0 {
            let shift = (remainder.leading_zeros() as i32).min(bit);
            remainder <<= shift;
            bit -= shift;

            let digit = remainder / divisor;
            if digit > u64::MAX >> bit {
                return Self::from_raw(if negative { MIN_VALUE } else { MAX_VALUE });
            }

            quotient = quotient.wrapping_add(digit << bit);
            remainder = (remainder % divisor).wrapping_shl(1);
            bit -= 1;
        }

        // The extra quotient bit rounds ties away from zero before restoring the sign.
        let magnitude = (quotient.wrapping_add(1) >> 1) as i64;
        Self::from_raw(if negative { -magnitude } else { magnitude })
    }
}

/// Torappu.FP.op_UnaryNegation (RVA 0x99EEC00).
impl Neg for Fp {
    type Output = Self;

    fn neg(self) -> Self {
        Self::from_raw(self.raw_value().checked_neg().unwrap_or(MAX_VALUE))
    }
}
