use super::Unit;
use super::{AbilityRef, ComponentKey, TriggerId};

#[derive(Clone, Copy)]
pub(crate) struct Replacement {
    pub ability: ComponentKey,
    pub trigger: Option<TriggerId>,
}
use crate::engine::Fp;
use crate::stage::SpConfig;

/// The skill of an operator. Each deployment starts with a copy of the one that loading makes.
#[derive(Clone)]
pub(crate) struct Skill {
    pub config: SpConfig,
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
    /// CastSkill with [`Unit::strike`].
    Strike {
        /// Whether it enters SKILL and its selector finds its targets as its event comes. Another one strikes
        /// its own unit, beside whatever that does.
        enters: bool,
        /// `_trigger`, on whose target it is cast. It gives the SP back if its event finds none any more.
        trigger: Option<TriggerId>,
        /// `_useTriggerInManualMode`: the trigger searches first, due or not (2A62A7C).
        searches: bool,
        /// Without `_allowNoTarget`, or with `_checkHasTargetBeforeDoCast`: it does not start without that
        /// target (2A62B04, 2A62C58).
        needs: bool,
    },
}

impl Skill {
    /// BasicSkill.get_spEnough 2A55FEC, for an operator that has `sp`.
    pub fn charged(&self, sp: Fp) -> bool {
        Fp::from(self.config.cost).at_most(sp)
    }
    /// BasicSkill.get_ability 2A4EBF8: the one of its `unit` that it casts.
    pub fn ability(&self, unit: &Unit) -> AbilityRef {
        let key = match self.cast {
            Casting::Attack(by) => by.ability,
            Casting::Buff { .. } | Casting::Strike { .. } => {
                unit.combat.strike.expect("loaded with its skill")
            }
        };
        unit.parts[key.0].clone()
    }
}
