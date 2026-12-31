//! What happens to a projectile in every step, and how it ends.
use super::BattleController;
use crate::engine::{Arg, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::entity::ProjectileEvent;
use crate::trace::Event;

impl BattleController {
    pub(in crate::engine) fn tick_shot(&mut self, id: InstanceId, dt: Fp) {
        let class = self.shot(id).data.class.clone();
        class.tick(self, id, dt);
    }

    /// OnTick 29E6F8C. The movement does not run in the step in which the time is over, even if it would arrive
    /// in it. Once it runs, no part asks whether another has stopped the projectile.
    pub(crate) fn common_tick_shot(&mut self, id: InstanceId, dt: Fp) {
        let uid = self.instance_uid(id);
        let shot = self.shot_mut(id);
        if shot.stopped {
            return;
        }
        let scale = match shot.movement {
            Some(_) => shot.move_scale(),
            None => Fp::from(1),
        };
        shot.time = shot.time + scale * dt;
        let follows = shot.only_graphic
            && shot.logic != crate::engine::ObjectPtr::NULL
            && shot
                .movement
                .is_some_and(|at| shot.parts[at].class.follows_logic());
        let over = shot.time >= shot.life && !follows;
        let class = shot.data.class.clone();
        let lost = |battle: &mut Self| {
            let source = battle.shot_source(id);
            class.needs_source(battle, id) && source.is_none_or(|source| !battle.alive(source))
        };
        if (over || lost(self)) && class.may_finish(self, id) {
            self.stop_shot(id);
            return;
        }
        self.each_part(id, |battle, class, me| {
            // GetTimeScale (v14): only a movement has another one.
            let own = match class.adjustable() {
                Some(_) => battle.shot(id).move_scale() * dt,
                None => dt,
            };
            class.tick(battle, me, own);
        });
        // One that a part has stopped is back in its pool.
        if self.instance_uid(id) == uid {
            let shot = self.shot(id);
            let [x, y, _] = shot.position;
            self.record(Event::Fly {
                uid,
                position: (x.to_bits(), y.to_bits()),
                reached: shot.reached.into(),
                time: shot.time.raw_value(),
            });
        }
    }

    /// OnProjectileReached 29EB6D4. The source hears of it every time, the projectile once.
    pub(crate) fn reach(&mut self, id: InstanceId) {
        if self.shot(id).data.base.reached_event {
            if let Some(source) = self.shot_source(id) {
                let own = ObjectPtr::new(self, id);
                self.emit(UnitEvent::ProjectileReached, source, Arg::Projectile(own));
            }
        }
        if std::mem::replace(&mut self.shot_mut(id).reached, true) {
            return;
        }
        self.deal_reached(id);
        // 29EB7E8.
        self.clear_when_reached(id);
    }
    /// _TryClearMainEffectWhenReachedIfNot 29EC7FC.
    pub(crate) fn clear_when_reached(&mut self, id: InstanceId) {
        if self.shot(id).data.base.clears_on_reach {
            self.clear_main_effect(id);
        }
    }
    /// ClearMainEffectIfNot 29EBBD0: without the flag the graphic half flies on and ends by itself.
    fn clear_main_effect(&mut self, id: InstanceId) {
        let shot = self.shot(id);
        let graphic = shot.graphic.lock(self);
        if let Some(graphic) = graphic.filter(|_| shot.data.base.stops_graphic) {
            self.stop_shot(graphic);
        }
    }
    /// DealProjectileReached 29EC590, by itself what a bounce does (TouchReached 29EE9E0).
    pub(crate) fn deal_reached(&mut self, id: InstanceId) {
        let uid = self.instance_uid(id);
        self.record(Event::ProjReached { uid });
        self.run_shot_actions(id, ProjectileEvent::Reached, None);
        let target = self.shot_target(id);
        let controller = &self.shot(id).data.base.controller;
        if controller.closing_on_reach {
            self.close_with(id, target);
        }
        self.each_part(id, |battle, class, me| class.reached(battle, me));
        let class = self.shot(id).data.class.clone();
        if class.forces_at_end(self, id) || class.forces_on_reach(self, id) {
            self.hit_trace(id);
        }
    }

    /// StopMe 29E22F4, which is also Interrupt 29E6308.
    pub(crate) fn stop_shot(&mut self, id: InstanceId) {
        let shot = self.shot_mut(id);
        if std::mem::replace(&mut shot.stopped, true) {
            return;
        }
        let (reached, time) = (shot.reached.into(), shot.time.raw_value());
        self.record(Event::ProjStop {
            uid: self.instance_uid(id),
            reached,
            time,
        });
        let class = self.shot(id).data.class.clone();
        class.stopped(self, id);
        self.recycle_shot(id);
    }

    /// OnProjectileStop 29EB3E8.
    pub(crate) fn common_shot_stopped(&mut self, id: InstanceId) {
        let class = self.shot(id).data.class.clone();
        if !self.shot(id).eliminated {
            if class.forces_at_end(self, id) {
                self.hit_trace(id);
            }
            if class.reaches_at_end(self, id) {
                self.reach(id);
            }
        }
        // ActionController.OnProjectileStop 29EB7F0.
        let data = self.shot(id).data.clone();
        let controller = &data.base.controller;
        if controller.detach_on_stop && !self.take_back(id, |p| &p.given) {
            return;
        }
        if controller.detach_closing && !self.take_back(id, |p| &p.closing) {
            return;
        }
        // 29EBA04: anything above can have eliminated it by now.
        if self.shot(id).eliminated {
            self.run_shot_actions(id, ProjectileEvent::Eliminate, None);
        } else {
            if !controller.closing_on_reach && !controller.closing_on_hit {
                let target = self.shot_target(id).filter(|&target| self.alive(target));
                self.close_with(id, target);
            }
            self.run_shot_actions(id, ProjectileEvent::Stop, None);
        }
        self.each_part(id, |battle, class, me| class.stopped(battle, me));
        // 29EB570: before what a class adds to its base, as the release of a harpoon (29D8718).
        self.clear_main_effect(id);
    }
}
