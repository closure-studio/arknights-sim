use super::Unit;
use super::ability::{AbilityId, Replacement, Selector};
use crate::engine::{Fp, PrecisePeriodicTimer};
use crate::stage::{SpConfig, SpSource};

/// The skill of an operator. Each deployment starts with a copy of the one that loading makes.
#[derive(Clone)]
pub(crate) struct Skill {
    pub config: SpConfig,
    pub sp: Fp,
    /// SpController +40: one SP for each expiry, whatever the rate (27C67AC).
    recovery: PrecisePeriodicTimer,
    /// Whether the skill holds the flag SP_RECOVER_STOPPED (BasicSkill +C8), which every gain asks
    /// for (27C6484, 27C684C). Only [`Self::stop`] and [`Self::update_recovery`]
    /// change it.
    stopped: bool,
    pub cast: Casting,
}

/// The ability of a skill, by the class of the skill.
#[derive(Clone)]
pub(crate) enum Casting {
    /// CastSkill with [`Unit::strike`], which puts buffs on the operator and may mark a target with it.
    Buff {
        /// Whether it casts by itself as soon as it can.
        automatic: bool,
        /// Whether it enters SKILL.
        enters: bool,
    },
    /// One of the abilities of the unit.
    Attack(Replacement),
    /// CastSkill with [`Unit::strike`], which enters SKILL and whose targets this finds when its event
    /// comes. Without a `selector` it strikes its own unit, beside whatever that does.
    Strike {
        selector: Option<Selector>,
        /// Whether it starts only on a target that the selector finds first, and gives the SP back if
        /// its event finds none any more.
        aimed: bool,
    },
}

impl Skill {
    pub fn new(config: SpConfig, cast: Casting, period: Fp) -> Self {
        Self {
            sp: Fp::from(config.initial),
            recovery: PrecisePeriodicTimer::new(period),
            stopped: false,
            config,
            cast,
        }
    }
    pub fn cost(&self) -> Fp {
        Fp::from(self.config.cost)
    }
    /// BasicSkill.get_spEnough 2A55FEC.
    pub fn charged(&self) -> bool {
        self.sp >= self.cost()
    }
    /// SpController.UpdateSpRecoveryPerSec 27C6624: what is due at the old rate comes first.
    pub fn retime(&mut self, period: Fp, stopped: bool) {
        if !stopped {
            self.recover(Fp::from(0));
        }
        self.recovery.retime(period);
    }
    /// SpController.OnTick 27C67AC. While the SP is full or stopped, the timer keeps the time that
    /// has passed.
    pub fn recover(&mut self, dt: Fp) {
        if self.config.source != SpSource::Time || self.stopped || self.charged() {
            return;
        }
        let points = self.recovery.update_multiple(dt);
        self.sp = (self.sp + Fp::from(points)).min(self.cost());
    }
    /// SpController.OnOutputAttackOrHeal 27C6500 and OnTakeDamage 27C6298, by the event's `source`.
    pub fn gain(&mut self, source: SpSource) {
        if self.config.source == source && !self.stopped {
            self.sp = (self.sp + self.config.increment).min(self.cost());
        }
    }
    /// BasicSkill.ReduceSp 2A52138. Returns the SP before.
    pub fn pay(&mut self) -> Fp {
        let before = self.sp;
        self.sp = before - self.cost();
        before
    }
    /// BasicSkill.OnCastSucceed 2A5271C, the last step of a cast: it has been paid for and, if it
    /// replaces an attack, is registered (2A4EECC-2A4EEF4).
    pub fn stop(&mut self) {
        self.stopped = !self.config.recovers_during_effect;
    }
    /// ReplacementSkill._RecoverSp 2A705EC and CastSkill._RecoverSp 2A62E94, which no flag stops (`force`,
    /// 27C270C): the whole cost is the maximum.
    pub fn refund(&mut self) {
        self.sp = self.cost();
    }
    /// Nodes.ClearCharacterSp 3330C8C: no SP is left, and the first point takes a whole period
    /// (ResetSpTimer 27C60C0). Returns whether there was any.
    pub fn clear(&mut self) -> bool {
        self.recovery.restart();
        std::mem::replace(&mut self.sp, Fp::from(0)) != Fp::from(0)
    }
    /// BasicSkill.get_ability 2A4EBF8: the one of its `unit` that it casts.
    pub fn ability(&self, unit: &Unit) -> AbilityId {
        match self.cast {
            Casting::Attack(by) => by.ability,
            Casting::Buff { .. } | Casting::Strike { .. } => {
                unit.strike.expect("loaded with its skill")
            }
        }
    }
    /// BasicSkill.UpdateSpRecovery 2A58F3C, at the end of each update of the operator, so after its SP
    /// have recovered (2A52CC4), and when its attack goes back (2A6F1B8).
    pub fn update_recovery(&mut self, unit: &Unit) {
        let affects = unit.affects(self.ability(unit));
        self.stopped = affects && !self.config.recovers_during_effect;
    }
}
