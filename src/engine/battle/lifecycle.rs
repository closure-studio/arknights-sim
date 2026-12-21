use super::BattleController;
use crate::engine::{InstanceId, ObjectPtr};
use crate::trace::Event;

#[derive(Clone, Copy)]
pub(in crate::engine) enum Reason {
    ReachExit = 1,
    Withdraw = 4,
}

impl BattleController {
    pub(in crate::engine) fn finish_me(&mut self, id: InstanceId, reason: Reason) {
        let allocation = ObjectPtr::new(self, id);
        let uid = self.instance_uid(id);
        let host = self.unit(id).host;
        self.stop_all_battle_coroutines(host);
        self.set_coroutine_host_active(host, false);
        match reason {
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
                self.record(Event::CharState { uid, from, to: -1 });
                self.return_card(i);
            }
        }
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
