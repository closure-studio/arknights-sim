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
