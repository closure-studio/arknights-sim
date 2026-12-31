use super::attack::MeleeAttack;
use crate::engine::ability::{AbilityClass, Face};
use crate::engine::{BattleController as B, Fp, InstanceId, SelectorRef};
use crate::entity::{AbilityRef, SelectorId, States};

#[derive(Debug)]
pub(super) struct Centered {
    pub base: MeleeAttack,
    pub validator: Option<SelectorId>,
    pub fallback: Option<SelectorId>,
}
#[derive(Clone)]
struct Resolved(bool);

impl Centered {
    fn selectors(&self, b: &B, a: &AbilityRef) -> [Option<SelectorRef>; 2] {
        let unit = b.unit(b.ability_owner(a));
        [self.validator, self.fallback].map(|s| s.map(|s| unit.selectors[s.0].clone()))
    }
    // 301F5C4, 301FC48: validation is a singleton search, not a range scan.
    fn center(&self, b: &mut B, a: &AbilityRef) -> Option<InstanceId> {
        let [validator, fallback] = self.selectors(b, a);
        if let Some(id) = b.input_target(a).filter(|&id| b.alive(id)) {
            if let Some(s) = validator.or_else(|| b.ability_selector(a)) {
                if b.selector(&s)
                    .class
                    .clone()
                    .verify_target(b, &s, &mut vec![id])
                {
                    return Some(id);
                }
            }
        }
        b.find_targets(&fallback?)?
            .first()
            .copied()
            .filter(|&id| b.alive(id))
    }
}
impl AbilityClass for Centered {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, state: &mut States) {
        self.base.init_state(state);
        state.add(Resolved(false));
    }
    // 301EEC0, 301EF98
    fn update_selector(&self, b: &mut B, a: &AbilityRef) {
        self.base.update_selector(b, a);
        let data = b.targeting(a);
        for s in self.selectors(b, a).into_iter().flatten() {
            b.read_selector_board(&s, &data.board);
        }
    }
    // 301F110, 301F29C
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.base.reset(b, a);
        b.ability_mut(a).own.get_mut::<Resolved>().0 = false;
        let data = b.targeting(a);
        for s in self.selectors(b, a).into_iter().flatten() {
            b.reset_selector(&s, &data, None);
        }
    }
    fn extend_updated(&self, b: &mut B, a: &AbilityRef, value: Fp) {
        self.base.extend_updated(b, a, value);
        for s in self.selectors(b, a).into_iter().flatten() {
            b.extend_selector(&s, value);
        }
    }
    // 301F400
    fn face(&self, b: &mut B, a: &AbilityRef) {
        let animated = &self.base.base.base;
        if !matches!(animated.face, Face::Target) {
            return self.base.face(b, a);
        }
        if let Some(owner) = b.ability(a).owner.lock(b).filter(|&id| b.alive(id)) {
            if let Some(id) = self.center(b, a) {
                b.face_point(owner, b.ability_position(id), animated.force_face);
            } else {
                b.face_direction(owner, animated.force_face);
            }
        }
    }
    // 301F910, 301F97C
    fn cast_start(&self, b: &mut B, a: &AbilityRef) {
        b.ability_mut(a).own.get_mut::<Resolved>().0 = false;
        self.base.cast_start(b, a);
    }
    fn spell(&self, b: &mut B, a: &AbilityRef) -> bool {
        !b.ability(a).own.get::<Resolved>().0 || self.base.spell(b, a)
    }
    // 301FA1C: replace the input with a point, not a reference to the fallback.
    fn update_targets(&self, b: &mut B, a: &AbilityRef, _: bool) -> bool {
        b.ability_mut(a).own.get_mut::<Resolved>().0 = false;
        if !b.ability(a).owner.lock(b).is_some_and(|id| b.alive(id)) {
            return false;
        }
        let Some(id) = self.center(b, a) else {
            b.ability_mut(a).cast.targets.clear();
            return true;
        };
        let point = b.ability_position(id);
        let own = b.ability_mut(a);
        own.own.get_mut::<Resolved>().0 = true;
        own.cast.point = point;
        own.cast.input = None;
        self.base.update_targets(b, a, false)
    }
}
