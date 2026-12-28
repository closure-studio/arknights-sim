//! ActiveAbilityWrapper: its children are attached only while its cast lasts.
use super::group::children;
use crate::engine::ability::{AbilityClass, EasyToStart};
use crate::engine::{BattleController, Fp, InstanceId};
use crate::entity::{AbilityEvent, AbilityRef, Assignment, FinishReason, States, TargetSource};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Wrapper {
    pub base: EasyToStart,
    /// Which entry of the board says how long it lasts, unless it has no end.
    pub duration: Option<Arc<str>>,
    pub pre: Fp,
}
#[derive(Clone, Default)]
struct Lifetime(Fp);
impl Wrapper {
    /// 306D4CC. Consts.INFINITY_TIME is a number (268611C).
    fn read_lifetime(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let time = match &self.duration {
            Some(key) => Fp::from_float(board.number(key).unwrap_or(0.)),
            None => Fp::from(0x2bf20),
        };
        *b.ability_mut(a).own.get_mut() = Lifetime(time);
    }
    fn let_go(b: &mut BattleController, a: &AbilityRef) {
        for child in children(b, a) {
            b.detach_ability(&child);
        }
    }
}
impl AbilityClass for Wrapper {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Lifetime::default());
    }
    /// 306CBD4
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    /// 306CE50
    fn allows_no_target(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    fn pre_delay(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        self.pre
    }
    /// 306CB04
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Lifetime>().0
    }
    /// 306CC3C
    fn affecting(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.base.affecting(b, a) || !b.ability(a).cooldown.ready()
    }
    /// 306D398: they share the data as it is, unlike those of a group.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, id, data);
        for child in children(b, a) {
            b.give_ability(&child, id, data);
        }
        self.read_lifetime(b, a);
    }
    /// 306D6E4
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let Some(id) = b.ability(a).owner.lock(b) else {
            b.finish_cast(a, FinishReason::OwnerDead, false);
            return false;
        };
        for child in children(b, a) {
            b.attach_ability(&child, id, false);
        }
        self.read_lifetime(b, a);
        b.change_cooldown(a, b.cooldown(a), true, false);
        b.ability_event(a, AbilityEvent::SpellOn);
        true
    }
    /// 306D884
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        Self::let_go(b, a);
    }
    /// 306CF58
    fn stop_affect(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.stop_affect(b, a);
        if b.ability(a).owner.lock(b).is_some() {
            Self::let_go(b, a);
        }
        b.finish_cast(a, FinishReason::Normal, true);
        b.reset_cooldown(a, false);
    }
}
