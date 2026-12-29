use super::Fp;

/// PeriodicTimer (cs 769476): what an update takes beyond the period is lost.
#[derive(Clone, Copy)]
pub(crate) struct PeriodicTimer {
    pub period: Fp,
    pub remaining: Fp,
}

impl PeriodicTimer {
    /// Is ready at once (3E6EB58).
    pub fn new(period: Fp) -> Self {
        Self {
            period,
            remaining: Fp::from(0),
        }
    }
    /// Reset(bool) 3E6EBD4 leaves the current period intact.
    pub fn reset(&mut self, wait: bool) {
        if wait {
            self.restart();
        } else {
            self.make_ready();
        }
    }
    /// Reset(true) 3E6EBD4 and Next 3E6F188.
    pub fn restart(&mut self) {
        self.remaining = self.period;
    }
    /// Reset(false) 3E6EBD4.
    pub fn make_ready(&mut self) {
        self.remaining = Fp::from(0);
    }
    /// 3E6EF8C: stops at zero, which it asks for without a tolerance.
    pub fn update(&mut self, dt: Fp) -> bool {
        self.remaining = (self.remaining - dt).max(Fp::from(0));
        self.remaining == Fp::from(0)
    }
    /// IsZero, with the tolerance (3E6E984).
    pub fn ready(&self) -> bool {
        self.remaining.near(Fp::from(0))
    }
    /// 3E6E9F0.
    pub fn progress(&self) -> Fp {
        let one = Fp::from(1);
        if self.period == Fp::from(0) {
            return one;
        }
        (one - self.remaining / self.period).clamp(Fp::from(0), one)
    }
    /// ResetButKeepProgress 3E6EDCC.
    pub fn retime(&mut self, period: Fp) {
        let progress = self.progress();
        self.period = period;
        self.remaining = period - progress * period;
    }
}

/// PrecisePeriodicTimer (cs 792076): what an update takes beyond the period counts for the next one.
#[derive(Clone, Copy)]
pub(crate) struct PrecisePeriodicTimer {
    period: Fp,
    remaining: Fp,
}

impl PrecisePeriodicTimer {
    pub fn period(&self) -> Fp {
        self.period
    }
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
    /// PeriodicTimer.Reset(false) 3E6EBD4: the next update is ready.
    pub fn make_ready(&mut self) {
        self.remaining = Fp::from(0);
    }
    /// PeriodicTimer.SetRemainingTime 3E6EF18: not more than a period.
    pub fn set_remaining(&mut self, remaining: Fp) {
        self.remaining = remaining.min(self.period);
    }
    /// Cost timer 2733810 uses ResetButKeepProgress 3E6EDCC, unlike recovery timers.
    pub fn keep_progress(&mut self, period: Fp) {
        let progress = PeriodicTimer {
            period: self.period(),
            remaining: self.remaining,
        }
        .progress();
        self.period = period;
        self.remaining = period - progress * period;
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

/// PeriodicTicker (cs 769431): counts its own calls.
#[derive(Clone, Copy)]
pub(crate) struct PeriodicTicker {
    period: i32,
    count: i32,
}

impl PeriodicTicker {
    /// Is ready at the first call (3E6E840).
    pub const fn new(period: i32) -> Self {
        Self { period, count: 0 }
    }
    /// PeriodicTicker.Reset(true), 3E6E884.
    pub const fn waiting(period: i32) -> Self {
        Self {
            period,
            count: period,
        }
    }
    /// Reset(true) 3E6E884.
    pub fn restart(&mut self) {
        self.count = self.period;
    }
    /// Next 3E6E8CC: nothing changes while the period runs.
    pub fn next(&mut self) -> bool {
        let ready = self.count == 0;
        if ready {
            self.restart();
        }
        ready
    }
    /// Tick 3E6E8AC and Next.
    pub fn due(&mut self) -> bool {
        if self.count > 0 {
            self.count -= 1;
        }
        self.next()
    }
}

/// PeriodicTickerNoUpdateNeeded (cs 769453): waits for a frame number.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameTicker {
    period: u32,
    pub next: u32,
}

impl FrameTicker {
    /// Is ready in any frame (29CD5E4).
    pub const fn new(period: u32) -> Self {
        Self { period, next: 0 }
    }
    /// Next 29CD660: the period starts with the frame that asks, not with the one that it was ready
    /// in. While it is not ready nothing changes.
    pub fn due(&mut self, frame: u32) -> bool {
        let ready = frame >= self.next;
        if ready {
            self.next = frame.wrapping_add(self.period);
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
        let mut timer = PrecisePeriodicTimer { period, remaining };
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
        let mut timer = PrecisePeriodicTimer::new(period);
        for expected in [(2, 17_895_833), (3, 35_791_666), (2, 408), (3, 17_896_241)] {
            let count = timer.update_multiple(crate::engine::FIXED_DELTA_TIME_FP);
            assert_eq!((count, timer.remaining.raw_value()), expected);
        }
        let mut timer = PrecisePeriodicTimer::new(Fp::from_raw(143_165_440 + 42_949));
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

    /// Of 1.5 steps: what the second update takes too much is lost here and kept there.
    #[test]
    fn only_the_precise_timer_keeps_what_an_update_takes_too_much() {
        let dt = crate::engine::FIXED_DELTA_TIME_FP;
        let period = Fp::from_raw(dt.raw_value() / 2 * 3);
        let mut plain = PeriodicTimer::new(period);
        assert!(plain.ready());
        plain.restart();
        let mut precise = PrecisePeriodicTimer::new(period);
        let mut seen = [String::new(), String::new()];
        for _ in 0..6 {
            plain.update(dt);
            let ready = plain.ready();
            if ready {
                plain.restart();
            }
            precise.update(dt);
            seen[0].push(if ready { 'x' } else { '.' });
            seen[1].push(if precise.next() { 'x' } else { '.' });
        }
        assert_eq!(seen, [".x.x.x", ".xx.xx"]);
    }

    /// 30 steps are 4096 raw short of a second.
    #[test]
    fn a_second_is_over_after_30_steps_by_the_tolerance_and_after_31_without() {
        let dt = crate::engine::FIXED_DELTA_TIME_FP;
        let mut timer = PeriodicTimer::new(Fp::from(1));
        timer.restart();
        let mut left = Vec::new();
        for step in 1..=31 {
            assert_eq!(timer.update(dt), step == 31);
            if step >= 29 {
                left.push((step, timer.ready(), timer.remaining.raw_value()));
            }
        }
        assert_eq!(
            left,
            [(29, false, 143_169_536), (30, true, 4096), (31, true, 0)]
        );
    }

    #[test]
    fn a_new_period_keeps_the_progress() {
        let mut timer = PeriodicTimer::new(Fp::from(4));
        timer.remaining = Fp::from(1);
        timer.retime(Fp::from(8));
        assert_eq!((timer.period, timer.remaining), (Fp::from(8), Fp::from(2)));
        // Without a period it is done, and stays so.
        let mut none = PeriodicTimer::new(Fp::from(0));
        assert_eq!(none.progress(), Fp::from(1));
        none.retime(Fp::from(8));
        assert_eq!(none.remaining, Fp::from(0));
    }

    #[test]
    fn a_ticker_counts_its_calls_or_waits_for_a_frame() {
        let mut calls = PeriodicTicker::new(3);
        assert_eq!(
            [(); 7].map(|()| calls.due()),
            [true, false, false, true, false, false, true]
        );
        let mut frames = FrameTicker::new(3);
        let asked = [10, 12, 13, 20, 22, 23];
        assert_eq!(
            asked.map(|frame| frames.due(frame)),
            [true, false, true, true, false, true]
        );
        // As unsigned numbers, also past the last one.
        frames.next = u32::MAX;
        assert!(!frames.due(u32::MAX - 1) && frames.due(u32::MAX));
        assert_eq!(frames.next, 2);
    }
}
