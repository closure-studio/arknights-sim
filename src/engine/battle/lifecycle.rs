use super::BattleController;
use crate::engine::{InstanceId, ObjectPtr};
use crate::trace::Event;

#[derive(Clone, Copy)]
pub(in crate::engine) enum Reason {
    ReachExit = 1,
    Death = 2,
    Withdraw = 4,
}

impl BattleController {
    pub(in crate::engine) fn finish_me(&mut self, id: InstanceId, reason: Reason) {
        let allocation = ObjectPtr::new(self, id);
        let uid = self.instance_uid(id);
        let host = self.unit(id).host;

        match reason {
            Reason::Death => {
                let (x, y) = self.enemy(id).map_position();
                let counts = self.running_game().counts();
                self.record(Event::Death {
                    uid,
                    position: (x.to_bits(), y.to_bits()),
                    counts,
                });
                self.end_cast(id, super::attack::End::Owner);
                let from = self.enemy(id).state().unwrap() as i32;
                self.record(Event::EnemyState { uid, from, to: 5 });
                self.release(id);
                self.enemy_mut(id).die();
                self.record(Event::EnemyState {
                    uid,
                    from: 5,
                    to: -1,
                });
                self.on_unit_destroyed(id);
            }
            Reason::ReachExit => {
                let (x, y) = self.enemy(id).map_position();
                self.on_unit_destroyed(id);
                self.reduce_life_point();
                if allocation.lock(self).is_none() {
                    return;
                }
                let g = self.running_game();
                let event = Event::Finish {
                    uid,
                    position: (x.to_bits(), y.to_bits()),
                    counts: g.counts(),
                    life: g.life_point(),
                };
                self.record(event);
            }
            Reason::Withdraw => {
                let c = self.character(id);
                let (i, from, hp) = (c.card, c.state(), c.unit.hp.raw_value());
                self.record(Event::CharFinish {
                    uid,
                    reason: reason as i32,
                    hp,
                });
                self.end_cast(id, super::attack::End::Owner);
                self.record(Event::CharState { uid, from, to: -1 });
                self.release_all(id);
                self.return_card(i);
            }
        }
        self.set_coroutine_host_active(host, false);
        self.destroy_entity(id, reason);
    }

    // DestroyEntity 2D8DFFC–2D8E034; Enemy.OnReset 2B87378 sets the delay.
    fn destroy_entity(&mut self, id: InstanceId, reason: Reason) {
        if matches!(reason, Reason::Withdraw) {
            self.recycle_unit(id);
            return;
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
