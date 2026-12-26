//! UpdateAtkScaleByTraitData snapshots the trait when data are assigned, not at each cast.
use crate::engine::ability::BehaviourClass;
use crate::engine::{BattleController, Fp};
use crate::entity::{AbilityRef, PartState};

#[derive(Debug)]
pub(crate) struct TraitAttack {
    pub default: f32,
    pub overwrite: bool,
}
#[derive(Clone, Copy, Default)]
struct Factor(Fp);
impl BehaviourClass for TraitAttack {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Factor::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let owner = b.ability_owner(a);
        let factor = b
            .unit(owner)
            .trait_board
            .as_ref()
            .and_then(|v| v.number("atk_scale"))
            .unwrap_or(self.default);
        b.behaviour_mut::<Factor>(a, i).0 = Fp::from_float(factor);
    }
    /// 314F144 does not replace the node, so a shot already in flight sees the change.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.scale_attack(a, b.behaviour::<Factor>(a, i).0, self.overwrite);
    }
}
