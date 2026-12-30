//! ActionArray on the owner runs once, even when the ordinary spell hit several targets.
use crate::engine::BattleController;
use crate::engine::InstanceId;
use crate::engine::ability::{AbilityClass, Animated};
use crate::engine::action::ActionList;
use crate::entity::{AbilityEvent, AbilityRef, Assignment, FinishReason, TargetSource};

#[derive(Debug)]
pub(crate) struct EmptyAbility(pub bool);
impl AbilityClass for EmptyAbility {
    /// EmptyActiveAbility 2687394 differs only in this getter.
    fn active_category(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.0
    }
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&super::passive::Passive)
    }
    fn ignores_palsy(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
}

/// DummyRangeAbility 268746C: resets its selector on SetData so unattached range helpers have an owner.
#[derive(Debug)]
pub(crate) struct DummyRange;
impl AbilityClass for DummyRange {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&EmptyAbility(false))
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        EmptyAbility(false).set_data(b, a, owner, data);
        if let Some(s) = b.ability_selector(a) {
            b.bind_selector(&s, &b.targeting(a), None);
        }
    }
}

/// ColliderControllerAbility 315B55C: ordinary EmptyAbility until a solid contact begins.
#[derive(Debug)]
pub(crate) struct ColliderController;
impl AbilityClass for ColliderController {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&EmptyAbility(false))
    }
    fn solid_contact(&self, b: &mut BattleController, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        for i in 0..b.ability(a).children.len() {
            let child = b.ability(a).children[i].0.clone();
            // 315B7A0–7B0: reuse the assigned component, not a new SetData.
            b.detach_ability(&child);
            b.attach_ability(&child, owner, false);
        }
    }
}

/// The owner is the target and the source of these actions.
pub(in crate::parts) fn run_on_owner(b: &mut BattleController, a: &AbilityRef, list: &ActionList) {
    let owner = b.ability(a).owner;
    b.within(
        |top| {
            top.ability = Some(a.clone());
            top.target = Some(owner);
            top.source = Some(owner);
        },
        |b| b.run_ability_actions(a, list),
    );
}

#[derive(Debug)]
pub(crate) struct ToOwner {
    pub base: Animated,
    pub actions: ActionList,
}
impl AbilityClass for ToOwner {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn purpose(&self, b: &BattleController, a: &AbilityRef) -> u8 {
        self.base.purpose(b, a) | self.actions.purpose()
    }
    /// 3015534: complete the base spell first, then replace source, ability and target only.
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        if !self.base.spell_start(b, a) {
            return false;
        }
        run_on_owner(b, a, &self.actions);
        true
    }
}
#[derive(Debug)]
pub(crate) struct ToTarget {
    pub base: Animated,
    pub actions: ActionList,
    pub attack: u8,
    pub dynamic: bool,
}
impl AbilityClass for ToTarget {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn attack_type(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        self.attack
    }
    fn dynamic_type(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.dynamic
    }
    /// 3015A8C: unlike ToOwner these actions participate in ordinary settlement.
    fn event_actions(
        &self,
        _: &BattleController,
        _: &AbilityRef,
        event: AbilityEvent,
    ) -> Option<ActionList> {
        (event == AbilityEvent::SpellOn).then(|| self.actions.clone())
    }
}
/// InstantActionToOwnerAbility: no attack, so it tells nobody of a spell and gains no SP for it.
#[derive(Debug)]
pub(crate) struct Instant(pub ActionList);
impl AbilityClass for Instant {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&EmptyAbility(true))
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    /// 3017738
    fn allows_no_target(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    /// 3017844
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        if b.ability(a).owner.lock(b).is_none() {
            b.finish_cast(a, FinishReason::OwnerDead, false);
            return false;
        }
        run_on_owner(b, a, &self.0);
        true
    }
}
