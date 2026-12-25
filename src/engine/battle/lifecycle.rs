use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BuffEvent, EnemyState, InstanceId, ObjectPtr};
use crate::entity::{Character, Unit};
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
                self.interrupt(id);
                let [dead, finished] = self.enemy_mut(id).die();
                self.change_state(id, dead);
                self.release(id);
                self.record(Event::Die { uid });
                self.change_state(id, finished);
                self.tell_killer(id, killer);
                self.clear_buffs(id, reason, killer);
                self.on_unit_destroyed(id);
            }
            Reason::ReachExit => {
                self.interrupt(id);
                let (stage, enemy, _) = self.stage_and_enemy(id);
                let exit = enemy.exit(stage);
                self.change_state(id, exit);
                self.clear_buffs(id, reason, None);
                self.release(id);
                self.on_unit_destroyed(id);
                let enemy = self.enemy(id);
                let (x, y) = enemy.map_position();
                self.reduce_life_point(enemy.life_reduction);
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

    /// Entity.OnFinish 27C0380, before the buffs of `id` hear of it and leave.
    fn tell_killer(&mut self, id: InstanceId, killer: Option<InstanceId>) {
        if let Some(killer) = killer {
            let given = Layer {
                target: Some(ObjectPtr::new(self, id)),
                ..Layer::default()
            };
            self.raise(BuffEvent::TargetKilled, killer, given);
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
        self.interrupt(id);
        let c = self.character(id);
        let (card, from) = (c.card, c.state());
        if from == Character::SKILL {
            self.stop_skill(id);
        }
        // The skill leaves after the state machine has stopped (2A511D4), before the buffs do.
        match reason {
            Reason::Death => {
                self.change_state(id, (from, Character::DEAD));
                self.release_all(id);
                self.record(Event::Die { uid });
                self.change_state(id, (Character::DEAD, Unit::FINISHED));
                self.stop_skill(id);
                self.tell_killer(id, killer);
                self.clear_buffs(id, reason, killer);
            }
            Reason::Withdraw => {
                self.change_state(id, (from, Unit::FINISHED));
                self.stop_skill(id);
                self.clear_buffs(id, reason, None);
                self.release_all(id);
            }
            Reason::ReachExit => unreachable!("only enemies reach the exit"),
        }
        self.return_card(card);
    }

    /// Every state change passes here; `to` = -1 once finished. The state entered replaces the
    /// attack clip by one without events, which loading checks (`FighterData::check_replacements`).
    /// ATTACK plays nothing before its cast, and SKILL nothing at all (2B74160), so there the clip of
    /// a cast that plays no end animation goes on.
    pub(super) fn change_state(&mut self, id: InstanceId, (from, to): (i32, i32)) {
        if self.is_enemy(id) {
            const UNBALANCE: i32 = EnemyState::Unbalance as i32;
            let registered = &mut self.object_manager.physic_objects;
            match (from, to) {
                (UNBALANCE, _) => registered.retain(|&other| other != id),
                (_, UNBALANCE) => registered.push(id),
                _ => {}
            }
        }
        if self.is_enemy(id) || to != Character::SKILL {
            self.unit_mut(id).playing = None;
        }
        // Only the front has the clip of either, which loading checks. DEAD turns to it in any case
        // (2B72194).
        if !self.is_enemy(id) {
            let (c, mut tweens) = self.character_and_tweens(id);
            c.stopped = to == Unit::FINISHED;
            match to {
                Character::STUN => c.show_front(&mut tweens),
                Character::DEAD => c.face_front(&mut tweens),
                _ => {}
            }
        }
        let uid = self.instance_uid(id);
        let event = if self.is_enemy(id) {
            Event::enemy_state(uid, from, to)
        } else {
            Some(Event::CharState { uid, from, to })
        };
        if let Some(event) = event {
            self.record(event);
        }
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
