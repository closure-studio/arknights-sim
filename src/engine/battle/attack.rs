use super::{BattleController, Reason};
use crate::engine::{
    EnemyState, Fp, InstanceId, ObjectPtr, Panel, Routine, Step, wait_for_fixed_seconds_fp,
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
        if self.unit(id).hp == Fp::from(0) {
            return;
        }
        let dt = self.delta_play_time_fp();
        let c = self.character_mut(id);
        let poll = c.born_remaining <= Fp::from(0);
        if let Some(change) = c.tick(dt) {
            self.record_state(id, change);
        }
        self.tick_attack(id, poll);
        if due(&mut self.character_mut(id).search_in) {
            self.search(id);
        }
    }
    pub(in crate::engine) fn tick_enemy(&mut self, id: InstanceId) {
        let uid = self.instance_uid(id);
        let target = self.attack_from_move(id);
        let dt = self.delta_play_time_fp();
        let (stage, enemy) = self.stage_and_enemy(id);
        let sample = enemy.on_tick(stage, dt, target.is_some());
        if let Some(change) = sample.transition {
            self.record_state(id, change);
        }
        if let Some(target) = target {
            self.cast(id, target);
        } else if sample.state.is_some() {
            self.tick_attack(id, sample.state == Some(EnemyState::Combat));
        }
        if sample.reached_exit {
            self.finish_me(id, Reason::ReachExit);
        }
        let (position, velocity) = (sample.position, sample.velocity);
        self.record(Event::Tick {
            uid,
            // FinishMe stops the native state machine, which then reads -1.
            state: sample.state.map_or(-1, |state| state as i32),
            cursor_index: sample.cursor_index,
            position: (position.0.to_bits(), position.1.to_bits()),
            velocity: (velocity.0.to_bits(), velocity.1.to_bits()),
        });
    }
    // Entity 27C36B0–3738: state first, then cooldown except on the cast frame.
    fn tick_attack(&mut self, id: InstanceId, poll: bool) {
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
    fn attack_from_move(&mut self, id: InstanceId) -> Option<InstanceId> {
        let e = self.enemy(id);
        let radius = e.radius?;
        if e.state() != Some(EnemyState::Move)
            || e.blocker.is_some()
            || e.unit.cooldown >= Fp::EN5
            || e.unit.playback.is_none()
        {
            return None;
        }
        let (x, y) = e.map_position();
        let side = e.unit.side;
        if !self.selector_due(id) {
            return None;
        }
        self.game()
            .unwrap()
            .deployed()
            .filter(|&target| {
                let c = self.character(target);
                if !side.opposes(c.unit.side) {
                    return false;
                }
                crate::math::within(
                    c.tile.center(),
                    (x, y),
                    radius + c.unit.playback.unwrap().combat.radius,
                )
            })
            .max_by_key(|&id| (self.unit(id).panel.0[Panel::TAUNT], self.instance_uid(id)))
    }
    fn target(&self, id: InstanceId) -> Option<InstanceId> {
        if self.is_enemy(id) {
            return self.enemy(id).blocker;
        }
        let c = self.character(id);
        let combat = c.unit.playback.unwrap().combat;
        let ranged = combat.shot.is_some();
        // Native takes blocked enemies without re-checking the target side (2AC5EC0, 2B2608C).
        if let Some(&enemy) = c.blocked.first().filter(|_| !ranged) {
            return Some(enemy);
        }
        let range = &self.game().unwrap().run.squad[c.card].range;
        let (x, y) = c.tile.center();
        let stage = self.game().unwrap().stage();
        self.enemies()
            .filter_map(|(id, e)| {
                if !c.unit.side.opposes(e.unit.side)
                    || e.state().is_none()
                    || (!ranged && !e.ground)
                {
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
                        // Box2D polygon skin expands each box by twice linearSlop.
                        let r = e.unit.playback.unwrap().combat.radius + 0.01;
                        a * a + b * b <= r * r
                    })
                    .then(|| {
                        (
                            (
                                combat.aerial && e.ground,
                                std::cmp::Reverse(e.unit.panel.0[Panel::TAUNT]),
                                (Fp::from_float(e.distance_to_exit(stage)) / Fp::from_float(0.1))
                                    .as_int(),
                                self.instance_uid(id),
                            ),
                            id,
                        )
                    })
            })
            .min_by_key(|&(key, _)| key)
            .map(|(_, id)| id)
    }
    fn next_attack(&mut self, id: InstanceId) -> bool {
        if !self.is_enemy(id) && !self.selector_due(id) {
            return false;
        }
        let target = self.target(id);
        let change = if self.is_enemy(id) {
            target.is_none().then(|| self.enemy_mut(id).resume_move())
        } else {
            self.character_mut(id).engage(target.is_some())
        };
        if let Some(change) = change {
            self.record_state(id, change);
        }
        let Some(target) = target else {
            return false;
        };
        self.cast(id, target);
        true
    }
    fn cast(&mut self, id: InstanceId, target: InstanceId) {
        let uid = self.instance_uid(id);
        let u = self.unit_mut(id);
        let p = u.playback.unwrap();
        u.cooldown = p.period;
        if p.combat.shot.is_some() {
            self.face_target(id, target);
        }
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
                    let Some(target) = ptr.lock(battle).filter(|&t| battle.valid_target(t)) else {
                        battle.end_cast(id, End::Lost);
                        return Step::Done;
                    };
                    battle.record(Event::Effect {
                        uid,
                        target: battle.instance_uid(target),
                    });
                    if let Some(shot) = p.combat.shot {
                        battle.launch(id, target, shot);
                    } else {
                        battle.damage(
                            uid,
                            target,
                            Fp::from_raw(battle.unit(id).panel.0[Panel::ATK]),
                            false,
                        );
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
        // EasyToStartAbility 306E2D8: HALF_FRAME applies only to uncapped playback.
        let p = self.unit(id).playback.unwrap();
        if reason == End::Lost
            || ((p.duration - p.period).raw_value().abs() < Fp::EN5.raw_value()
                && before < self.delta_play_time_fp().raw_value() / 2)
        {
            self.unit_mut(id).cooldown = Fp::from(0);
        }
        // ATTACK.OnTick exits next P3; only COMBAT chains on enemy finish (2B92CCC, 2B9F600).
        let chains = !self.is_enemy(id) || self.enemy(id).state() == Some(EnemyState::Combat);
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
    pub(in crate::engine) fn damage(
        &mut self,
        source: u32,
        target: InstanceId,
        atk: Fp,
        arts: bool,
    ) {
        let uid = self.instance_uid(target);
        let before = self.unit(target).hp.raw_value();
        let (amount, delta) = self.unit_mut(target).damage(atk, arts);
        let after = self.unit(target).hp.raw_value();
        if after == 0 {
            self.record(Event::HpZero { uid });
            self.finish_me(target, Reason::Death);
        }
        self.record(Event::Damage {
            uid,
            source,
            before,
            amount: amount.raw_value(),
            delta: delta.raw_value(),
            after,
        });
    }
}
