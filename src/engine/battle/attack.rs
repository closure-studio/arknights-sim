use super::{BattleController, Reason};
use crate::engine::{
    Fp, InstanceId, ObjectPtr, Routine, Step, wait_for_fixed_seconds_fp,
    wait_while_for_fixed_seconds_fp,
};
use crate::entity::Cast;
use crate::trace::Event;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum End {
    Normal = 0,
    Owner = 1,
    Lost = 3,
}

fn due(in_frames: &mut u8) -> bool {
    if *in_frames == 0 {
        *in_frames = 2;
        true
    } else {
        *in_frames -= 1;
        false
    }
}
impl BattleController {
    pub(in crate::engine) fn tick_character(&mut self, id: InstanceId) {
        let dt = self.delta_play_time_fp();
        let uid = self.instance_uid(id);
        let c = self.character_mut(id);
        let poll = c.born_remaining <= Fp::from(0);
        if let Some((from, to)) = c.tick(dt) {
            self.record(Event::CharState { uid, from, to });
        }
        self.tick_attack(id, poll);
        if due(&mut self.character_mut(id).search_in) {
            self.search(id);
        }
    }
    // Entity 27C36B0–3738: state first, then cooldown except on the cast frame.
    pub(in crate::engine) fn tick_attack(&mut self, id: InstanceId, poll: bool) {
        let unit = self.unit(id);
        if unit.playback.is_none() {
            return;
        }
        if poll && unit.cast.is_none() && unit.cooldown < Fp::EN5 && self.next_attack(id) {
            return;
        }
        self.unit_mut(id).cooldown =
            (self.unit(id).cooldown - self.delta_play_time_fp()).max(Fp::from(0));
    }
    // SelectorTrigger uses an absolute deadline (29CD504, 29CD690), unlike block polls.
    fn selector_due(&mut self, id: InstanceId) -> bool {
        let now = self.fixed_frame_cnt();
        let next = &mut self.unit_mut(id).next_search;
        if now < *next {
            return false;
        }
        *next = now.wrapping_add(3);
        true
    }
    pub(in crate::engine) fn attack_from_move(&mut self, id: InstanceId) -> Option<InstanceId> {
        let e = self.enemy(id);
        let radius = e.radius?;
        if e.state() != Some(crate::engine::EnemyState::Move)
            || e.blocker.is_some()
            || e.unit.cooldown >= Fp::EN5
            || e.unit.playback.is_none()
        {
            return None;
        }
        let (x, y) = e.map_position();
        if !self.selector_due(id) {
            return None;
        }
        // CircleRange against the default character collider. No ranged priority model.
        self.game().unwrap().deployed().find(|&target| {
            let (a, b) = self.character(target).tile.center();
            (a - x) * (a - x) + (b - y) * (b - y) <= (radius + 0.25) * (radius + 0.25)
        })
    }
    fn target(&self, id: InstanceId) -> Option<InstanceId> {
        if self.is_enemy(id) {
            return self.enemy(id).blocker;
        }
        let c = self.character(id);
        let ranged = c.unit.playback.unwrap().ranged;
        if let Some(&enemy) = c.blocked.first().filter(|_| !ranged) {
            return Some(enemy);
        }
        let range = &self.game().unwrap().run.squad[c.card].range;
        let (x, y) = c.tile.center();
        // shortcut: first overlap outside the block list; add priority weights with ranged attacks.
        self.enemies().find_map(|(id, e)| {
            if e.state().is_none() || (!ranged && !e.ground) {
                return None;
            }
            let (a, b) = e.map_position();
            let (dx, dy) = (a - x, b - y);
            let (col, row) = match c.direction {
                0 => (dy, -dx),
                1 => (dx, dy),
                2 => (-dy, dx),
                3 => (-dx, -dy),
                _ => unreachable!(),
            };
            range
                .iter()
                .any(|&(i, j)| {
                    let a = ((i - col).abs() - 0.5).max(0.);
                    let b = ((j - row).abs() - 0.5).max(0.);
                    a * a + b * b <= 0.01
                })
                .then_some(id)
        })
    }
    fn next_attack(&mut self, id: InstanceId) -> bool {
        let uid = self.instance_uid(id);
        if !self.is_enemy(id) && !self.selector_due(id) {
            return false;
        }
        let target = self.target(id);
        if self.is_enemy(id) {
            if target.is_none() {
                self.enemy_mut(id).resume_move();
                self.record(Event::EnemyState {
                    uid,
                    from: 3,
                    to: 1,
                });
            }
        } else {
            let c = self.character_mut(id);
            let from = c.state();
            c.attacking = target.is_some();
            let to = c.state();
            if from != to {
                self.record(Event::CharState { uid, from, to });
            }
        }
        let Some(target) = target else {
            return false;
        };
        self.cast(id, target);
        true
    }
    pub(in crate::engine) fn cast(&mut self, id: InstanceId, target: InstanceId) {
        let uid = self.instance_uid(id);
        let u = self.unit_mut(id);
        let p = u.playback.unwrap();
        u.cooldown = p.period;
        let start = self.fixed_play_time();
        let ptr = ObjectPtr::new(self, target);
        #[derive(Clone, Copy)]
        enum Phase {
            Start,
            Spell,
            Finish,
        }
        let mut phase = Phase::Start;
        let routine = self.start_battle_coroutine(
            None,
            Routine::new(move |battle| match phase {
                Phase::Start => {
                    phase = Phase::Spell;
                    Step::Child(wait_while_for_fixed_seconds_fp(
                        move |b| !b.unit(id).cast.unwrap().fired,
                        p.duration,
                    ))
                }
                Phase::Spell => {
                    let Some(target) = ptr.lock(battle).filter(|&t| {
                        battle.unit(t).hp > Fp::EN5
                            && (!battle.is_enemy(t) || battle.enemy(t).state().is_some())
                    }) else {
                        battle.end_cast(id, End::Lost);
                        return Step::Done;
                    };
                    battle.record(Event::Effect {
                        uid,
                        target: battle.instance_uid(target),
                    });
                    if !p.ranged {
                        battle.damage(id, target);
                    }
                    phase = Phase::Finish;
                    Step::Child(wait_for_fixed_seconds_fp(
                        p.duration - (battle.fixed_play_time() - start),
                    ))
                }
                Phase::Finish => {
                    battle.end_cast(id, End::Normal);
                    Step::Done
                }
            }),
        );
        // The event waiter yields before its first predicate check.
        self.unit_mut(id).cast = Some(Cast {
            routine,
            elapsed: 0.,
            fired: false,
        });
        self.record(Event::Cast {
            uid,
            target: self.instance_uid(target),
            cooldown: p.period.raw_value(),
        });
    }
    pub(super) fn end_cast(&mut self, id: InstanceId, reason: End) {
        let u = self.unit_mut(id);
        let Some(cast) = u.cast.take() else {
            return;
        };
        let before = u.cooldown.raw_value();
        // CleanupForNextCast (268B8A0 → 268AF70) stops this ability's sole routine, not the unit.
        assert!(
            self.stop_battle_coroutine(cast.routine),
            "active cast must own a live routine"
        );
        if reason == End::Lost {
            self.unit_mut(id).cooldown = Fp::from(0);
        }
        // ATTACK.OnTick exits next P3; only COMBAT chains on enemy finish (2B92CCC, 2B9F600).
        let chains =
            !self.is_enemy(id) || self.enemy(id).state() == Some(crate::engine::EnemyState::Combat);
        if chains && reason != End::Owner && self.unit(id).cooldown < Fp::EN5 {
            self.next_attack(id);
        }
        self.record(Event::CastEnd {
            uid: self.instance_uid(id),
            reason: reason as i32,
            before,
            after: self.unit(id).cooldown.raw_value(),
        });
    }
    fn damage(&mut self, source: InstanceId, target: InstanceId) {
        let uid = self.instance_uid(target);
        let before = self.unit(target).hp.raw_value();
        let atk = Fp::from_raw(self.unit(source).panel.0[1]);
        let (amount, delta) = self.unit_mut(target).physical_damage(atk);
        let after = self.unit(target).hp.raw_value();
        if after == 0 {
            self.record(Event::HpZero { uid });
            if self.is_enemy(target) {
                self.finish_me(target, Reason::Death);
            }
        }
        self.record(Event::Damage {
            uid,
            source: self.instance_uid(source),
            before,
            amount: amount.raw_value(),
            delta: delta.raw_value(),
            after,
        });
    }
}
