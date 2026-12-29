//! RangedAttackWithConditionalActions checks the shooter while handing actions to each projectile.
use super::{ActionList, Class, Row, Validator, ranged, shooter};
use crate::engine::{BattleController, InstanceId, ability::AbilityClass};
use crate::entity::{AbilityRef, Assignment, HitRef, ProjectileEvent, States};
use crate::read::{Result, Rule::Data};
use std::sync::Arc;

#[derive(Debug)]
struct Conditional {
    base: ranged::Ranged<ranged::Plain>,
    groups: Vec<(Option<Validator>, i32, ActionList)>,
}

pub(in crate::parts) fn conditional(r: &mut Row<'_>) -> Result<Class> {
    let groups = r.conditional_actions()?;
    if groups
        .iter()
        .any(|(_, event, _)| *event as usize >= ProjectileEvent::ALL.len())
    {
        return Err(r.reject(
            "_conditionalActions.actionEvent",
            Data("require a projectile event from 0 to 6"),
        ));
    }
    Ok(Arc::new(Conditional {
        base: shooter(r, Ok(ranged::Plain))?,
        groups,
    }))
}

#[derive(Clone, Default)]
struct Bound {
    list: ActionList,
    hits: Vec<Option<HitRef>>,
}

impl AbilityClass for Conditional {
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Vec::<Bound>::new());
    }
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    // 303604C: each non-null validator is bound to the owner, ignoring side.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let mut bound = std::mem::take(b.ability_mut(a).own.get_mut::<Vec<Bound>>());
        bound.resize_with(self.groups.len(), Bound::default);
        for ((check, _, list), group) in self.groups.iter().zip(&mut bound) {
            if let Some(check) = check {
                b.set_validator(a, check);
            }
            // 3224070: the serialized damage node owns the cache across handouts.
            group.list = list.clone();
            group.hits.resize(list.len(), None);
            for (i, node) in list.nodes().enumerate() {
                if let Some(hit) = node.bind_hit(b, &mut group.hits[i]) {
                    group.list = group.list.with(&list.shared(i), hit);
                }
            }
        }
        *b.ability_mut(a).own.get_mut() = bound;
    }
    // 30361EC: first the basic hit, then matching groups in table order, one preprocess at the end.
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        let mut list = if event == 0 { b.basic_actions(a) } else { None };
        let owner = b.ability(a).owner.lock(b);
        for (i, (check, when, _)) in self.groups.iter().enumerate() {
            if *when != i32::from(event) {
                continue;
            }
            if let Some(v) = check {
                if !owner.is_some_and(|id| b.validator_takes(v, a, id, true)) {
                    continue;
                }
            }
            let more = &b.ability(a).own.get::<Vec<Bound>>()[i].list;
            if !more.is_empty() {
                list = Some(match list {
                    Some(own) => own.joined(more),
                    None => more.clone(),
                });
            }
        }
        let list = list?;
        b.prepare_shot(a, &list);
        Some(list)
    }
    // 30364F8 gathers all nodes without testing their conditions.
    fn purpose(&self, b: &BattleController, a: &AbilityRef) -> u8 {
        self.groups
            .iter()
            .fold(self.base.purpose(b, a), |mask, (_, _, list)| {
                mask | list.purpose()
            })
    }
}
