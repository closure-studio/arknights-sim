//! SharedCharacterRangeBehaviour. The change filter and membership filter need not coincide.
use crate::engine::{
    BattleController as B, BattleEvent::AttackTilesUpdated, InstanceId, Listener, UnitEvent,
    Validator, ability::BehaviourClass,
};
use crate::entity::{AbilityEvent, AbilityRef, PartState, RangeId};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct Shared {
    pub validator: Validator,
    pub contains: Option<Validator>,
    pub range: RangeId,
    pub include: bool,
    pub only: bool,
    pub origin: bool,
    pub attach: bool,
    pub clear: bool,
}
impl Shared {
    fn accepts(&self, b: &mut B, a: &AbilityRef, id: InstanceId, v: &Validator) -> bool {
        let same = b.ability_owner(a) == id;
        (self.include || !same) && (!self.only || same) && b.validator_takes(v, a, id, false)
    }
    // 314D574: union of ordered rows, de-duplicated before building boxes.
    fn refresh(&self, b: &mut B, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        let range = b.unit(owner).ranges[self.range.0].clone();
        let mut tiles = Vec::new();
        for i in 0..b.attack_ranges().len() {
            let row = b.attack_ranges()[i].clone();
            if self.accepts(
                b,
                a,
                row.id,
                self.contains.as_ref().unwrap_or(&self.validator),
            ) {
                let list = if self.origin { row.origin } else { row.current };
                for &tile in list.iter() {
                    if !tiles.contains(&tile) {
                        tiles.push(tile);
                    }
                }
            }
        }
        b.replace_range_tiles(&range, owner, tiles);
    }
    fn unbind(b: &mut B, a: &AbilityRef, i: usize) {
        if let Some(listener) = b.behaviour_mut::<Option<Listener>>(a, i).take() {
            b.events.forget(AttackTilesUpdated, &listener);
        }
    }
    fn bind(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let owner = b.ability_owner(a);
        if !b.is_character(owner) || b.unit(owner).dummy {
            return;
        }
        Self::unbind(b, a, i);
        let this = self.clone();
        let ability = a.clone();
        let listener: Listener = Arc::new(move |b, (id, _)| {
            if b.ability(&ability)
                .owner
                .lock(b)
                .is_some_and(|x| b.alive(x))
                && id.is_some_and(|x| this.accepts(b, &ability, x, &this.validator))
            {
                this.refresh(b, &ability);
            }
        });
        b.events.listen(AttackTilesUpdated, false, &listener);
        *b.behaviour_mut(a, i) = Some(listener);
        if !self.attach {
            let ability = a.clone();
            let finish: Listener = Arc::new(move |b, _| Self::unbind(b, &ability, i));
            b.unit_mut(owner)
                .events
                .listen(UnitEvent::Finish, true, &finish);
        }
        self.refresh(b, a);
    }
}
impl BehaviourClass for Shared {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(None::<Listener>)
    }
    fn set_data(&self, b: &mut B, a: &AbilityRef, i: usize) {
        b.set_validator(a, &self.validator);
        if let Some(v) = &self.contains {
            b.set_validator(a, v);
        }
        if !self.attach {
            self.bind(b, a, i);
        }
    }
    fn event(&self, b: &mut B, a: &AbilityRef, i: usize, event: AbilityEvent) {
        match event {
            AbilityEvent::Attached if self.attach => self.bind(b, a, i),
            AbilityEvent::Detached => {
                // 314D024–40: old batches are always destroyed; the flag adds the active batch.
                let id = b.ability_owner(a);
                let range = b.unit(id).ranges[self.range.0].clone();
                b.destroy_pending(&range, self.clear);
                if self.attach {
                    Self::unbind(b, a, i);
                }
            }
            _ => {}
        }
    }
}
