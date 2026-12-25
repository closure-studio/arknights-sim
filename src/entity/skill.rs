use super::Unit;
use super::ability::{AbilityId, Replacement, Selector};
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
    /// BasicSkill.get_spEnough 2A55FEC, for an operator that has `sp`.
    pub fn charged(&self, sp: Fp) -> bool {
        Fp::from(self.config.cost).at_most(sp)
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
}
