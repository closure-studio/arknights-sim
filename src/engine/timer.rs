use super::Fp;

/// PrecisePeriodicTimer (cs 792076): what an update takes beyond the period counts for the next one.
#[derive(Clone, Copy)]
pub(crate) struct Timer {
    period: Fp,
    remaining: Fp,
}

impl Timer {
    /// Waits a first period (3E6EC4C). With a period not above zero it never expires.
    pub fn new(period: Fp) -> Self {
        Self {
            period,
            remaining: period,
        }
    }
    /// PeriodicTimer.Reset(true) 3E6EBD4.
    pub fn restart(&mut self) {
        self.remaining = self.period;
    }
    /// PeriodicTimer.ResetButKeepPastTime 3E6ED00, or MarkInvalid 3E6EEB8 for a period not above zero.
    pub fn retime(&mut self, period: Fp) {
        let zero = Fp::from(0);
        if period <= zero {
            *self = Self::new(period);
            return;
        }
        let past = self.period - self.remaining;
        self.period = period;
        self.remaining = (period - past).max(zero);
    }
    /// PeriodicTimer.isValid 3E6E8EC, which every caller asks before the update.
    fn valid(&self) -> bool {
        self.period.above(Fp::from(0))
    }
    /// 3E6F2D4: unlike the timer of an ability it goes below zero.
    pub fn update(&mut self, dt: Fp) {
        if self.valid() {
            self.remaining = self.remaining - dt;
        }
    }
    /// Takes one expiry, if any is left (3E6F1D8, 3E6F36C).
    pub fn next(&mut self) -> bool {
        let ready = self.valid() && self.remaining.at_most(Fp::from(0));
        if ready {
            self.remaining = self.remaining + self.period;
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(period: i64, remaining: i64, ticks: &[(u32, i64)]) {
        let [period, remaining] = [period, remaining].map(Fp::from_raw);
        let mut timer = Timer { period, remaining };
        for &expected in ticks {
            timer.update(crate::engine::FIXED_DELTA_TIME_FP);
            let mut expiries = 0;
            while timer.next() {
                expiries += 1;
            }
            assert_eq!((expiries, timer.remaining.raw_value()), expected);
        }
    }

    #[test]
    fn expiries_and_what_is_left_follow_the_captured_ones() {
        // 70-p54 battle 1: UID 95 at 150 a second (#233813) and UID 121 at 200 (from #343702).
        check(28_633_115, 28_637_030, &[(5, 28_637_165)]);
        let ticks = [(7, 14_323_624), (7, 21_482_036), (6, 7_165_612)];
        check(21_474_836, 7_165_212, &ticks);
    }
}
