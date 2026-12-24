use super::ability::{AbilityId, Replacement, Selector};
use super::{Buff, Lists, Panel, Unit};
use crate::engine::{CoroutineId, Fp, Timer};
use crate::stage::{BuffCast, SpConfig, SpSource};

/// The skill of an operator. Each deployment starts with a copy of the one that loading makes.
#[derive(Clone)]
pub(crate) struct Skill {
    pub config: SpConfig,
    pub sp: Fp,
    /// SpController +40: one SP for each expiry, whatever the rate (27C67AC).
    recovery: Timer,
    /// Whether the skill holds the flag SP_RECOVER_STOPPED (BasicSkill +C8), which every gain asks
    /// for (27C6484, 27C684C). Only [`Self::stop`] and [`Self::update_recovery`]
    /// change it.
    stopped: bool,
    pub cast: Casting,
}

/// The ability of a skill, by the class of the skill.
#[derive(Clone)]
pub(crate) enum Casting {
    Buff(Box<BuffCasting>),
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

/// An ActiveBuffAbility.
#[derive(Clone)]
pub(crate) struct BuffCasting {
    pub config: BuffCast,
    /// The nodes of its buff, which hold the mode of the cast.
    pub lists: Lists,
    /// What BuffAfterAffecting puts on the operator after the effect of each cast.
    pub after: Option<Buff>,
    /// `_waitForCasting`: the cast goes on for the lifetime of the buff.
    pub lasts: bool,
    /// That of the last cast, until it comes (3118B08, +29).
    pending: Option<Buff>,
    /// What is left of the effect. It is the timer of the ability, which the cast starts with the
    /// lifetime of the buff (268DEDC); the end of the buff does not touch it.
    pub effect: Fp,
    /// The routine of its cast, which ends one frame after the buff has come, or with its lifetime.
    pub routine: Option<CoroutineId>,
}

impl BuffCasting {
    pub fn new(config: BuffCast, lists: Lists, after: Option<Buff>, lasts: bool) -> Self {
        Self {
            config,
            lists,
            after,
            lasts,
            pending: None,
            effect: Fp::from(0),
            routine: None,
        }
    }
    /// ActiveBuffAbility.get_isAffecting 303B484. While it does, it is not ready (2688E94).
    pub fn affects(&self) -> bool {
        self.routine.is_some() || !self.effect.near(Fp::from(0))
    }
    /// Starts the cast that `routine` runs.
    pub fn start(&mut self, routine: CoroutineId) {
        let lifetime = self.config.buff.lifetime;
        self.effect = lifetime.expect("the buff of a skill has a lifetime");
        self.routine = Some(routine);
        // Its OnEvent hears of the start of the cast (31189C4).
        self.pending.clone_from(&self.after);
    }
}

impl Skill {
    pub fn new(config: SpConfig, cast: Casting, panel: &Panel) -> Self {
        Self {
            sp: Fp::from(config.initial),
            recovery: Timer::new(panel.sp_period()),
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
    /// The timer of an ActiveBuffAbility counts down with the abilities of the operator, among which
    /// is that of a replacement. Returns the buff that comes in the first of these steps without the
    /// effect: AbilityStandard.OnTick 26936AC asks for it after the timer.
    #[must_use]
    pub fn tick(&mut self, dt: Fp) -> Option<Buff> {
        let Casting::Buff(cast) = &mut self.cast else {
            return None;
        };
        cast.effect = (cast.effect - dt).max(Fp::from(0));
        if cast.affects() {
            return None;
        }
        cast.pending.take()
    }
    /// BasicSkill.UpdateSpRecovery 2A58F3C, at the end of each update of the operator, so after its SP
    /// have recovered (2A52CC4), and when its attack goes back (2A6F1B8).
    pub fn update_recovery(&mut self, unit: &Unit) {
        let casts = |ability: &AbilityId| unit.abilities[ability.0].cast.is_some();
        let affects = match &self.cast {
            Casting::Buff(cast) => cast.affects(),
            Casting::Attack(by) => casts(&by.ability),
            Casting::Strike { .. } => unit.strike.as_ref().is_some_and(casts),
        };
        self.stopped = affects && !self.config.recovers_during_effect;
    }
}
