use crate::engine::{Blackboard, Fp, PrecisePeriodicTimer};
use crate::stage::{SpData, SpSource};

/// The four SpTypeIndex slots (452BA34), not four independent timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Recovery {
    pub cost: i32,
    pub charges: i32,
    pub initial: i32,
    pub kinds: i32,
    pub increments: [Fp; 4],
    pub recovers_during_effect: bool,
}

impl Recovery {
    pub fn from_data(row: &SpData, board: &Blackboard, recovers_during_effect: bool) -> Self {
        let mut kinds = row.sp_type;
        let mut increments = [Fp::from(1); 4];
        for (i, key) in Self::KEYS.iter().enumerate() {
            if let Some(value) = board.number(key) {
                kinds |= 1 << i;
                increments[i] = Fp::from_float(value);
            } else if kinds & (1 << i) != 0 {
                increments[i] = Fp::from_float(row.increment);
            }
        }
        Self {
            cost: row.cost,
            charges: row.max_charge_time,
            initial: row.initial,
            kinds,
            increments,
            recovers_during_effect,
        }
    }
    pub const KEYS: [&str; 4] = [
        "INCREASE_WITH_TIME",
        "INCREASE_WHEN_ATTACK",
        "INCREASE_WHEN_TAKEN_DAMAGE",
        "NEVER_USE",
    ];
    pub fn max_sp(self) -> i32 {
        self.cost.wrapping_mul(self.charges)
    }
}

#[derive(Clone)]
pub(crate) struct Sp {
    value: Fp,
    pub max: i32,
    pub kinds: i32,
    pub cost: i32,
    increments: [Fp; 4],
    timer: PrecisePeriodicTimer,
}

impl Sp {
    /// Entity.Init 27BCE74-F70: clamp only here, and against all charges.
    pub fn new(data: Option<&Recovery>, period: Fp) -> Self {
        let max = data.map_or(0, |d| d.max_sp());
        Self {
            value: Fp::from(data.map_or(0, |d| d.initial.min(max))),
            max,
            kinds: data.map_or(0, |d| d.kinds),
            cost: data.map_or(0, |d| d.cost),
            increments: data.map_or([Fp::from(1); 4], |d| d.increments),
            timer: PrecisePeriodicTimer::new(period),
        }
    }
    /// Entity.UpdateSpData 27BB924, SpController.Update 27C6138: no write to current SP.
    pub fn update(&mut self, data: Recovery, cost_only: bool, period: Fp) {
        self.max = data.max_sp();
        self.cost = data.cost;
        if !cost_only {
            self.kinds = data.kinds;
            self.increments = data.increments;
            self.retime(period);
        }
    }
    pub fn value(&self) -> Fp {
        self.value
    }
    pub fn set(&mut self, value: Fp) {
        self.value = value.clamp(Fp::from(0), Fp::from(self.max));
    }
    pub fn increment(&self, source: SpSource) -> Option<Fp> {
        let bit = source as i32;
        (self.kinds & bit != 0).then(|| self.increments[bit.trailing_zeros() as usize])
    }
    /// 27C67AC: the clock pauses at capacity. Casting uses a different, tolerant comparison.
    pub fn due(&mut self, dt: Fp) -> i32 {
        if self.kinds & 1 == 0 || self.value >= Fp::from(self.max) {
            return 0;
        }
        self.timer.update_multiple(dt)
    }
    pub fn retime(&mut self, period: Fp) {
        self.timer.retime(period);
    }
    pub fn restart(&mut self) {
        self.timer.restart();
    }
}
