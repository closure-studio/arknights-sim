use std::collections::HashMap;

use super::Fp;
use crate::math::EPS;
use crate::trace::Event;

const MBIG: i32 = i32::MAX;
const MSEED: i32 = 161_803_398;

/// Torappu.LegacyRandom state initialized by .ctor(int) (RVA 0x9816508).
#[derive(Clone)]
pub struct LegacyRandom {
    inext: usize,
    inextp: usize,
    seed_array: [i32; 56],
    pub(super) log: Option<Vec<Event>>,
    #[cfg(test)]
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
            log: None,
            #[cfg(test)]
            drawn: 0,
        }
    }

    /// Torappu.LegacyRandom.Sample() (RVA 0x9816734).
    fn sample(&mut self) -> f64 {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        self.inext = 1 + self.inext % 55;
        self.inextp = 1 + self.inextp % 55;
        let n = difference(self.seed_array[self.inext], self.seed_array[self.inextp]);
        self.seed_array[self.inext] = n;
        let value = f64::from(n) * f64::from_bits(0x3E00_0000_0020_0000);
        if let Some(log) = &mut self.log {
            log.push(Event::Draw {
                index: self.inext as i32,
                value: value.to_bits(),
            });
        }
        value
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
        let result = if width < 2 {
            min
        } else {
            let offset = (self.sample() * f64::from(width)) as u32;
            min.wrapping_add_unsigned(offset)
        };
        if let Some(log) = &mut self.log {
            log.push(Event::Range {
                lo: min,
                hi: max,
                result,
            });
        }
        result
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

    /// RandomExtensions.RandomVector2 (RVA 0x3B38B38): within `x` and then `y` of zero, two draws.
    pub fn vector2(&mut self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.range_float(-x, x), self.range_float(-y, y))
    }

    /// RandomExtensions.Dice (RVA 0x3B38E30), whose comparisons 99EA740 and 99E095C both allow for the
    /// tolerance. A chance within it of 0 draws nothing, a certain one does.
    pub fn dice(&mut self, probability: f32) -> Dice {
        let drawn = if probability <= EPS {
            None
        } else {
            Some(self.range_float(0., 1.))
        };
        let hit = drawn.is_some_and(|value| value <= probability + EPS);
        if let Some(log) = &mut self.log {
            log.push(Event::Dice {
                prob: probability.to_bits(),
                hit: hit.into(),
            });
        }
        Dice { hit, drawn }
    }

    /// RandomExtensions.DicePRD (RVA 0x3B38FA8): the chance grows by `base` with each failure in a row.
    /// The `max_multiplier`-th try hits without a draw; below 1 there is no such limit.
    pub fn dice_prd(
        &mut self,
        counter: &mut PrdCounter,
        key: PrdKey,
        base: f32,
        max_multiplier: i32,
    ) -> Dice {
        let tries = counter.0.get(&key).map_or(1, |failures| failures + 1);
        let dice = if max_multiplier >= 1 && tries >= max_multiplier {
            Dice {
                hit: true,
                drawn: None,
            }
        } else {
            self.dice(tries as f32 * base)
        };
        counter.0.insert(key, if dice.hit { 0 } else { tries });
        dice
    }

    /// RandomExtensions.Uniform (RVA 0x68E4C20): a single candidate is taken without a Range (68E4CF4).
    pub fn uniform<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if let [only] = items {
            return Some(only);
        }
        items.get(self.range_int(0, items.len() as i32) as usize)
    }

    /// RandomExtensions.UniformWithWeight (RVA 0x68E6788): the index of one of the `weights`. A single
    /// candidate draws too, and so does an empty list, which has none to give (68E6878, 68E693C). What
    /// rounding leaves over goes to the last.
    pub fn uniform_with_weight(&mut self, weights: &[f32]) -> Option<usize> {
        let total = weights.iter().fold(0., |sum, weight| sum + weight);
        let mut rest = self.range_float(0., total);
        for (index, &weight) in weights.iter().enumerate() {
            if rest <= weight + EPS {
                return Some(index);
            }
            rest -= weight;
        }
        weights.len().checked_sub(1)
    }

    /// RandomExtensions.Shuffle (RVA 0x68E4118): settles the first `count` places, one draw each but
    /// for the last item of all. AdvancedShuffle 68E20FC does this to a part of the list.
    pub fn shuffle<T>(&mut self, items: &mut [T], count: usize) {
        for index in 0..count.min(items.len()) {
            let other = self.range_int(index as i32, items.len() as i32);
            items.swap(index, other as usize);
        }
    }

    /// RandomExtensions.SortByWeight (RVA 0x68E4528): the indices of the `weights` by a draw for each
    /// times its weight, the highest first. Equal ones keep their order.
    pub fn sort_by_weight(&mut self, weights: &[f32]) -> Vec<usize> {
        let draw = |(index, &weight): (usize, &f32)| (self.sample() * f64::from(weight), index);
        let mut keys: Vec<_> = weights.iter().enumerate().map(draw).collect();
        keys.sort_by(|a, b| b.0.total_cmp(&a.0));
        keys.into_iter().map(|(_, index)| index).collect()
    }
}

#[test]
fn important_calls_are_in_return_order_and_keep_their_phase_across_reset() {
    use super::{BattleController, Phase, TickEvent};
    let mut b = BattleController::new(0);
    b.record_trace();
    b.random_trivial().next();
    b.random_imp().dice(0.);
    b.reset_streams();
    b.on_tick(|b, event| match event {
        TickEvent::Phase(Phase::ObjectFixedUpdate) => {
            b.random_imp().range_int(4, 5);
            b.random_imp().uniform(&[7]);
            b.random_imp().dice(1.);
        }
        TickEvent::Phase(Phase::CoroutineSimulateTick) => {
            b.random_imp().range_int(-2, 3);
        }
        _ => {}
    });
    let mut rng = LegacyRandom::new(0);
    let first = rng.sample();
    let second = rng.sample();
    let rows = b.trace().unwrap();
    assert_eq!((rows[0].frame, rows[0].phase), (0, None));
    assert_eq!(rows[0].event, Event::Dice { prob: 0, hit: 0 });
    assert!(
        rows[1..4]
            .iter()
            .all(|r| r.frame == 1 && r.phase == Some(Phase::ObjectFixedUpdate))
    );
    assert!(
        rows[4..]
            .iter()
            .all(|r| r.frame == 1 && r.phase == Some(Phase::CoroutineSimulateTick))
    );
    assert_eq!(
        rows[1..].iter().map(|r| &r.event).collect::<Vec<_>>(),
        [
            &Event::Range {
                lo: 4,
                hi: 5,
                result: 4
            },
            &Event::Draw {
                index: 1,
                value: first.to_bits()
            },
            &Event::Dice {
                prob: 1f32.to_bits(),
                hit: 1
            },
            &Event::Draw {
                index: 2,
                value: second.to_bits()
            },
            &Event::Range {
                lo: -2,
                hi: 3,
                result: -2 + (second * 5.) as i32
            },
        ]
    );
}

/// What [`LegacyRandom::dice`] has drawn, if anything, and whether it is a hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dice {
    pub hit: bool,
    pub drawn: Option<f32>,
}

/// RandomExtensions.PRDEntityHash (cs 839907): whose failures count together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrdKey {
    pub category: i32,
    pub p1: i32,
    pub p2: i32,
}

/// RandomExtensions.s_prdMultiplierDict: the failures in a row, which last for one battle (3B392D0).
#[derive(Clone, Default)]
pub struct PrdCounter(HashMap<PrdKey, i32>);
