use super::{BattleController, Reason};
use crate::engine::{
    EnemyState, Fp, InstanceId, ObjectPtr, Panel, Routine, Step, wait_for_fixed_seconds_fp,
    wait_while_for_fixed_seconds_fp,
};
use crate::entity::{Ability, AbilityId, Cast, Character, Hit, Playback, Playing, Search};
use crate::trace::Event;

#[derive(Clone, Copy, PartialEq)]
enum End {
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
        let change = c.tick(dt);
        if let Some(change) = change {
            // The exit of ATTACK interrupts the cast (2B73D54–5C), before the state changes.
            if change.1 == Character::STUN {
                self.interrupt(id);
            }
            self.change_state(id, change);
        } else if c.acts() {
            self.act(id, false);
        }
        self.tick_abilities(id);
        // Character.OnTick 2B68DB4–CC follows the flag, not the state.
        if self.unit(id).stunned {
            self.release_all(id);
        }
        if due(&mut self.character_mut(id).search_in) {
            self.search(id);
        }
    }
    pub(in crate::engine) fn tick_enemy(&mut self, id: InstanceId) {
        let uid = self.instance_uid(id);
        let attack = self.attack_from_move(id);
        let dt = self.delta_play_time_fp();
        let (stage, enemy) = self.stage_and_enemy(id);
        let sample = enemy.on_tick(stage, dt, attack.is_some());
        if let Some(change) = sample.transition {
            // As the exits of ATTACK and COMBAT do (2B92DB4–E2C, 2B95448–CC).
            if change.1 == EnemyState::Stun as i32 {
                self.interrupt(id);
            }
            self.change_state(id, change);
        }
        if let Some((ability, target)) = attack {
            self.cast(id, ability, target, true);
        } else {
            let entered = sample.transition.map(|(_, to)| to) == Some(EnemyState::Combat as i32);
            self.act(id, entered);
        }
        if self.enemy(id).state().is_some() {
            self.tick_abilities(id);
        }
        if sample.reached_exit {
            self.finish_me(id, Reason::ReachExit);
        }
        let (position, velocity) = (sample.position, sample.velocity);
        let state = self.enemy(id).state();
        self.record(Event::Tick {
            uid,
            // FinishMe stops the native state machine, which then reads -1.
            state: state.map_or(-1, |state| state as i32),
            cursor_index: sample.cursor_index,
            position: (position.0.to_bits(), position.1.to_bits()),
            velocity: (velocity.0.to_bits(), velocity.1.to_bits()),
        });
    }
    /// The abilities of the current mode, once each, after the state (Entity 27C35FC, 27C36B0).
    /// Any other one is detached, so its timer stands still.
    fn tick_abilities(&mut self, id: InstanceId) {
        let (frame, dt) = (self.fixed_frame_cnt(), self.delta_play_time_fp());
        let unit = self.unit_mut(id);
        for ability in unit.slots().abilities() {
            unit.abilities[ability.0].tick(frame, dt);
        }
    }
    /// MOVE uses the Attack slot, if there is one: AttackWrapper.get_isValid 2B9DF58.
    fn attack_from_move(&mut self, id: InstanceId) -> Option<(AbilityId, InstanceId)> {
        let frame = self.fixed_frame_cnt();
        let e = self.enemy_mut(id);
        let radius = e.radius?;
        if e.state() != Some(EnemyState::Move) || e.blocker.is_some() {
            return None;
        }
        let (x, y) = e.map_position();
        let side = e.unit.side;
        let (ability, search) = e.unit.poll_attack(frame)?;
        search?;
        self.game()
            .unwrap()
            .deployed()
            .filter(|&target| {
                let c = self.character(target);
                self.selectable(side, target)
                    && crate::math::within(
                        c.tile.center(),
                        (x, y),
                        radius + c.unit.body.unwrap().radius,
                    )
            })
            .max_by_key(|&id| (self.unit(id).panel.0[Panel::TAUNT], self.instance_uid(id)))
            .map(|target| (ability, target))
    }
    fn select(&self, id: InstanceId, search: Search) -> Option<InstanceId> {
        let c = self.character(id);
        // Native takes blocked enemies without re-checking the target side (2AC5EC0, 2B2608C).
        if let Some(&enemy) = c.blocked.first().filter(|_| search.blocked_first) {
            return Some(enemy);
        }
        let range = &self.game().unwrap().run.squad[c.card].range;
        let (x, y) = c.tile.center();
        let stage = self.game().unwrap().stage();
        self.enemies()
            .filter_map(|(id, e)| {
                if !self.selectable(c.unit.side, id) || (search.ground_only && !e.ground) {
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
                        let r = e.unit.body.unwrap().radius + 0.01;
                        a * a + b * b <= r * r
                    })
                    .then(|| {
                        (
                            (
                                search.air_first && e.ground,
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
    /// The state picks a ready ability and its target: an enemy in COMBAT the Combat slot and its
    /// blocker, an operator the Attack slot and the search of its trigger. `entered` marks the tick
    /// that enters COMBAT: only OnEnter passes `firstAttack` (2B94CF8), OnTick and the finish
    /// callback do not (2B95380, 2B9F600).
    fn act(&mut self, id: InstanceId, entered: bool) {
        let (ability, target, change) = if self.is_enemy(id) {
            let e = self.enemy_mut(id);
            // CombatWrapper picks nothing for a stunned enemy (2B9EE04, 27B167C).
            if e.state() != Some(EnemyState::Combat) || e.unit.stunned {
                return;
            }
            let ready = |a: &AbilityId| e.unit.abilities[a.0].ready();
            let Some(ability) = e.unit.slots().combat.filter(ready) else {
                return;
            };
            let target = e.blocker;
            (ability, target, target.is_none().then(|| e.resume_move()))
        } else {
            let frame = self.fixed_frame_cnt();
            let Some((ability, search)) = self.unit_mut(id).poll_attack(frame) else {
                return;
            };
            let target = search.and_then(|search| self.select(id, search));
            let change = self.character_mut(id).engage(target.is_some());
            (ability, target, change)
        };
        if let Some(change) = change {
            self.change_state(id, change);
        }
        if let Some(target) = target {
            self.cast(id, ability, target, entered);
        }
    }
    fn cast(&mut self, id: InstanceId, ability: AbilityId, target: InstanceId, first: bool) {
        let uid = self.instance_uid(id);
        let a = &mut self.unit_mut(id).abilities[ability.0];
        let Playback {
            period, duration, ..
        } = a.playback;
        a.cooldown = period;
        self.face_target(id, target);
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
                        move |b| b.unit(id).abilities[ability.0].listening,
                        duration,
                    ))
                }
                Phase::Spell => {
                    battle.unit_mut(id).abilities[ability.0].listening = false;
                    let Some(target) = ptr.lock(battle).filter(|&t| battle.valid_target(t)) else {
                        battle.end_cast(id, ability, End::Lost);
                        return Step::Done;
                    };
                    battle.record(Event::Effect {
                        uid,
                        target: battle.instance_uid(target),
                    });
                    let unit = battle.unit(id);
                    let Ability { playback, cast, .. } = &unit.abilities[ability.0];
                    let motion = playback.motion(cast.unwrap().first);
                    match motion.and_then(|motion| motion.hit.clone()) {
                        Some(Hit::Shot(shot)) => {
                            // Its mount points are those of the last P9.
                            let time = unit.playing.expect("a shot plays its clip").elapsed;
                            battle.launch(id, target, shot, time);
                        }
                        Some(Hit::Strike) => {
                            let atk = Fp::from_raw(unit.panel.0[Panel::ATK]);
                            battle.damage(uid, target, atk, false);
                        }
                        None => {}
                    }
                    phase = Phase::Finish;
                    Step::Child(wait_for_fixed_seconds_fp(
                        duration - (battle.fixed_play_time() - start),
                    ))
                }
                Phase::Finish => {
                    battle.end_cast(id, ability, End::Normal);
                    Step::Done
                }
            }),
        );
        // The event waiter yields before its first predicate check.
        let frame = self.fixed_frame_cnt();
        let unit = self.unit_mut(id);
        let ability = &mut unit.abilities[ability.0];
        ability.cast = Some(Cast {
            routine,
            first,
            frame,
        });
        ability.listening = true;
        if let Some(motion) = ability.playback.motion(first) {
            unit.playing = Some(Playing::start(motion));
        }
        self.record(Event::Cast {
            uid,
            target: self.instance_uid(target),
            cooldown: period.raw_value(),
        });
    }
    /// The unit itself ends its running casts.
    pub(super) fn interrupt(&mut self, id: InstanceId) {
        for index in 0..self.unit(id).abilities.len() {
            if self.unit(id).abilities[index].cast.is_some() {
                self.end_cast(id, AbilityId(index), End::Owner);
            }
        }
    }
    /// Unit.SwitchMode 2BC7690 without `force`, `isInit` and `restartFSM`, for an executable mode.
    pub(super) fn change_mode(&mut self, id: InstanceId, mode: usize) {
        // InactiveMode 2BCB9F4, Ability.DoDetach 268A328-50 and 268A40C.
        for ability in self.unit(id).slots().abilities() {
            let a = &self.unit(id).abilities[ability.0];
            match (a.cast.is_some(), a.interrupt_on_detach) {
                (true, true) => self.end_cast(id, ability, End::Owner),
                (true, false) => self.cleanup(id, ability),
                (false, _) => {}
            }
        }
        self.unit_mut(id).attach(mode);
        // The forced FaceTo of the last direction (2BC78BC) changes no enemy: its animator knows
        // only left and right (26B4C28), which that direction has already set.
        if !self.is_enemy(id) {
            let c = self.character_mut(id);
            c.face(c.face_to, true);
        }
    }
    /// CleanupForNextCast (268AEE8) stops this ability's sole routine and forgets the cast. By
    /// itself it leaves the clip playing, and it never removes the listener.
    fn cleanup(&mut self, id: InstanceId, ability: AbilityId) {
        let cast = self.unit_mut(id).abilities[ability.0].cast.take();
        let routine = cast.expect("only a running cast ends").routine;
        assert!(
            self.stop_battle_coroutine(routine),
            "active cast must own a live routine"
        );
    }
    /// Ends the running cast of `ability`, then lets the unit's state act on it.
    fn end_cast(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        // FinishIfNot 268B8A8.
        self.cleanup(id, ability);
        let half_frame = Fp::from_raw(self.delta_play_time_fp().raw_value() / 2);
        let unit = self.unit_mut(id);
        let a = &mut unit.abilities[ability.0];
        let before = a.cooldown.raw_value();
        // EasyToStartAbility 306E2D8: HALF_FRAME, IsInHalfFrame 99EA408, applies only to uncapped
        // playback.
        let p = &a.playback;
        if p.duration.near(p.period) && a.cooldown.below(half_frame) {
            a.cooldown = Fp::from(0);
        }
        // A stunned unit does not play it (get_canUseAbility 27B12D8).
        if a.plays_end() && !unit.stunned {
            unit.playing = None;
        }
        // UpdateCooldownWhenFinish 268AC50 comes after OnCastEnd (268B8D0-E4).
        if reason == End::Lost {
            a.cooldown = Fp::from(0);
        }
        // ATTACK.OnTick exits next P3; only COMBAT chains on enemy finish (2B92CCC, 2B9F600).
        if reason != End::Owner {
            self.act(id, false);
        }
        self.record(Event::CastEnd {
            uid: self.instance_uid(id),
            reason: reason as i32,
            before,
            after: self.unit(id).abilities[ability.0].cooldown.raw_value(),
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
