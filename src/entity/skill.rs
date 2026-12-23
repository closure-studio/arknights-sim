use super::Panel;
use crate::engine::{CoroutineId, Fp, Timer};
use crate::stage::SkillConfig;

/// The skill of an operator on the field. Each deployment makes a new one.
#[derive(Clone)]
pub(crate) struct Skill {
    pub config: SkillConfig,
    pub sp: Fp,
    /// SpController +40: one SP each time, whatever the rate (27C67AC).
    recovery: Timer,
    /// What is left of the effect. It is the timer of the ability, which the cast starts with the
    /// lifetime of the buff (268DEDC); the end of the buff does not touch it.
    effect: Fp,
    /// The routine of its cast, which ends one frame after the buff has come.
    pub cast: Option<CoroutineId>,
}

impl Skill {
    pub fn new(config: SkillConfig, panel: &Panel) -> Self {
        Self {
            sp: Fp::from(config.initial),
            recovery: Timer::new(panel.sp_period()),
            effect: Fp::from(0),
            cast: None,
            config,
        }
    }
    fn cost(&self) -> Fp {
        Fp::from(self.config.cost)
    }
    /// ActiveBuffAbility.get_isAffecting 303B484.
    fn affects(&self) -> bool {
        self.cast.is_some() || !self.effect.near(Fp::from(0))
    }
    /// SpController.OnTick 27C67AC. While the SP is full or stopped, the timer keeps the time that
    /// has passed. BasicSkill.OnTick (2A52CC4) comes later in the update, so the SP starts again
    /// one update after the effect has ended.
    pub fn recover(&mut self, dt: Fp) {
        let stopped = self.affects() && !self.config.recovers_during_effect;
        if stopped || self.sp >= self.cost() {
            return;
        }
        self.recovery.update(dt);
        while self.recovery.next() {
            self.sp = (self.sp + Fp::from(1)).min(self.cost());
        }
    }
    /// Its ability counts down with the others of the operator.
    pub fn tick(&mut self, dt: Fp) {
        self.effect = (self.effect - dt).max(Fp::from(0));
    }
    /// What CastSkill.IsAvailable (2A53820) asks of the skill itself.
    pub fn ready(&self) -> bool {
        !self.affects() && self.sp >= self.cost()
    }
    /// Starts the cast that `routine` runs and pays for it. Returns the SP before.
    pub fn start(&mut self, routine: CoroutineId) -> Fp {
        let before = self.sp;
        self.sp = before - self.cost();
        let lifetime = self.config.buff.lifetime;
        self.effect = lifetime.expect("the buff of a skill has a lifetime");
        self.cast = Some(routine);
        before
    }
    pub fn effect(&self) -> Fp {
        self.effect
    }
}
