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
        let uid = self.instance_uid(id);
        let enemy = self.is_enemy(id);
        if !enemy {
            self.record(Event::CharFinish {
                uid,
                reason: reason as i32,
                hp: self.unit(id).hp.raw_value(),
            });
        } else if matches!(reason, Reason::Death) {
            let (x, y) = self.enemy(id).map_position();
            let counts = self.running_game().counts();
            self.record(Event::Death {
                uid,
                position: (x.to_bits(), y.to_bits()),
                counts,
            });
        }
        self.end_cast(id, super::attack::End::Owner);
        if enemy {
            if matches!(reason, Reason::Death) {
                let [dead, stop] = self.enemy_mut(id).die(uid);
                self.record(dead);
                self.release(id);
                self.record(Event::Die { uid });
                self.record(stop);
            } else {
                self.release(id);
            }
            self.on_unit_destroyed(id);
            if matches!(reason, Reason::ReachExit) {
                let (x, y) = self.enemy(id).map_position();
                self.reduce_life_point();
                let g = self.running_game();
                let event = Event::Finish {
                    uid,
                    position: (x.to_bits(), y.to_bits()),
                    counts: g.counts(),
                    life: g.life_point(),
                };
                self.record(event);
            }
        } else {
            let c = self.character(id);
            let (i, from) = (c.card, c.state());
            if matches!(reason, Reason::Death) {
                self.record(Event::CharState { uid, from, to: 6 });
                self.release_all(id);
                self.record(Event::Die { uid });
                self.record(Event::CharState {
                    uid,
                    from: 6,
                    to: -1,
                });
            } else {
                self.record(Event::CharState { uid, from, to: -1 });
                self.release_all(id);
            }
            self.return_card(i);
        }
        self.destroy_entity(id, reason);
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
