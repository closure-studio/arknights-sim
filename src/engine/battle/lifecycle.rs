//! The one way in which a unit leaves (chapter 14 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use super::modifier::HpSwitches;
use crate::engine::context::Layer;
use crate::engine::{BattleEvent, BuffEvent, EnemyState, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::entity::{BattleSide, Character};
use crate::math::EPS;
use crate::trace::Event;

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
    /// Whether the card of an operator comes back (26E6CF4).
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
    pub fn events(self) -> &'static [BuffEvent] {
        self.row().events
    }
    /// IfReasonIsHpZero 27C48B4.
    fn is_hp_zero(self) -> bool {
        matches!(self, Reason::HpZero | Reason::HpZeroWithNoSource)
    }
}

impl BattleController {
    /// Entity.unfinished 27B03E8.
    pub(super) fn unfinished(&self, id: InstanceId) -> bool {
        self.any_unit(id)
            .is_some_and(|unit| unit.finish_reason.is_none())
    }

    /// Character.FinishMe 2B649EC and Enemy.FinishMe 2B88870. What comes before the first line of
    /// Entity.FinishMe 27BE374 happens again for one that leaves already, of which the first reason holds.
    /// Whoever is on top of the sources of the context has killed it.
    pub(crate) fn finish_me(&mut self, id: InstanceId, reason: Reason) {
        self.record_finish(id, reason);
        if self.is_enemy(id) {
            if reason.is_hp_zero() {
                self.request_state(id, EnemyState::Dead as i32);
            }
        } else if reason.is_death() {
            // A mode that goes back here drops its cast (275DE8C).
            if reason.is_hp_zero() {
                self.raise(BuffEvent::OwnerDying, id, Layer::default());
            }
            self.request_state(id, Character::DEAD);
        }
        if !self.unfinished(id) {
            return;
        }
        self.unit_mut(id).finish_reason = Some(reason);
        self.stop_state(id);
        if self.is_enemy(id) {
            self.finish_enemy(id, reason);
        } else {
            self.finish_character(id, reason);
        }
        self.destroy_entity(id, reason);
    }

    /// The capture has each request for an operator, but one end of an enemy.
    fn record_finish(&mut self, id: InstanceId, reason: Reason) {
        let uid = self.instance_uid(id);
        if !self.is_enemy(id) {
            self.record(Event::CharFinish {
                uid,
                reason: reason as i32,
                hp: self.unit(id).hp.raw_value(),
            });
        } else if reason.is_death() && self.unfinished(id) {
            let (x, y) = self.enemy(id).map_position();
            let counts = self.running_game().counts();
            self.record(Event::Death {
                uid,
                position: (x.to_bits(), y.to_bits()),
                counts,
            });
        }
    }

    /// Enemy.ReachExit 2B8B394, and FinishWithReachExit 2B8B464 and 27B955C, which need not change the state.
    /// Only an enemy whose state changes moves on.
    pub(crate) fn reach_exit(&mut self, id: InstanceId, switches: bool) {
        if switches && self.is_enemy(id) {
            self.request_state(id, EnemyState::ReachExit as i32);
        }
        self.finish_me(id, Reason::ReachExit);
    }

    /// Entity.Suicide 27B9380. Only CheckEntitySuicide reads m_isSuicide.
    pub(crate) fn suicide(&mut self, id: InstanceId, no_source: bool) {
        if self.alive(id) {
            let force = true;
            let switches = HpSwitches { force, no_source };
            self.set_hp(id, Fp::from(0), switches, |_, _| {});
        }
    }

    /// BObject.SetDisappeared 273BBA8.
    pub(crate) fn set_disappeared(&mut self, id: InstanceId, on: bool) {
        if self.instance_uid(id) == 0 || self.unit(id).disappeared == on {
            return;
        }
        // Entity.OnBeforeDisappearChanged 27C0630.
        self.emit(UnitEvent::BeforeAppearOrDisappear, id, Layer::default());
        let event = match on {
            true => BuffEvent::BeforeDisappear,
            false => BuffEvent::BeforeAppear,
        };
        self.raise(event, id, Layer::default());
        self.unit_mut(id).disappeared = on;
        if !self.is_enemy(id) {
            // Character.OnDisappearChanged 2B6A700.
            self.emit(UnitEvent::AppearOrDisappear, id, Layer::default());
            if on {
                self.request_state(id, Character::DISAPPEAR);
            }
            return;
        }
        // Enemy.OnDisappearChanged 2B87EFC.
        if on {
            self.request_state(id, EnemyState::Disappear as i32);
        } else {
            let (stage, enemy) = self.stage_and_enemy(id);
            let direction = enemy.next_direction(stage);
            let to = enemy.route_facing(stage, direction);
            self.face_to(id, to, true, false);
        }
        self.emit(UnitEvent::AppearOrDisappear, id, Layer::default());
    }

    /// Unit.SwitchSide 2BCF81C.
    pub(crate) fn switch_side(&mut self, id: InstanceId, side: BattleSide) {
        self.unregister_unit(id);
        // Entity.SwitchSide 27BAF30.
        self.unit_mut(id).side = side;
        self.emit(UnitEvent::SideSwitch, id, Layer::default());
        self.emit(BattleEvent::UnitSwitchSide, id, Layer::default());
        self.register_unit(id);
    }

    /// Enemy.OnFinish 2B8CE8C. A state that has let it neither die nor reach the exit has not released it.
    fn finish_enemy(&mut self, id: InstanceId, reason: Reason) {
        self.leave(id, reason);
        self.release(id);
        if reason != Reason::ReachExit {
            return;
        }
        let enemy = self.enemy(id);
        let (x, y) = enemy.map_position();
        // OnEnemyReachExit 2D930A4.
        self.modify_life_point(Some(id), -enemy.life_reduction);
        // 26E7B90.
        self.emit(BattleEvent::EnemyReachedExit, id, Layer::default());
        let uid = self.instance_uid(id);
        let g = self.running_game();
        let event = Event::Finish {
            uid,
            position: (x.to_bits(), y.to_bits()),
            counts: g.counts(),
            life: g.life_point(),
        };
        self.record(event);
    }

    /// Character.OnFinish 2B6A2D0. Its skill leaves before its buffs do (2A511D4).
    fn finish_character(&mut self, id: InstanceId, reason: Reason) {
        self.finish_skill(id);
        self.leave(id, reason);
        self.release_all(id);
        if reason.row().card {
            self.return_card(self.character(id).card);
        }
    }

    /// DestroyEntity 2D8DF58 and BObject.DestroyMe 273C110.
    fn destroy_entity(&mut self, id: InstanceId, reason: Reason) {
        let exit = reason == Reason::ReachExit;
        let delay = self.unit(id).recycle_delay;
        if !self.mode.recycles_later(reason.is_death(), exit) || delay <= EPS {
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
