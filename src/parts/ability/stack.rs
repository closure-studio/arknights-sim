//! BrownbTalent_1: whoever hits the same target again gives itself another buff of a stack.
use super::passive::Passive;
use crate::engine::ability::AbilityClass;
use crate::engine::{BattleController, InstanceId, ObjectPtr};
use crate::entity::{AbilityRef, Assignment, Attachment, BuffData, States};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct SameTargetStack {
    pub buff: Arc<BuffData>,
    /// `_targetFamilyMask`.
    pub families: u32,
    /// `_onlyApplyOnFirstSpell` and `_ignoreOwnerAsTarget`.
    pub first_only: bool,
    pub not_itself: bool,
}
#[derive(Clone, Copy, Default)]
struct Hits {
    last: Option<ObjectPtr>,
    /// m_lastOverrideGroup.
    group: Option<u32>,
    /// m_additionalStackCnt.
    extra: i32,
}
fn own<'b>(b: &'b mut BattleController, a: &AbilityRef) -> &'b mut Hits {
    b.ability_mut(a).own.get_mut()
}
impl AbilityClass for SameTargetStack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Hits::default());
    }
    /// 30BEB2C: whom it has hit last stays.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        own(b, a).extra = 0;
    }
    /// 30BEBF8
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        Passive.attach(b, a, owner, dummy);
        if b.has_skill(owner) {
            let extra = b.skill(owner).board.int("max_stack_cnt");
            own(b, a).extra = extra.unwrap_or(0);
        }
    }
    /// 30BF080
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        let (data, first_only, not_itself) = (self.buff.clone(), self.first_only, self.not_itself);
        let extra = Attachment {
            by: a.clone(),
            behaviour: None,
            families: self.families,
            // 30BEDCC
            apply: Arc::new(move |b, by, target, source, attack, _| {
                let attack = attack.and_then(|attack| attack.lock(b));
                let later = first_only && attack.is_some_and(|attack| !b.at_precast(&attack));
                let Some(owner) = source.filter(|&id| !(later || not_itself && id == target))
                else {
                    return;
                };
                let last = own(b, by).last.and_then(|last| last.lock(b));
                if last != Some(target) {
                    if let Some(key) = data.group() {
                        b.clear_override_group(owner, key);
                    }
                    own(b, by).last = Some(ObjectPtr::new(b, target));
                }
                let Some(buff) = b.give_ability_buff(by, owner, &data) else {
                    return;
                };
                let group = b.unit(owner).buffs.override_group(buff.uid);
                let state = own(b, by);
                if group.is_some() && state.group != group {
                    state.group = group;
                    let extra = state.extra;
                    b.unit_mut(owner).buffs.extend_stack_limit(buff.uid, extra);
                }
            }),
        };
        b.unit_mut(b.ability_owner(a)).register_attachment(extra);
    }
    /// 30BF110
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detached(b, a);
        if let Some(owner) = b.ability(a).owner.lock(b) {
            b.unit_mut(owner).unregister_attachment(a, None);
        }
    }
}
