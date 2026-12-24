use super::{BattleController, Reason};
use crate::engine::{
    Buff, EnemyState, Flag, Fp, InstanceId, ObjectPtr, Routine, Step, wait_for_fixed_seconds_fp,
    wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    Ability, AbilityId, Attack, Cancel, Cast, Character, Content, DamageType, Effect, Hit, HitBuff,
    Playback, Playing, Selector, TriggerId,
};
use crate::stage::SpSource;
use crate::trace::Event;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum End {
    Normal = 0,
    Owner = 1,
    Lost = 3,
}

/// Whom a cast reaches (`_selectTargetTiming`).
#[derive(Clone)]
pub(super) enum Aim {
    /// AT_BEGINING: those that it was cast on. It is lost without any of them.
    Chosen(Vec<ObjectPtr>),
    /// BEFORE_SPELL_START: those that this finds when the event comes, if any (`_allowNoTarget`).
    AtEvent(Selector),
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
            // As that of SKILL does (2B74540).
            if change.0 == Character::SKILL {
                self.stop_skill(id);
            }
            if change.0 == Character::BORN {
                // OnOwnerLocate 275D01C, OnOwnerBornExit 275D3D0.
                self.finish_buffs(id);
            }
            self.change_state(id, change);
        } else if c.acts() {
            self.act(id, false);
        }
        self.tick_entity(id);
        // 2B68C7C.
        if !self.valid_target(id) {
            return;
        }
        // Character.OnTick 2B68DA4–CC follows the flags, not the state.
        if self.unit(id).blocks_none() {
            self.release_all(id);
        }
        if due(&mut self.character_mut(id).search_in) {
            self.search(id);
        }
        self.tick_skill(id);
    }
    pub(in crate::engine) fn tick_enemy(&mut self, id: InstanceId) {
        let uid = self.instance_uid(id);
        let e = self.enemy(id);
        let searches = e.state() == Some(EnemyState::Move) && e.blocker.is_none();
        let attack = searches.then(|| self.find_attack(id)).flatten();
        let attack = attack.filter(|(_, targets)| !targets.is_empty());
        let (now, dt) = (self.fixed_play_time(), self.delta_play_time_fp());
        let (stage, enemy) = self.stage_and_enemy(id);
        let beside = enemy.beside_highland(&stage.map);
        let transition = enemy.tick_state(stage, (now, dt), attack.is_some());
        if let Some(change) = transition {
            // OnBeforeExitUnbalancedState 276DBE0.
            if change.0 == EnemyState::Unbalance as i32 {
                self.finish_buffs(id);
            }
            // As the exits of ATTACK and COMBAT do (2B92DB4–E2C, 2B95448–CC).
            if change.1 == EnemyState::Stun as i32 {
                self.interrupt(id);
            }
            self.change_state(id, change);
        } else if beside {
            // OnCollideWithHighLand 276D82C, which no buff here listens to.
            self.finish_buffs(id);
        }
        if let Some((ability, targets)) = attack {
            self.cast(id, ability, targets, true);
        } else {
            let entered = transition.map(|(_, to)| to) == Some(EnemyState::Combat as i32);
            self.act(id, entered);
        }
        self.tick_entity(id);
        // 2B8D5D8.
        if self.valid_target(id) {
            if self.enemy(id).block_free() {
                self.release(id);
            }
            let (stage, enemy) = self.stage_and_enemy(id);
            if enemy.tick_cursor(stage, dt) {
                self.finish_me(id, Reason::ReachExit);
            }
        } else {
            let (stage, enemy) = self.stage_and_enemy(id);
            enemy.tick_after_dead(stage, dt);
        }
        let enemy = self.enemy(id);
        let (position, velocity) = (enemy.map_position(), enemy.velocity());
        let (state, cursor_index) = (enemy.state(), enemy.cursor_index());
        self.record(Event::Tick {
            uid,
            // FinishMe stops the native state machine, which then reads -1.
            state: state.map_or(-1, |state| state as i32),
            cursor_index,
            position: (position.0.to_bits(), position.1.to_bits()),
            velocity: (velocity.0.to_bits(), velocity.1.to_bits()),
        });
    }
    /// What Entity.OnTick does after the state (27C3600-3738): the buffs count down and finish,
    /// then the HP and the SP of a unit that is still alive recover and its attached abilities and that
    /// of its skill count down, once each. The timer of any other one stands still.
    fn tick_entity(&mut self, id: InstanceId) {
        self.tick_buffs(id);
        // 2759FF0.
        self.finish_buffs(id);
        if !self.valid_target(id) {
            return;
        }
        let (frame, dt) = (self.fixed_frame_cnt(), self.delta_play_time_fp());
        let unit = self.unit_mut(id);
        let before = unit.hp;
        unit.recover(dt);
        self.record_recovery(id, before);
        if !self.is_enemy(id) {
            let mut after = None;
            if let Some(skill) = &mut self.character_mut(id).skill {
                skill.recover(dt);
                after = skill.tick(dt);
            }
            if let Some(buff) = after {
                self.start_buff(id, Some(id), buff, None);
            }
        }
        let unit = self.unit_mut(id);
        for ability in unit.attached() {
            unit.abilities[ability.0].tick(frame, dt);
        }
    }
    pub(super) fn record_recovery(&mut self, id: InstanceId, before: Fp) {
        let after = self.unit(id).hp;
        if after != before {
            self.record(Event::Recover {
                uid: self.instance_uid(id),
                before: before.raw_value(),
                after: after.raw_value(),
            });
        }
    }
    /// The attack, if its ability is ready (AttackWrapper.get_isValid 2B9DF58), with the targets
    /// that its trigger finds. An ability that chooses its own as it is cast (2693EAC) does it with
    /// the same selector, which loading checks, so they are the same.
    fn find_attack(&mut self, id: InstanceId) -> Option<(AbilityId, Vec<InstanceId>)> {
        let frame = self.fixed_frame_cnt();
        let (ability, trigger) = self.unit_mut(id).poll_attack(frame)?;
        let selector = |t: TriggerId| &self.unit(id).triggers[t.0].selector;
        let targets = trigger.map(|t| self.select(id, selector(t)));
        Some((ability, targets.unwrap_or_default()))
    }
    /// The state picks a ready ability and its target: an enemy in COMBAT the Combat slot and its
    /// blocker, an operator the Attack slot and the search of its trigger. `entered` marks the tick
    /// that enters COMBAT: only OnEnter passes `firstAttack` (2B94CF8), OnTick and the finish
    /// callback do not (2B95380, 2B9F600).
    fn act(&mut self, id: InstanceId, entered: bool) {
        let (ability, targets, change) = if self.is_enemy(id) {
            let e = self.enemy_mut(id);
            // CombatWrapper picks nothing for a stunned enemy (2B9EE04, 27B167C).
            if e.state() != Some(EnemyState::Combat) || e.unit.stunned() {
                return;
            }
            let ready = |a: &AbilityId| e.unit.abilities[a.0].ready();
            let Some(ability) = e.unit.slots().combat.filter(ready) else {
                return;
            };
            let targets = Vec::from_iter(e.blocker);
            let change = targets.is_empty().then(|| e.resume_move());
            (ability, targets, change)
        } else {
            let Some((ability, targets)) = self.find_attack(id) else {
                return;
            };
            let now = self.fixed_play_time();
            let change = self.character_mut(id).engage(!targets.is_empty(), now);
            (ability, targets, change)
        };
        if let Some(change) = change {
            self.change_state(id, change);
        }
        if !targets.is_empty() {
            self.cast(id, ability, targets, entered);
        }
    }
    /// An attack on `targets`, of which there is one at least. It turns to the first.
    fn cast(&mut self, id: InstanceId, ability: AbilityId, targets: Vec<InstanceId>, first: bool) {
        let mode = self.unit(id).mode;
        // Character.OnBeforeAttack 2B6A874 asks the skill first.
        let (ability, targets) = self.before_attack(id, ability, targets);
        // OnBeforeAttack 276B3CC, OnAbilityStart 27652D0.
        self.finish_buffs(id);
        // An attack does not start if that has switched the mode (2B736E8). ATTACK stays.
        if self.unit(id).mode != mode {
            return;
        }
        self.face_target(id, targets[0]);
        let chosen = targets.iter().map(|&target| ObjectPtr::new(self, target));
        let aim = Aim::Chosen(chosen.collect());
        self.start_cast(id, ability, aim, first);
        self.record(Event::Cast {
            uid: self.instance_uid(id),
            target: self.instance_uid(targets[0]),
            cooldown: self.unit(id).abilities[ability.0].cooldown.raw_value(),
        });
    }
    /// AbilityStandard.DoCast 26961C4.
    pub(super) fn start_cast(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        mut aim: Aim,
        first: bool,
    ) {
        let a = &mut self.unit_mut(id).abilities[ability.0];
        let Playback {
            period, duration, ..
        } = a.playback;
        a.cooldown = period;
        let instant = matches!(a.attack, Attack::Instant(_));
        let start = self.fixed_play_time();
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
                    Step::Child(if instant {
                        wait_for_fixed_seconds_fp(Fp::from(0))
                    } else {
                        wait_while_for_fixed_seconds_fp(
                            move |b| b.unit(id).abilities[ability.0].listening,
                            duration,
                        )
                    })
                }
                Phase::Spell => {
                    battle.unit_mut(id).abilities[ability.0].listening = false;
                    // OnBeforeAbilitySpellOn 2768F54 and OnAbilitySpellOn 2769374. If it switches the
                    // mode, the ability is detached and its targets are gone (268E4A4-CC).
                    battle.finish_buffs(id);
                    let (targets, needed) = match &mut aim {
                        Aim::Chosen(targets) => (std::mem::take(targets), true),
                        // 2696368-9C, before the spell.
                        Aim::AtEvent(selector) => {
                            let targets = battle.select(id, selector).into_iter();
                            let targets = targets.map(|target| ObjectPtr::new(battle, target));
                            (targets.collect(), false)
                        }
                    };
                    let lost = !battle.reach(id, ability, &targets) && needed;
                    // OnOutputAttackOrHeal 2695440, for the first spell of a cast (2692534-90).
                    if !lost {
                        battle.gain_sp(id, SpSource::Attack);
                    }
                    if battle.unit(id).abilities[ability.0].cast.is_none() {
                        return Step::Done;
                    }
                    if lost {
                        battle.end_cast(id, ability, End::Lost);
                        return Step::Done;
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
            duration,
        });
        ability.listening = !instant;
        let Some(motion) = ability.playback.motion(first) else {
            return;
        };
        let front = motion.front;
        unit.playing = Some(Playing::start(motion));
        if front {
            self.character_mut(id).show_front();
        }
    }
    /// AbilityStandard.DoCastOnTargets 2693824: one after another, each judged when its turn comes,
    /// wherever it is by then, until the cast has ended. Returns whether there was one.
    fn reach(&mut self, id: InstanceId, ability: AbilityId, targets: &[ObjectPtr]) -> bool {
        let mut reached = false;
        for target in targets {
            let Ability {
                attack,
                playback,
                cast,
                ..
            } = &self.unit(id).abilities[ability.0];
            let Some(cast) = cast else {
                break;
            };
            let hit = match attack {
                Attack::Instant(content) => Some(Hit::Strike(content.clone())),
                _ => {
                    let motion = playback.motion(cast.first);
                    motion.and_then(|motion| motion.hit.clone())
                }
            };
            let Some(target) = target.lock(self).filter(|&t| self.valid_target(t)) else {
                continue;
            };
            reached = true;
            self.record(Event::Effect {
                uid: self.instance_uid(id),
                target: self.instance_uid(target),
            });
            let unit = self.unit(id);
            match hit {
                Some(Hit::Shot(shot)) => {
                    // Its mount points are those of the last P9.
                    let time = unit.playing.expect("a shot plays its clip").elapsed;
                    self.launch(id, target, shot, time);
                }
                Some(Hit::Strike(content)) => self.deal(Some(id), target, unit.atk(), &content),
                None => {}
            }
        }
        reached
    }
    /// The unit itself ends its running attacks. That of its skill ends with the skill.
    pub(super) fn interrupt(&mut self, id: InstanceId) {
        for index in 0..self.unit(id).abilities.len() {
            if self.unit(id).strike != Some(AbilityId(index)) {
                self.interrupt_cast(id, AbilityId(index));
            }
        }
    }
    pub(super) fn interrupt_cast(&mut self, id: InstanceId, ability: AbilityId) {
        if self.unit(id).abilities[ability.0].cast.is_some() {
            self.end_cast(id, ability, End::Owner);
        }
    }
    /// Unit.SwitchMode 2BC7690 without `force`, `isInit` and `restartFSM`, for an executable mode.
    pub(super) fn change_mode(&mut self, id: InstanceId, mode: usize) {
        // InactiveMode 2BCB9F4, Ability.DoDetach 268A328-50 and 268A40C.
        for ability in self.unit(id).slots().abilities() {
            let a = &self.unit(id).abilities[ability.0];
            match (a.cast.is_some(), a.interrupt_on_detach) {
                (true, true) => self.end_cast(id, ability, End::Owner),
                (true, false) => {
                    self.cleanup(id, ability);
                }
                (false, _) => {}
            }
        }
        self.detach_talents(id, true);
        self.unit_mut(id).attach(mode);
        self.attach_mode_talents(id);
        // The forced FaceTo of the last direction (2BC78BC).
        let to = self.unit(id).face_to;
        if self.is_enemy(id) {
            self.unit_mut(id).face(to, true);
        } else {
            self.character_mut(id).face(to, true);
        }
    }
    /// CleanupForNextCast (268AEE8) stops this ability's sole routine and forgets the cast. By
    /// itself it leaves the clip playing, and it never removes the listener.
    fn cleanup(&mut self, id: InstanceId, ability: AbilityId) -> Cast {
        let cast = self.unit_mut(id).abilities[ability.0].cast.take();
        let cast = cast.expect("only a running cast ends");
        assert!(
            self.stop_battle_coroutine(cast.routine),
            "active cast must own a live routine"
        );
        cast
    }
    /// Ends the running cast of `ability`, then lets the unit's state act on it.
    fn end_cast(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        // FinishIfNot 268B8A8.
        let Cast { duration, .. } = self.cleanup(id, ability);
        let before = self.unit(id).abilities[ability.0].cooldown.raw_value();
        // OnAbilityFinish 2768A28, called by the first of the OnCastEnd overrides (2693114).
        self.finish_buffs(id);
        let half_frame = Fp::from_raw(self.delta_play_time_fp().raw_value() / 2);
        let unit = self.unit_mut(id);
        let stunned = unit.stunned();
        let a = &mut unit.abilities[ability.0];
        // EasyToStartAbility 306E2D8: HALF_FRAME, IsInHalfFrame 99EA408, applies only to a cast as
        // long as the current period.
        if duration.near(a.playback.period) && a.cooldown.below(half_frame) {
            a.cooldown = Fp::from(0);
        }
        // A stunned unit does not play it (get_canUseAbility 27B12D8).
        if a.plays_end() && !stunned {
            unit.playing = None;
        }
        // UpdateCooldownWhenFinish 268AC50 comes after OnCastEnd (268B8D0-E4).
        if reason == End::Lost {
            a.cooldown = Fp::from(0);
        }
        if self.unit(id).strike == Some(ability) {
            self.leave_skill(id, reason);
        } else {
            // Whatever the reason (2B74010-80).
            if !self.is_enemy(id) {
                let escape = self.unit(id).abilities[ability.0].escape;
                self.character_mut(id).escape = self.fixed_play_time() + escape;
                self.after_attack(id, ability, reason);
            }
            // ATTACK.OnTick exits next P3; only COMBAT chains on enemy finish (2B92CCC, 2B9F600).
            if reason != End::Owner {
                self.act(id, false);
            }
        }
        self.record(Event::CastEnd {
            uid: self.instance_uid(id),
            reason: reason as i32,
            before,
            after: self.unit(id).abilities[ability.0].cooldown.raw_value(),
        });
    }
    /// A hit on `target`, with the attack that `source` has now, or `atk` if it is `None`, a unit
    /// that is no object any more.
    pub(in crate::engine) fn deal(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        content: &Content,
    ) {
        // The list of the attachments of a source that has left is empty (93-p56b battle 0, F1699).
        let left = source.is_none_or(|id| !self.on_field(id));
        for hit in content.buffs.iter() {
            match hit {
                HitBuff::Push(force) => {
                    let source = source.expect("a melee attack hits while its unit is there");
                    // It has a UID all the same (2744184; 92-p56a battle 0, seq 125368-125384).
                    self.make_buff(target);
                    self.push(source, target, *force);
                }
                HitBuff::Lasting { attached: true, .. } if left => {}
                HitBuff::Lasting { buff, effect, .. } => {
                    self.start_buff(target, source, buff.clone(), effect.clone());
                }
            }
        }
        let atk = if content.of_max_hp {
            self.unit(target).max_hp()
        } else {
            source.map_or(atk, |id| self.unit(id).atk())
        };
        let atk = self.final_atk(source, target, atk, content.scale, content.damage);
        self.settle(source, target, atk, content.damage);
    }
    /// AttackInfo.GetFinalAtk 27354B4 and CalculateHeal 2735C0C, for an attack that brings `scale`.
    /// `source` is `None` for a unit that is no object any more.
    pub(super) fn final_atk(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        mut scale: Fp,
        damage: DamageType,
    ) -> Fp {
        // OnCalculateDamage 2764548. CalculateHeal calls none of its events (2735BE8-F0).
        if let (Some(source), DamageType::Physical | DamageType::Arts) = (source, damage) {
            self.finish_buffs(source);
            let flies = !self.on_ground(target);
            let blocked = self.is_enemy(target) && self.enemy(target).blocker.is_some();
            for effect in self.unit(source).buffs.effects() {
                match effect {
                    // BattleUtil.MergeScale 2BF7F8C.
                    Effect::ScaleOnFlyer(by) if flies => scale = (scale * *by).max(Fp::from(0)),
                    Effect::ScaleOnBlocked(by) if blocked => {
                        scale = (scale * *by).max(Fp::from(0));
                    }
                    _ => {}
                }
            }
        }
        atk * scale
    }
    /// What a hit with this final attack does to `target`.
    pub(super) fn settle(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        damage: DamageType,
    ) {
        let before = self.unit(target).hp;
        // The sweeps below leave it alone: a buff that has ended is out of the attributes already.
        let amount = self.unit(target).calculate(atk, damage);
        let mut change = amount;
        // ApplyModifier returns before it asks the target for what MathUtil.IsZero accepts (27AA040).
        if !change.near(Fp::from(0)) {
            // OnBeforeApplyingModifier 275E61C from 27AA09C and OnOutputModifier 275F82C from
            // 27AA114, before any flag or the HP.
            self.finish_buffs(target);
            if let Some(source) = source {
                self.finish_buffs(source);
                // OnOutputDamage 2762CA0 from 27C10B0, for no heal. Native scales the amount, which
                // is positive, and rounds it down.
                if damage != DamageType::Heal {
                    for effect in self.unit(source).buffs.effects() {
                        if let Effect::DamageScale(by) = effect {
                            change = -(-change * *by);
                        }
                    }
                }
            }
        }
        let mut cancelled = self.unit(target).cancels(change, damage);
        // OnTakeDamage 27C4568, before the HP is written: for the last hit as well, but not for an
        // amount of zero, for which ApplyModifier has returned.
        if damage != DamageType::Heal && cancelled != Some(Cancel::None) {
            // 27C46DC: also for a hit that a buff then evades (27C46FC).
            if cancelled.is_none() {
                self.gain_sp(target, SpSource::Hit);
            }
            cancelled = self.suffer(source, target, damage, cancelled);
        }
        self.apply(source, target, before, (amount, change), cancelled);
    }
    /// ApplyModifier 27A9F3C from 27AA128 on: a `change` of the HP that was `before`, unless something
    /// has cancelled it. `amount` is what was asked for.
    pub(super) fn apply(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        before: Fp,
        (amount, change): (Fp, Fp),
        cancelled: Option<Cancel>,
    ) {
        let uid = self.instance_uid(target);
        let provider = source;
        let source = source.map_or(0, |id| self.instance_uid(id));
        let kept = self.unit(target).hp;
        if cancelled.is_none() {
            self.unit_mut(target).take(change);
        }
        self.settle_zero(target, provider);
        // With what a buff that has kept it alive has done since (94-p56c #1597980).
        let hp = self.unit(target).hp;
        let (after, taken) = (hp.raw_value(), hp - kept);
        self.record(Event::Damage {
            uid,
            source,
            before: before.raw_value(),
            amount: amount.max(-amount).raw_value(),
            delta: taken.raw_value(),
            after,
        });
        if let Some(reason) = cancelled {
            self.record(Event::Cancel {
                uid,
                source,
                reason: reason as i32,
            });
        }
    }
    /// BuffContainer.OnTakeDamage 27614C8: the buffs of `target` hear of a hit, whatever has
    /// cancelled it. Returns what has cancelled it in the end.
    fn suffer(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        damage: DamageType,
        mut cancelled: Option<Cancel>,
    ) -> Option<Cancel> {
        let effects: Vec<_> = self.unit(target).buffs.effects().cloned().collect();
        for effect in effects {
            match effect {
                // Evade.Execute 31D8BF4 draws nothing for a hit that is cancelled (31D8CDC).
                Effect::Evade {
                    physical,
                    arts,
                    probability,
                } if cancelled.is_none() => {
                    let hears = match damage {
                        DamageType::Physical => physical,
                        DamageType::Arts => arts,
                        DamageType::Heal => false,
                    };
                    if hears && self.dice(probability.as_float(), "evade") {
                        cancelled = Some(Cancel::Miss);
                    }
                }
                // VerifyTarget 2B25538 passes over a source that is a free target (2B2565C). Only
                // enemies hit an operator, so its side needs no question.
                Effect::Counter(buff) => {
                    if let Some(source) = source.filter(|&id| !self.unit(id).has(Flag::Invincible))
                    {
                        self.start_buff(source, Some(target), Buff::clone(&buff), None);
                    }
                }
                Effect::Evade { .. }
                | Effect::Mode(_)
                | Effect::ScaleOnFlyer(_)
                | Effect::ScaleOnBlocked(_)
                | Effect::DamageScale(_)
                | Effect::CostOnKill(_)
                | Effect::Endure(_) => {}
            }
        }
        cancelled
    }
    /// What SetHpInternal 27BD378 does after the write: it ends a unit whose HP it has set to zero,
    /// by the hand of `killer` if that is what has done it, or lets the buff that has taken the
    /// attempt go on (27BDB0C-3C). A buff of an enemy that has died sets none.
    pub(super) fn settle_zero(&mut self, id: InstanceId, killer: Option<InstanceId>) {
        if let Some((buff, next)) = self.unit_mut(id).endured.take() {
            return self.endure(id, buff, &next);
        }
        let dead = self.is_enemy(id) && self.enemy(id).state().is_none();
        if self.unit(id).hp == Fp::from(0) && !dead {
            self.record(Event::HpZero {
                uid: self.instance_uid(id),
            });
            self.finish_by(id, Reason::Death, killer);
        }
    }
}
