use super::action::{Attempt, HpChange, Operand};
use super::{BattleController, Reason};
use crate::engine::{
    EnemyState, Flag, Fp, InstanceId, ObjectPtr, Routine, Step, wait_for_fixed_seconds_fp,
    wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    Ability, AbilityGroup, AbilityId, Attack, Base, BuffEvent, Cancel, Cast, Character, Content,
    DamageType, Grouping, Hit, HitBuff, Playing, Selector, TriggerId, Unit,
};
use crate::stage::{Passive, SpSource};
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
    /// AT_BEGINING: those that it was cast on. It is lost without any of them, but for an
    /// [`Attack::Mark`].
    Chosen(Vec<ObjectPtr>),
    /// BEFORE_SPELL_START: those that this finds when the event comes. The one that the cast was made
    /// on is among them while it is alive (`_alwaysIncludeTarget`), and without any the cast is lost.
    /// One that was made on no one goes on without any (`_allowNoTarget`).
    AtEvent(Selector, Option<ObjectPtr>),
}

impl BattleController {
    pub(in crate::engine) fn tick_character(&mut self, id: InstanceId) {
        if self.unit(id).hp == Fp::from(0) {
            return;
        }
        let dt = self.delta_play_time_fp();
        let (c, mut tweens) = self.character_and_tweens(id);
        let change = c.tick(dt, &mut tweens);
        if let Some(change) = change {
            // The exit of ATTACK interrupts the cast (2B73D54–5C), before the state changes.
            if change.1 == Character::STUN || change.0 == Character::ATTACK {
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
        self.toggle(id);
        // Character.OnTick 2B68DA4–CC follows the flags, not the state.
        if self.unit(id).blocks_none() {
            self.release_all(id);
        }
        if self.character_mut(id).search.due() {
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
        let (stage, enemy, mut tweens) = self.stage_and_enemy(id);
        let beside = enemy.beside_highland(&stage.map);
        let transition = enemy.tick_state(stage, (now, dt), attack.is_some(), &mut tweens);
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
            let (stage, enemy, _) = self.stage_and_enemy(id);
            if enemy.tick_cursor(stage, dt) {
                self.finish_me(id, Reason::ReachExit);
            }
        } else {
            let (stage, enemy, _) = self.stage_and_enemy(id);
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
            let c = self.character_mut(id);
            let stopped = c.unit.has(Flag::SpRecoverStopped);
            // 27C684C, before the timer.
            if let Some(skill) = c.skill.as_mut().filter(|_| !stopped) {
                skill.recover(dt);
            }
        }
        for ability in self.unit(id).attached() {
            let a = &mut self.unit_mut(id).abilities[ability.0];
            a.tick(frame, dt);
            // BuffAfterAffecting.OnTick 3118B08, which AbilityStandard.OnTick 26936AC calls after the
            // timer.
            if a.pending && !a.affects() {
                a.pending = false;
                for passive in a.after.clone().iter() {
                    self.new_buff(id, Some(id), passive.clone());
                }
            }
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
            // CombatWrapper picks nothing for one that cannot attack (2B9EE04, 27B167C).
            if e.state() != Some(EnemyState::Combat) || !e.unit.can_attack() {
                return;
            }
            let ready = |&a: &AbilityId| e.unit.ready(a);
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
            let (c, mut tweens) = self.character_and_tweens(id);
            let change = c.engage(!targets.is_empty(), now, &mut tweens);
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
        let aim = if self.unit(id).abilities[ability.0].at_event {
            let (_, trigger) = self.unit(id).attack().expect("it is the attack");
            let selector = self.unit(id).triggers[trigger.0].selector.clone();
            Aim::AtEvent(selector, Some(ObjectPtr::new(self, targets[0])))
        } else {
            let chosen = targets.iter().map(|&target| ObjectPtr::new(self, target));
            Aim::Chosen(chosen.collect())
        };
        self.start_cast(id, ability, aim, first, None);
        self.record(Event::Cast {
            uid: self.instance_uid(id),
            target: self.instance_uid(targets[0]),
            cooldown: self.unit(id).abilities[ability.0]
                .cooldown
                .remaining
                .raw_value(),
        });
    }
    /// AbilityStandard.CastDirectly 268DC1C and those of the groups, 3068EEC and 3063D94: a cast of the
    /// unit on itself, or a mark on whom it finds now, whatever is left of the cooldown. `by` hears of
    /// its end. Returns whether it is accepted: an animated action needs an owner that is alive, as it
    /// does not `_allowNoTarget`, a sequence its first child and a parallel group any of them.
    ///
    /// A unit that is leaving can cast until [`Self::clear_buffs`] drops all that it casts.
    pub(super) fn cast_directly(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        first: bool,
        by: Option<AbilityId>,
    ) -> bool {
        let targets = match &self.unit(id).abilities[ability.0].attack {
            Attack::Group(group) => {
                let group = group.clone();
                return self.cast_group(id, ability, group, first, by);
            }
            Attack::Mark { selector, .. } => self.select(id, selector),
            Attack::Buffs { .. } => vec![id],
            _ if self.valid_target(id) => vec![id],
            _ => return false,
        };
        // OnAbilityStart 27652D0. If that has ended the unit, its abilities are gone.
        let stays = self.on_field(id);
        self.finish_buffs(id);
        if stays && !self.on_field(id) {
            return false;
        }
        // CleanupForNextCast 268AEE8.
        if self.unit(id).abilities[ability.0].cast.is_some() {
            self.cleanup(id, ability);
        }
        if let Attack::Mark { .. } = self.unit(id).abilities[ability.0].attack {
            // `_faceToDefault`, although it plays nothing (306B374-7C, 306B614-30).
            let (c, mut tweens) = self.character_and_tweens(id);
            c.face_deployment(&mut tweens);
        }
        let targets = targets.into_iter();
        let targets = targets.map(|target| ObjectPtr::new(self, target));
        let aim = Aim::Chosen(targets.collect());
        self.start_cast(id, ability, aim, first, by);
        true
    }
    /// The children start before the group itself does.
    fn cast_group(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        AbilityGroup { children, kind, .. }: AbilityGroup,
        first: bool,
        by: Option<AbilityId>,
    ) -> bool {
        let stays = self.on_field(id);
        let mut starts = |&child: &AbilityId| {
            // 3063E38-3F48 counts the children that are ready before it starts any, which makes no other
            // one ready or unready. None is attached to a unit that has left meanwhile.
            let ready = || self.on_field(id) == stays && self.unit(id).ready(child);
            let casts = matches!(kind, Grouping::Sequence { .. }) || ready();
            casts && self.cast_directly(id, child, first, Some(ability))
        };
        let left = match kind {
            Grouping::Sequence { .. } if !children.first().is_some_and(&mut starts) => 0,
            Grouping::Sequence { .. } => children.len(),
            Grouping::Parallel => children.iter().filter(|&child| starts(child)).count(),
        };
        if left == 0 {
            return false;
        }
        // As that of each child.
        self.finish_buffs(id);
        if stays && !self.on_field(id) {
            return false;
        }
        let frame = self.fixed_frame_cnt();
        let abilities = &mut self.unit_mut(id).abilities;
        let group = &mut abilities[ability.0];
        group.cast = Some(Cast {
            routine: None,
            first,
            frame,
            duration: group.playback.duration,
            by,
            left,
        });
        // ResetCooldown, that of a sequence with `_alsoResetSubAbilityCooldown` (3069DE4).
        let renewed = match kind {
            Grouping::Sequence { .. } => &*children,
            Grouping::Parallel => &[],
        };
        for ability in renewed.iter().chain([&ability]) {
            abilities[ability.0].cooldown.restart();
        }
        true
    }
    /// `_OnSubAbilityFinished` of the group that casts the child whose end this is within.
    fn advance(&mut self, id: InstanceId, group: AbilityId, reason: End) {
        let a = &mut self.unit_mut(id).abilities[group.0];
        let (Attack::Group(AbilityGroup { children, kind, .. }), Some(cast)) =
            (&a.attack, &mut a.cast)
        else {
            return;
        };
        let always_next = match kind {
            // 3064448: the group ends with its last child, as that did.
            Grouping::Parallel => {
                cast.left -= 1;
                if cast.left == 0 {
                    self.end_cast(id, group, reason);
                }
                return;
            }
            Grouping::Sequence { always_next } => *always_next,
        };
        // 30697BC: the group ends with its last child, or as interrupted if the next one is refused
        // (3069AFC).
        if reason != End::Normal && !always_next {
            return self.end_cast(id, group, reason);
        }
        cast.left -= 1;
        let next = children.get(children.len() - cast.left).copied();
        let first = cast.first;
        let reason = match next {
            Some(next) if self.cast_directly(id, next, first, Some(group)) => return,
            Some(_) => End::Owner,
            None => End::Normal,
        };
        if self.unit(id).abilities[group.0].cast.is_some() {
            self.end_cast(id, group, reason);
        }
    }
    /// AbilityStandard.DoCast 26961C4. The one that `by` names hears of its end.
    pub(super) fn start_cast(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        mut aim: Aim,
        first: bool,
        by: Option<AbilityId>,
    ) {
        let a = &mut self.unit_mut(id).abilities[ability.0];
        let duration = a.playback.duration;
        a.cooldown.restart();
        // BuffAfterAffecting.OnEvent hears of the start of the cast (31189C4).
        a.pending = !a.after.is_empty();
        let instant = a.attack.instant();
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
                    let lost = !battle.spell(id, ability, &mut aim);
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
            routine: Some(routine),
            first,
            frame,
            duration,
            by,
            left: 0,
        });
        ability.listening = !instant;
        let Some(motion) = ability.playback.motion(first) else {
            return;
        };
        let front = motion.front;
        unit.playing = Some(Playing::start(motion));
        if front {
            let (c, mut tweens) = self.character_and_tweens(id);
            c.show_front(&mut tweens);
        }
    }
    /// What the event of a cast brings about. Returns false if the cast is lost for want of a target.
    fn spell(&mut self, id: InstanceId, ability: AbilityId, aim: &mut Aim) -> bool {
        // ActiveBuffAbility.DoOnSpellStart 303C144, which ends with the timer (303C3D0).
        if let Attack::Buffs { buffs, .. } = &self.unit(id).abilities[ability.0].attack {
            let buffs = buffs.clone();
            let put = |passive: &Passive| self.new_buff(id, Some(id), passive.clone());
            let given = buffs.iter().map(put).collect();
            let a = &mut self.unit_mut(id).abilities[ability.0];
            a.given = given;
            a.cooldown.restart();
            return true;
        }
        let (targets, needed) = match aim {
            Aim::Chosen(targets) => {
                let attack = &self.unit(id).abilities[ability.0].attack;
                let needed = !matches!(attack, Attack::Mark { .. });
                (std::mem::take(targets), needed)
            }
            // 2696368-9C, before the spell.
            Aim::AtEvent(selector, input) => {
                let mut targets = self.select(id, selector);
                // It takes the place of the last one (2694688-2694824).
                let kept = input.and_then(|input| input.lock(self));
                let kept = kept.filter(|&kept| self.valid_target(kept));
                if let Some(kept) = kept.filter(|kept| !targets.contains(kept)) {
                    targets.pop();
                    targets.push(kept);
                }
                let targets = targets.into_iter();
                let targets = targets.map(|target| ObjectPtr::new(self, target));
                (targets.collect(), input.is_some())
            }
        };
        if !self.reach(id, ability, &targets) && needed {
            return false;
        }
        // OnOutputAttackOrHeal 2695440, for the first spell of a cast (2692534-90), if the ability deals
        // or heals (2694D04).
        if !self.unit(id).commons.contains(&ability) {
            self.gain_sp(id, SpSource::Attack);
        }
        true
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
                Attack::Mark { buffs, .. } => Some(Hit::Buffs(buffs.clone())),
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
                Some(Hit::Buffs(buffs)) => {
                    for passive in buffs.iter() {
                        self.new_buff(target, Some(id), passive.clone());
                    }
                }
                None => {}
            }
        }
        reached
    }
    /// The unit itself ends its running attacks. The ability of its skill ends with the skill, and a
    /// common one goes on (100-p57-k, seq 87650-87794).
    pub(super) fn interrupt(&mut self, id: InstanceId) {
        for ability in self.unit(id).attacks() {
            self.interrupt_cast(id, ability);
        }
    }
    pub(super) fn interrupt_cast(&mut self, id: InstanceId, ability: AbilityId) {
        if self.unit(id).abilities[ability.0].cast.is_some() {
            self.end_cast(id, ability, End::Owner);
        }
    }
    /// AbilityStandard.StopAffect 268E2E0: the cast ends, and an ActiveBuffAbility takes its buffs back
    /// and is ready again (303B6A8).
    pub(super) fn stop_affect(&mut self, id: InstanceId, ability: AbilityId) {
        self.interrupt_cast(id, ability);
        let a = &mut self.unit_mut(id).abilities[ability.0];
        if let Attack::Buffs { .. } = a.attack {
            a.cooldown.make_ready();
            for buff in std::mem::take(&mut a.given) {
                self.end_buff(id, buff);
            }
        }
    }
    /// CleanupForNextCast 268AEE8 of every ability of a unit that has left, as each detaches: nothing
    /// hears of the end of its casts, no row shows it and no buff comes after it (100-p57-death, seq
    /// 142246 on).
    pub(super) fn drop_casts(&mut self, id: InstanceId) {
        for index in 0..self.unit(id).abilities.len() {
            self.unit_mut(id).abilities[index].pending = false;
            if self.unit(id).abilities[index].cast.is_some() {
                self.cleanup(id, AbilityId(index));
            }
        }
    }
    /// Unit.OnSwitchMode 2BCEE24 with `restartFSM`: the state of the operator `id`, which is not SKILL,
    /// starts again (462C6D0, 462C190).
    pub(super) fn restart_state(&mut self, id: InstanceId) {
        let state = self.character(id).state();
        // AttackState.OnExit 2B73C34 ends the attack of a replacement, which the mode has not dropped.
        if state == Character::ATTACK {
            self.interrupt(id);
        }
        self.change_state(id, (state, Unit::FINISHED));
        self.change_state(id, (Unit::FINISHED, state));
        let card = self.character(id).card;
        let born = self.running_game().run.squad[card].born;
        let (c, mut tweens) = self.character_and_tweens(id);
        c.restart(born, &mut tweens);
        if state != Character::ATTACK {
            return;
        }
        // 2B733B8: without an attack that is ready and a target for it, it goes on to IDLE.
        let attack = self.find_attack(id);
        match attack.filter(|(_, targets)| !targets.is_empty()) {
            Some((ability, targets)) => self.cast(id, ability, targets, true),
            None => {
                let now = self.fixed_play_time();
                let (c, mut tweens) = self.character_and_tweens(id);
                if let Some(change) = c.engage(false, now, &mut tweens) {
                    self.change_state(id, change);
                }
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
            let (unit, mut tweens) = self.unit_and_tweens(id);
            unit.face(to, true, &mut tweens);
        } else {
            let (c, mut tweens) = self.character_and_tweens(id);
            c.face(to, true, &mut tweens);
        }
    }
    /// CleanupForNextCast (268AEE8) stops this ability's sole routine and forgets the cast. By
    /// itself it leaves the clip playing, and it never removes the listener.
    fn cleanup(&mut self, id: InstanceId, ability: AbilityId) -> Cast {
        let cast = self.unit_mut(id).abilities[ability.0].cast.take();
        let cast = cast.expect("only a running cast ends");
        if let Some(routine) = cast.routine {
            assert!(
                self.stop_battle_coroutine(routine),
                "active cast must own a live routine"
            );
        }
        cast
    }
    /// Ends the running cast of `ability`, then lets the unit's state act on it.
    fn end_cast(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        // FinishIfNot 268B8A8.
        let Cast { duration, by, .. } = self.cleanup(id, ability);
        let before = self.unit(id).abilities[ability.0]
            .cooldown
            .remaining
            .raw_value();
        // OnAbilityFinish 2768A28, called by the first of the OnCastEnd overrides (2693114).
        self.finish_buffs(id);
        let half_frame = Fp::from_raw(self.delta_play_time_fp().raw_value() / 2);
        let unit = self.unit_mut(id);
        let stunned = unit.stunned();
        let a = &mut unit.abilities[ability.0];
        // EasyToStartAbility 306E2D8: HALF_FRAME, IsInHalfFrame 99EA408, applies only to a cast as
        // long as the current period.
        if duration.near(a.cooldown.period) && a.cooldown.remaining.below(half_frame) {
            a.cooldown.make_ready();
        }
        // A stunned unit does not play it (get_canUseAbility 27B12D8).
        if a.plays_end() && !stunned {
            unit.playing = None;
        }
        // UpdateCooldownWhenFinish 268AC50 comes after OnCastEnd (268B8D0-E4).
        if reason == End::Lost {
            a.cooldown.make_ready();
        }
        // OnCastEnd of a group, 30694C0 and 30641EC: ResetCooldown(false) of each child.
        if let Attack::Group(group) = &a.attack {
            for child in group.children.clone().iter() {
                self.unit_mut(id).abilities[child.0].cooldown.make_ready();
            }
        }
        if self.unit(id).strike == Some(ability) {
            // CastSkill.OnCastFinish 2A6105C: `_recoverSpIfNoTarget`, which an aimed one has, before
            // its first hit (268E420).
            if reason == End::Lost {
                self.refund_skill(id);
            }
            self.leave_skill(id, reason);
        } else if let Some(group) = by {
            self.advance(id, group, reason);
        } else if !self.unit(id).commons.contains(&ability) {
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
            after: self.unit(id).abilities[ability.0]
                .cooldown
                .remaining
                .raw_value(),
        });
    }
    /// A hit on `target`. `source` is `None` for a unit that is no object any more, and `atk` the
    /// attack that it had when it struck or launched.
    pub(in crate::engine) fn deal(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        content: &Content,
    ) {
        // The list of the attachments of a source that has left is empty (93-p56b battle 0, F1699).
        let left = source.is_none_or(|id| !self.on_field(id));
        for HitBuff { passive, attached } in content.buffs.iter() {
            if !(*attached && left) {
                self.new_buff(target, source, passive.clone());
            }
        }
        let atk = match content.base {
            Base::Current => source.map_or(atk, |id| self.unit(id).atk()),
            Base::Launch { .. } => atk,
            Base::TargetMaxHp => self.unit(target).max_hp(),
        };
        if let (Base::Launch { sourced }, DamageType::Physical | DamageType::Arts) =
            (content.base, content.damage)
        {
            // 2BF8A2C calls OnCalculateCachedProjectileDamage (2763D90), which no buff here listens to,
            // in place of OnCalculateDamage, and forgets the source only then.
            if let Some(source) = source {
                self.finish_buffs(source);
            }
            let source = source.filter(|_| sourced);
            return self.settle(source, target, atk * content.scale, content.damage);
        }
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
        // CalculateHeal calls none of its events (2735BE8-F0).
        if let (Some(source), DamageType::Physical | DamageType::Arts) = (source, damage) {
            let operand = Operand::Scale(&mut scale);
            self.raise(BuffEvent::CalculateDamage, source, target, operand);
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
        let mut hit = HpChange {
            source,
            damage,
            change: amount,
            cancelled: None,
        };
        // ApplyModifier returns before it asks the target for what MathUtil.IsZero accepts (27AA040).
        if !amount.near(Fp::from(0)) {
            // OnBeforeApplyingModifier 275E61C from 27AA09C and OnOutputModifier 275F82C from
            // 27AA114, before any flag or the HP.
            self.finish_buffs(target);
            if let Some(source) = source {
                self.finish_buffs(source);
                // 27C10B0, for no heal.
                if damage != DamageType::Heal {
                    let operand = Operand::Hit(&mut hit);
                    self.raise(BuffEvent::OutputDamage, source, source, operand);
                }
            }
        }
        hit.cancelled = self.unit(target).cancels(hit.change, damage);
        // OnTakeDamage 27C4568, before the HP is written: for the last hit as well, but not for an
        // amount of zero, for which ApplyModifier has returned.
        if damage != DamageType::Heal && hit.cancelled != Some(Cancel::None) {
            // 27C46DC: also for a hit that a buff then evades (27C46FC).
            if hit.cancelled.is_none() {
                self.gain_sp(target, SpSource::Hit);
            }
            let operand = Operand::Hit(&mut hit);
            self.raise(BuffEvent::TakeDamage, target, target, operand);
        }
        self.apply(target, before, amount, &hit);
    }
    /// ApplyModifier 27A9F3C from 27AA128 on: what `hit` does to the HP that was `before`, unless
    /// something has cancelled it. `amount` is what was asked for.
    pub(super) fn apply(&mut self, target: InstanceId, before: Fp, amount: Fp, hit: &HpChange) {
        let uid = self.instance_uid(target);
        let source = hit.source.map_or(0, |id| self.instance_uid(id));
        let kept = self.unit(target).hp;
        if hit.cancelled.is_none() {
            // get_finalDelta 29D0010: a value that has wrapped below zero changes nothing.
            let change = match hit.damage {
                DamageType::Heal => hit.change.max(Fp::from(0)),
                _ => hit.change.min(Fp::from(0)),
            };
            // DoApplyModifier 27C2754.
            let (_, consumer) = self.write_hp(target, kept + change);
            self.settle_zero(target, hit.source, consumer);
        }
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
        if let Some(reason) = hit.cancelled {
            self.record(Event::Cancel {
                uid,
                source,
                reason: reason as i32,
            });
        }
    }
    /// SetHpInternal 27BD378 up to its write. An `hp` that leaves nothing of a unit that is alive is an
    /// attempt, of which its buffs hear first (27BD514-B4). One that is cancelled changes the HP of that
    /// moment by its real delta alone (27BD5E8-610) and leaves 1 at least (27BD974); any other writes
    /// `hp`. Returns the HP before the write, and the consumer for [`Self::settle_zero`].
    pub(super) fn write_hp(&mut self, id: InstanceId, mut hp: Fp) -> (Fp, Option<u32>) {
        let unit = self.unit(id);
        let change = hp - unit.hp;
        let mut attempt = Attempt {
            change,
            cancelled: false,
            delta: Fp::from(0),
            consumer: None,
        };
        if unit.has_hp() && hp.at_most(Fp::from(0)) {
            let event = BuffEvent::BeforeTrySetHpZero;
            if change.near(Fp::from(0)) {
                attempt.cancelled = true;
                // The walk comes to it first, whether it listens or not.
                attempt.consumer = unit.buffs.first().filter(|_| unit.buffs.hears(event));
            }
            self.raise(event, id, id, Operand::Attempt(&mut attempt));
            if attempt.cancelled {
                hp = self.unit(id).hp + attempt.delta;
            }
        }
        let before = self.unit(id).hp;
        self.unit_mut(id).set_hp(hp, attempt.cancelled);
        (before, attempt.consumer)
    }
    /// What it does after the write: it ends a unit whose HP it has set to zero, by the hand of
    /// `killer` if that is what has done it, or lets the buffs hear of the `consumer` of the attempt
    /// (27BDB0C-3C). A buff of an enemy that has died sets none.
    pub(super) fn settle_zero(
        &mut self,
        id: InstanceId,
        killer: Option<InstanceId>,
        consumer: Option<u32>,
    ) {
        if let Some(consumer) = consumer {
            let operand = Operand::Consumer(consumer);
            return self.raise(BuffEvent::PostTrySetHpZero, id, id, operand);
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
