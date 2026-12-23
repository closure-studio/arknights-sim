use super::Fp;

const MBIG: i32 = i32::MAX;
const MSEED: i32 = 161_803_398;

/// Torappu.LegacyRandom state initialized by .ctor(int) (RVA 0x9816508).
#[derive(Clone)]
pub struct LegacyRandom {
    inext: usize,
    inextp: usize,
    seed_array: [i32; 56],
    /// How many samples it has given.
    pub(crate) drawn: u32,
}

fn difference(x: i32, y: i32) -> i32 {
    let diff = x.wrapping_sub(y);
    if diff < 0 { diff + MBIG } else { diff }
}

impl LegacyRandom {
    /// Torappu.LegacyRandom.ctor(int) (RVA 0x9816508).
    pub fn new(seed: i32) -> Self {
        let mut seed_array = [0; 56];
        let mut mj = MSEED.wrapping_sub(seed.wrapping_abs());
        let mut mk = 1;
        seed_array[55] = mj;

        for i in 1..55 {
            seed_array[21 * i % 55] = mk;
            (mj, mk) = (mk, difference(mj, mk));
        }
        for _ in 0..4 {
            for i in 1..=55 {
                let other = 1 + (i + 30) % 55;
                seed_array[i] = difference(seed_array[i], seed_array[other]);
            }
        }

        Self {
            inext: 0,
            inextp: 31,
            seed_array,
            drawn: 0,
        }
    }

    /// Torappu.LegacyRandom.Sample() (RVA 0x9816734).
    fn sample(&mut self) -> f64 {
        self.drawn += 1;
        self.inext = 1 + self.inext % 55;
        self.inextp = 1 + self.inextp % 55;
        let n = difference(self.seed_array[self.inext], self.seed_array[self.inextp]);
        self.seed_array[self.inext] = n;
        f64::from(n) * f64::from_bits(0x3E00_0000_0020_0000)
    }

    /// Torappu.LegacyRandom.Next() (RVA 0x98167C4).
    #[expect(
        clippy::should_implement_trait,
        reason = "native LegacyRandom.Next() returns a scalar i32"
    )]
    pub fn next(&mut self) -> i32 {
        (self.sample() * f64::from(MBIG)) as i32
    }

    /// Torappu.LegacyRandom.Next(int) (RVA 0x9816820).
    pub fn next_max(&mut self, max_value: i32) -> i32 {
        assert!(max_value >= 0, "max_value must be >= 0, got {max_value}");
        (self.sample() * f64::from(max_value)) as i32
    }

    /// BattleRandomWrapper.Range(int,int) (RVA 0x29CE404) → LegacyRandom.Next(int,int) (RVA 0x98168D4).
    pub fn range_int(&mut self, min: i32, max: i32) -> i32 {
        assert!(max >= min, "max must be >= min ({min}), got {max}");
        let width = max.abs_diff(min);
        if width < 2 {
            return min;
        }
        let offset = (self.sample() * f64::from(width)) as u32;
        min.wrapping_add_unsigned(offset)
    }

    /// BattleRandomWrapper.Value (RVA 0x29CE0E4) → RandomExtensions.Value (RVA 0x3B3890C).
    pub fn value(&mut self) -> f32 {
        self.sample() as f32
    }

    /// BattleRandomWrapper.Range(float,float) (RVA 0x29CE4BC) → RandomExtensions.Range (RVA 0x3B389A4).
    pub fn range_float(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.value()
    }

    /// BattleRandomWrapper.Range(FP,FP) (RVA 0x29CE62C) → RandomExtensions.Range (RVA 0x3B38A74).
    pub fn range_fp(&mut self, min: Fp, max: Fp) -> Fp {
        min + (max - min) * Fp::from_float(self.value())
    }
}
