use super::*;
use crate::engine::{SelectorRef, ability::Channel};
use crate::stage::prefab::shipped::shipped_selector;

fn equip(b: &mut Battle, id: InstanceId) -> SelectorRef {
    let mut searches = crate::entity::Searches::default();
    let slot = shipped_selector(
        "enemy/enemy_10021_vtcar",
        2019701310075945276,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let sel = b.unit(id).selectors[slot.0].clone();
    let a = b.channel(id, Channel::Attack).unwrap();
    b.reset_selector(&sel, &b.targeting(&a), None);
    sel
}
