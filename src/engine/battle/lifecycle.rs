//! The one way in which a unit leaves (chapter 14 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use super::modifier::HpSwitches;
use crate::engine::context::Layer;
use crate::engine::{Arg, BattleEvent, BuffEvent, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::entity::BattleSide;
use crate::math::EPS;

/// Entity.FinishReason (cs 490796), by number. NONE is no reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    ReachExit = 1,
    HpZero,
    Falldown,
    Withdraw,
    DeadlikeWithdraw,
    SilentWithdraw,
    Other,
    HpZeroWithNoSource,
    Replaced,
    RespawnSelf,
    MoveLikeRespawnSelf,
    MoveLikeRespawnExternal,
}

struct Row {
    reason: Reason,
    /// IfReasonIsDeath 27C043C.
    death: bool,
    /// See 26E6CF4.
    card: bool,
    /// What each of its buffs hears, one after another (275D5B0). OwnerKilledByMainTarget needs a killer.
    events: &'static [BuffEvent],
}

macro_rules! reasons {
    ($($reason:ident $death:literal $card:literal [$($event:ident)*];)+) => {
        static REASONS: [Row; 12] = [$(Row {
            reason: Reason::$reason,
            death: $death,
            card: $card,
            events: &[$(BuffEvent::$event),*],
        },)+];
    };
}

reasons! {
    ReachExit false true [OwnerReachExit OwnerFinish];
    HpZero true true [OwnerKilled OwnerKilledByMainTarget OwnerFinish];
    Falldown true true [OwnerKilled OwnerKilledByMainTarget OwnerFinish];
    Withdraw false true [OwnerFinish];
    DeadlikeWithdraw true true [OwnerKilled OwnerKilledByMainTarget OwnerFinish];
    SilentWithdraw false true [OwnerFinish];
    Other false true [OwnerFinish];
    HpZeroWithNoSource true true [OwnerKilled OwnerFinish];
    Replaced false true [OwnerFinish];
    RespawnSelf false false [OwnerFinish];
    MoveLikeRespawnSelf false false [OwnerFinish];
    MoveLikeRespawnExternal false true [OwnerFinish];
}

impl Reason {
    fn row(self) -> &'static Row {
        let row = REASONS.iter().find(|row| row.reason == self);
        row.expect("the table has all of them")
    }
    pub fn is_death(self) -> bool {
        self.row().death
    }
    /// Whether the card of an operator comes back.
    pub fn returns_card(self) -> bool {
        self.row().card
    }
    pub fn events(self) -> &'static [BuffEvent] {
        self.row().events
    }
    /// IfReasonIsHpZero 27C48B4.
    pub fn is_hp_zero(self) -> bool {
        matches!(self, Reason::HpZero | Reason::HpZeroWithNoSource)
    }
}

impl BattleController {
    /// Entity.unfinished 27B03E8.
    pub(crate) fn unfinished(&self, id: InstanceId) -> bool {
        self.any_unit(id)
            .is_some_and(|unit| unit.finish_reason.is_none())
    }

    /// What a class does before it happens again for one that leaves already, of which the first reason holds.
    /// Whoever is on top of the sources of the context has killed it.
    pub(crate) fn common_finish_me(&mut self, id: InstanceId, reason: Reason) {
        if !self.unfinished(id) {
            return;
        }
        self.unit_mut(id).finish_reason = Some(reason);
        self.stop_state(id);
        self.on_finish(id, reason);
        self.mode.clone().destroy_entity(self, id, reason);
    }

    pub(crate) fn common_reach_exit(&mut self, id: InstanceId, _: bool) {
        self.finish_me(id, Reason::ReachExit);
    }

    /// Entity.Suicide 27B9380. Only CheckEntitySuicide reads m_isSuicide.
    pub(crate) fn suicide(&mut self, id: InstanceId, no_source: bool, skip_reborn: bool) {
        if self.alive(id) {
            let switches = HpSwitches {
                force: true,
                no_source,
                skip_reborn,
            };
            self.set_hp(id, Fp::from(0), switches);
        }
    }

    /// BObject.SetDisappeared 273BBA8.
    pub(crate) fn set_disappeared(&mut self, id: InstanceId, on: bool) {
        if self.instance_uid(id) == 0 {
            return;
        }
        // PreviewCursor.OnDisappearChanged 2C0520C has no entity callbacks.
        if let Some(preview) = self.any_preview_mut(id) {
            if preview.disappeared != on {
                preview.disappeared = on;
            }
            return;
        }
        if self.unit(id).disappeared == on {
            return;
        }
        // Entity.OnBeforeDisappearChanged 27C0630.
        self.emit(UnitEvent::BeforeAppearOrDisappear, id, Arg::On(on));
        let event = match on {
            true => BuffEvent::BeforeDisappear,
            false => BuffEvent::BeforeAppear,
        };
        self.raise(event, id, Layer::default());
        self.unit_mut(id).disappeared = on;
        self.disappear_changed(id, on);
    }

    pub(crate) fn common_disappear_changed(&mut self, id: InstanceId, on: bool) {
        self.emit(UnitEvent::AppearOrDisappear, id, Arg::On(on));
    }

    /// Unit.SwitchSide 2BCF81C.
    pub(crate) fn switch_side(&mut self, id: InstanceId, side: BattleSide) {
        self.unregister_unit(id);
        // Entity.SwitchSide 27BAF30.
        self.unit_mut(id).update_side_and_layer(side);
        self.emit(UnitEvent::SideSwitch, id, Arg::Nothing);
        self.emit(BattleEvent::UnitSwitchSide, id, Arg::Nothing);
        self.register_unit(id);
        // 2BCF8F0.
        self.overflow_palsy(id, 0);
    }

    /// GameObjectPool._RecycleInternal 49FCF50: OnRecycle with all its listeners (49FD058), then the object goes off
    /// (49FD074), which ends the contacts of its colliders.
    pub(crate) fn recycle_unit(&mut self, id: InstanceId) {
        let old = ObjectPtr::new(self, id);
        self.on_recycle(id);
        self.recycle_colliders(id, old);
    }

    /// DestroyEntity 2D8DF58 and BObject.DestroyMe 273C110.
    pub(crate) fn destroy_entity(&mut self, id: InstanceId, reason: Reason) {
        if !reason.is_death() && reason != Reason::ReachExit {
            return self.recycle_unit(id);
        }
        let delay = self.recycle_delay(id);
        if delay <= EPS {
            return self.recycle_unit(id);
        }
        let allocation = ObjectPtr::new(self, id);
        let pool = self.running_game().pool_host;
        self.invoke_async_fixed_seconds(
            Some(pool),
            move |battle| {
                if let Some(id) = allocation.lock(battle) {
                    battle.recycle_unit(id);
                }
            },
            delay,
        );
    }
}
