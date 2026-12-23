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
    /// PrecisePeriodicTimer.isReady 3E6F1D8.
    fn ready(&self) -> bool {
        self.valid() && self.remaining.at_most(Fp::from(0))
    }
    /// Takes one expiry, if any is left (3E6F36C). HP recovery (27BF434-E0) and the cost
    /// (27343A8-73441C) loop over it.
    pub fn next(&mut self) -> bool {
        let ready = self.ready();
        if ready {
            self.remaining = self.remaining + self.period;
        }
        ready
    }
    /// UpdateMultiple 3E6F40C and NextMultiple 3E6F520: takes all the expiries of an update at once.
    /// Only the first one may come by the tolerance, which [`Self::next`] grants to each.
    pub fn update_multiple(&mut self, dt: Fp) -> i32 {
        self.update(dt);
        if !self.ready() {
            return 0;
        }
        let count = 1 + (-self.remaining / self.period).as_int().max(0);
        self.remaining = self.remaining + self.period * Fp::from(count);
        count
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

    /// By hand from the listing, for 80 a second: the third update leaves 408 raw to the next expiry,
    /// which is not the first one of that update.
    #[test]
    fn only_the_first_expiry_of_an_update_comes_by_the_tolerance() {
        let period = Fp::from(1) / Fp::from(80);
        assert_eq!(period.raw_value(), 53_687_091);
        let mut timer = Timer::new(period);
        for expected in [(2, 17_895_833), (3, 35_791_666), (2, 408), (3, 17_896_241)] {
            let count = timer.update_multiple(crate::engine::FIXED_DELTA_TIME_FP);
            assert_eq!((count, timer.remaining.raw_value()), expected);
        }
        let mut timer = Timer::new(Fp::from_raw(143_165_440 + 42_949));
        let dt = crate::engine::FIXED_DELTA_TIME_FP;
        assert_eq!(timer.update_multiple(dt), 1);
        assert_eq!(timer.remaining.raw_value(), 143_165_440 + 2 * 42_949);
    }

    #[test]
    fn expiries_and_what_is_left_follow_the_captured_ones() {
        // 70-p54 battle 1: UID 95 at 150 a second (#233813) and UID 121 at 200 (from #343702).
        check(28_633_115, 28_637_030, &[(5, 28_637_165)]);
        let ticks = [(7, 14_323_624), (7, 21_482_036), (6, 7_165_612)];
        check(21_474_836, 7_165_212, &ticks);
    }
}
