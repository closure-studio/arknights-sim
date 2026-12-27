//! SetAttributeAsDynamicVar: what an attribute of the owner is worth now, on the board of the ability.
use crate::engine::ability::BehaviourClass;
use crate::engine::{BattleController, BlackboardValue, Fp};
use crate::entity::{AbilityEvent, AbilityRef, Attribute};
use crate::math::EPS;

#[derive(Debug)]
pub(crate) struct DynamicVar {
    pub attribute: Attribute,
    pub scale: String,
    pub duration: String,
}
impl BehaviourClass for DynamicVar {
    /// 3118444
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        self.assign(b, a);
    }
    /// 3118744
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if event == AbilityEvent::Attached {
            self.assign(b, a);
        }
    }
}
impl DynamicVar {
    /// 31184AC: without a duration `dynamic_spd` stays as it is.
    fn assign(&self, b: &mut BattleController, a: &AbilityRef) {
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return;
        };
        let board = b.ability(a).board.clone();
        let scale = if self.scale.is_empty() {
            Fp::from(1)
        } else {
            b.fp(Some(&board), &self.scale, 1.)
        };
        let value = b.unit(owner).get(self.attribute) * scale;
        let number = |value: Fp| BlackboardValue::Number(value.as_float());
        b.write(Some(&board), "dynamic", number(value));
        let time = b.board(Some(&board)).number(&self.duration);
        // MathUtil.GT 99EA740
        if let Some(time) = time.filter(|&time| time > EPS) {
            let speed = value / Fp::from_float(time);
            b.write(Some(&board), "dynamic_spd", number(speed));
        }
    }
}
