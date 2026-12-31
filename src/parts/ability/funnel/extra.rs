//! MultiFunnelExtraActiveCntAbility (cs 689284): the talent that counts the funnels that others have added.
use super::super::passive::Passive;
use super::{Active, Funnels, update, whitw2};
use crate::engine::ability::AbilityClass;
use crate::engine::{BattleController, InstanceId};
use crate::entity::{AbilityRef, States};
use std::collections::BTreeMap;

#[derive(Debug)]
pub(crate) struct Extra;
/// m_abilityExtraFunnelActiveCnt, by the name of the attack.
#[derive(Clone, Default)]
struct Counts(BTreeMap<String, i32>);
impl AbilityClass for Extra {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Counts::default());
    }
    /// 30F5978
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.reset(b, a);
        *b.ability_mut(a).own.get_mut() = Counts::default();
    }
    /// 30F5BF0
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detach(b, a);
        *b.ability_mut(a).own.get_mut() = Counts::default();
    }
}

/// The first talent of `id` with the counts. The attacks of 302F108 and 302E3D4 want one that is `attached`.
pub(super) fn storage(b: &BattleController, id: InstanceId, attached: bool) -> Option<AbilityRef> {
    let unit = b.unit(id);
    (0..unit.talents.len())
        .filter(|&i| !attached || unit.talents[i].valid)
        .filter_map(|i| b.talent_ability(id, i))
        .filter(|a| !attached || unit.attached.contains(a))
        .find(|a| b.ability(a).own.find::<Counts>().is_some())
}
/// GetExtraFunnelActiveCnt 30F5B40.
pub(super) fn count(b: &BattleController, storage: Option<&AbilityRef>, a: &AbilityRef) -> i32 {
    let name = &*b.ability(a).meta.name;
    let counts = storage.map(|storage| &b.ability(storage).own.get::<Counts>().0);
    counts.and_then(|all| all.get(name)).copied().unwrap_or(0)
}

/// AddFunnelAbilityActiveCnt.Execute 32FC82C.
pub(in crate::parts) fn add(
    b: &mut BattleController,
    id: InstanceId,
    names: &[String],
    more: i32,
) -> bool {
    let Some(storage) = storage(b, id, false).filter(|_| !names.is_empty()) else {
        return false;
    };
    for name in names {
        let counts = &mut b.ability_mut(&storage).own.get_mut::<Counts>().0;
        let count = counts.entry(name.clone()).or_default();
        *count = count.wrapping_add(more);
        let Some(a) = b.named_ability(id, name) else {
            continue;
        };
        if let Some(active) = b.ability(&a).own.find::<Active>() {
            if active.remote {
                update(b, &a);
            } else {
                Funnels::join(b, &a, more);
            }
        } else {
            whitw2::join(b, &a, id);
        }
    }
    true
}
