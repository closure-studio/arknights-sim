use crate::engine::{Fp, PrecisePeriodicTimer};
use crate::stage::{SpConfig, SpSource};

/// Entity.m_sp and maxSp with the SpController (cs 490560) of the unit.
#[derive(Clone)]
pub(crate) struct Sp {
    value: Fp,
    /// The most there can be.
    pub max: i32,
    /// m_spType, a set of the bits of SpType: a unit without a skill gets SP from nothing.
    pub kinds: i32,
    /// m_spCost.
    pub cost: i32,
    /// m_increments, which has the same for each of the `kinds` (452BB78-D0).
    pub increment: Fp,
    /// m_spRecoverTimer: one SP for each expiry, whatever the rate (27C67AC).
    timer: PrecisePeriodicTimer,
}

impl Sp {
    /// Entity.Init 27BCE74-F70 with SpController.Reset 27C5F5C, for a unit that gets a natural SP in each
    /// `period`. `None` is SpData.GetDefault 452B990, for want of a skill.
    pub fn new(data: Option<&SpConfig>, period: Fp) -> Self {
        // One charge, which loading checks (452BC28).
        let cost = data.map_or(0, |data| data.cost);
        Self {
            value: Fp::from(data.map_or(0, |data| data.initial)),
            max: cost,
            kinds: data.map_or(0, |data| data.source as i32),
            cost,
            increment: data.map_or(Fp::from(1), |data| data.increment),
            timer: PrecisePeriodicTimer::new(period),
        }
    }
    pub fn value(&self) -> Fp {
        self.value
    }
    /// DoSetSpInternal 27BDD18, for a unit that is alive.
    pub fn set(&mut self, value: Fp) {
        self.value = value.clamp(Fp::from(0), Fp::from(self.max));
    }
    /// What one event of `source` brings, if it brings any (27C6330, 27C658C).
    pub fn increment(&self, source: SpSource) -> Option<Fp> {
        (self.kinds & source as i32 != 0).then_some(self.increment)
    }
    /// SpController.OnTick 27C67AC for SP that nothing stops: how many have come. While they are full, the
    /// timer keeps the time that has passed.
    pub fn due(&mut self, dt: Fp) -> i32 {
        if self.increment(SpSource::Time).is_none() || self.value >= Fp::from(self.max) {
            return 0;
        }
        self.timer.update_multiple(dt)
    }
    /// SpController.UpdateSpRecoveryPerSec 27C66F4-C67A4, after what is due at the old rate.
    pub fn retime(&mut self, period: Fp) {
        self.timer.retime(period);
    }
    /// ResetSpTimer 27C60C0.
    pub fn restart(&mut self) {
        self.timer.restart();
    }
}
