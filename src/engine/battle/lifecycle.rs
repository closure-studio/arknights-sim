use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BattleEvent, BuffEvent, EnemyState, InstanceId, ObjectPtr};
use crate::entity::Character;
use crate::trace::Event;

#[derive(Clone, Copy)]
pub(super) enum Reason {
    ReachExit = 1,
    Death = 2,
    Withdraw = 4,
}

impl BattleController {
    pub(super) fn finish_me(&mut self, id: InstanceId, reason: Reason) {
        self.finish_by(id, reason, None);
    }

    /// [`Self::finish_me`] for a unit that `killer` has killed, if it is still an object.
    pub(super) fn finish_by(&mut self, id: InstanceId, reason: Reason, killer: Option<InstanceId>) {
        if self.is_enemy(id) {
            self.finish_enemy(id, reason, killer);
        } else {
            self.finish_character(id, reason, killer);
        }
        self.destroy_entity(id, reason);
    }

    fn finish_enemy(&mut self, id: InstanceId, reason: Reason, killer: Option<InstanceId>) {
        let uid = self.instance_uid(id);
        match reason {
            Reason::Death => {
                let (x, y) = self.enemy(id).map_position();
                let counts = self.running_game().counts();
                self.record(Event::Death {
                    uid,
                    position: (x.to_bits(), y.to_bits()),
                    counts,
                });
                self.request_state(id, EnemyState::Dead as i32);
                self.stop_state(id);
                self.leave(id, reason, killer);
            }
            Reason::ReachExit => {
                let (stage, enemy, _) = self.stage_and_enemy(id);
                enemy.pass_exit(stage);
                self.request_state(id, EnemyState::ReachExit as i32);
                self.stop_state(id);
                self.leave(id, reason, None);
                self.release(id);
                let enemy = self.enemy(id);
                let (x, y) = enemy.map_position();
                // OnEnemyReachExit 2D930A4.
                self.modify_life_point(Some(id), -enemy.life_reduction);
                // 26E7B90.
                self.emit(BattleEvent::EnemyReachedExit, id, Layer::default());
                let g = self.running_game();
                let event = Event::Finish {
                    uid,
                    position: (x.to_bits(), y.to_bits()),
                    counts: g.counts(),
                    life: g.life_point(),
                };
                self.record(event);
            }
            Reason::Withdraw => unreachable!("only characters withdraw"),
        }
    }

    fn finish_character(&mut self, id: InstanceId, reason: Reason, killer: Option<InstanceId>) {
        let uid = self.instance_uid(id);
        self.record(Event::CharFinish {
            uid,
            reason: reason as i32,
            hp: self.unit(id).hp.raw_value(),
        });
        // OnOwnerDying 275DE8C, before the state machine leaves for DEAD (2B64B54-C8): a mode that
        // goes back here drops its cast. A withdrawal has done this with its refund.
        if let Reason::Death = reason {
            self.raise(BuffEvent::OwnerDying, id, Layer::default());
        }
        let card = self.character(id).card;
        // The skill leaves after the state machine has stopped (2A511D4), before the buffs do.
        match reason {
            Reason::Death => {
                self.request_state(id, Character::DEAD);
                self.stop_state(id);
                self.finish_skill(id);
                self.leave(id, reason, killer);
            }
            Reason::Withdraw => {
                self.stop_state(id);
                self.finish_skill(id);
                self.leave(id, reason, None);
                self.release_all(id);
            }
            Reason::ReachExit => unreachable!("only enemies reach the exit"),
        }
        self.return_card(card);
    }

    // DestroyEntity 2D8DFFC–2D8E034; Enemy.OnReset 2B87378 sets the delay.
    fn destroy_entity(&mut self, id: InstanceId, reason: Reason) {
        match reason {
            Reason::Death | Reason::ReachExit => (),
            Reason::Withdraw => return self.recycle_unit(id),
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
            1.0,
        );
    }
}
