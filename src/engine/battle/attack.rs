use super::{BattleController, HALF_FIXED_DELTA_TIME_FP, Reason};
use crate::engine::context::{AbilityRef, AttackInfo, Attempt, HpChange, Layer, Modification};
use crate::engine::{
    BattleEvent, BuffEvent, BuffId, EnemyState, Flag, Fp, InstanceId, ObjectPtr, Routine, Step,
    UnitEvent, wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    Ability, AbilityBuff, AbilityGroup, AbilityId, Attack, Base, Cancel, Cast, Character, Content,
    DamageType, Grouping, Hit, HitBuff, Playing, Selector, TriggerId, Unit,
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
    /// AT_BEGINING: those that it was cast on. It is lost without any of them, but for an
    /// [`Attack::Mark`].
    Chosen(Vec<ObjectPtr>),
    /// BEFORE_SPELL_START: those that this finds when the event comes. The one that the cast was made
    /// on is among them while it is alive (`_alwaysIncludeTarget`), and without any the cast is lost.
    /// One that was made on no one goes on without any (`_allowNoTarget`).
    AtEvent(Selector, Option<ObjectPtr>),
}

impl BattleController {
    pub(in crate::engine) fn tick_character(&mut self, id: InstanceId, dt: Fp) {
        if self.unit(id).hp == Fp::from(0) {
            return;
        }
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
                // Character.OnLocate 2B6A19C, then BornState.OnExit 2B7129C.
                self.emit(UnitEvent::Locate, id, Layer::default());
                self.raise(BuffEvent::OwnerLocate, id, Layer::default());
                self.emit(BattleEvent::CharacterLocate, id, Layer::default());
                self.raise(BuffEvent::OwnerBornExit, id, Layer::default());
            }
            self.change_state(id, change);
        } else if c.acts() {
            self.act(id, false);
        }
        self.tick_entity(id, dt);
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
    pub(in crate::engine) fn tick_enemy(&mut self, id: InstanceId, dt: Fp) {
        let uid = self.instance_uid(id);
        let e = self.enemy(id);
        let searches = e.state() == Some(EnemyState::Move) && e.blocker.is_none();
        let attack = searches.then(|| self.find_attack(id)).flatten();
        let attack = attack.filter(|(_, targets)| !targets.is_empty());
        let now = self.fixed_play_time();
        let (stage, enemy, mut tweens) = self.stage_and_enemy(id);
        let beside = enemy.beside_highland(&stage.map);
        let transition = enemy.tick_state(stage, (now, dt), attack.is_some(), &mut tweens);
        if let Some(change) = transition {
            // 276DBE0.
            if change.0 == EnemyState::Unbalance as i32 {
                self.raise(BuffEvent::BeforeExitUnbalancedState, id, Layer::default());
            }
            // As the exits of ATTACK and COMBAT do (2B92DB4–E2C, 2B95448–CC).
            if change.1 == EnemyState::Stun as i32 {
                self.interrupt(id);
            }
            self.change_state(id, change);
        } else if beside {
            // 276D82C.
            self.raise(BuffEvent::CollideWithHighland, id, Layer::default());
        }
        if let Some((ability, targets)) = attack {
            self.cast(id, ability, targets, true);
        } else {
            let entered = transition.map(|(_, to)| to) == Some(EnemyState::Combat as i32);
            self.act(id, entered);
        }
        self.tick_entity(id, dt);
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
    fn tick_entity(&mut self, id: InstanceId, dt: Fp) {
        self.tick_buffs(id, dt);
        // 2759FF0.
        self.finish_buffs(id);
        if !self.valid_target(id) {
            return;
        }
        let frame = self.fixed_frame_cnt();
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
                let after = a.after.clone();
                for passive in after.iter() {
                    self.new_buff(id, Some(id), passive);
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
        if !self.is_enemy(id) {
            // 2B6A9BC.
            self.emit(BattleEvent::CharacterAtkOrCbt, id, Layer::default());
        }
        // 276B3CC.
        self.raise(BuffEvent::BeforeAttack, id, Layer::default());
        // An attack does not start if that has switched the mode (2B736E8). ATTACK stays.
        if self.unit(id).mode != mode {
            return;
        }
        let aim = if self.unit(id).abilities[ability.0].at_event {
            let (_, trigger) = self.unit(id).attack().expect("it is the attack");
            let selector = self.unit(id).triggers[trigger.0].selector.clone();
            Aim::AtEvent(selector, Some(ObjectPtr::new(self, targets[0])))
        } else {
            let chosen = targets.iter().map(|&target| ObjectPtr::new(self, target));
            Aim::Chosen(chosen.collect())
        };
        if !self.start_cast(id, ability, aim, first, None) {
            return;
        }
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
    /// A unit that is leaving can cast until [`Self::leave`] drops all that it casts.
    pub(crate) fn cast_directly(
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
        let targets = targets.into_iter();
        let targets = targets.map(|target| ObjectPtr::new(self, target));
        let aim = Aim::Chosen(targets.collect());
        self.start_cast(id, ability, aim, first, by)
    }
    /// AbilityStandard.CastToTarget 268D79C on the unit itself: only an ability that is ready takes it.
    pub(crate) fn cast_on_itself(&mut self, id: InstanceId, ability: AbilityId) -> bool {
        if !self.unit(id).ready(ability) || !self.cast_directly(id, ability, true, None) {
            return false;
        }
        let uid = self.instance_uid(id);
        self.record(Event::Cast {
            uid,
            target: uid,
            cooldown: self.unit(id).abilities[ability.0]
                .cooldown
                .remaining
                .raw_value(),
        });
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
        if !self.start_casting(id, ability, first, by, left) {
            return false;
        }
        let abilities = &mut self.unit_mut(id).abilities;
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
        let first = a.first;
        let reason = match next {
            Some(next) if self.cast_directly(id, next, first, Some(group)) => return,
            Some(_) => End::Owner,
            None => End::Normal,
        };
        if self.unit(id).abilities[group.0].cast.is_some() {
            self.end_cast(id, group, reason);
        }
    }
    /// Ability.StartCastingInternal 268C370: the ability is casting before the buffs of its owner hear of
    /// it (2692AD0), so a node there finds it so. Returns whether the unit is still there; if not, its
    /// abilities are gone.
    fn start_casting(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        first: bool,
        by: Option<AbilityId>,
        left: usize,
    ) -> bool {
        let stays = self.on_field(id);
        let frame = self.fixed_frame_cnt();
        let a = &mut self.unit_mut(id).abilities[ability.0];
        a.first = first;
        a.cast = Some(Cast {
            frame,
            duration: a.playback.duration,
            by,
            left,
        });
        self.raise_ability(BuffEvent::AbilityStart, id, ability);
        !stays || self.on_field(id)
    }
    /// The common end of CastToTarget 268D79C and CastDirectly 268DC1C, once the targets are known. The
    /// one that `by` names hears of its end. Returns whether the unit is still there.
    pub(super) fn start_cast(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        aim: Aim,
        first: bool,
        by: Option<AbilityId>,
    ) -> bool {
        self.cleanup(id, ability);
        let (targets, input, selector) = match aim {
            Aim::Chosen(targets) => {
                let input = targets.first().copied();
                (targets, input, None)
            }
            Aim::AtEvent(selector, input) => (Vec::new(), input, Some(selector)),
        };
        let a = &mut self.unit_mut(id).abilities[ability.0];
        a.targets = targets;
        a.cooldown.restart();
        let duration = a.playback.duration;
        let instant = a.attack.instant();
        if !self.start_casting(id, ability, first, by, 0) {
            return false;
        }
        // DealWithFaceDirection comes after the event (306B350-7C).
        if let Attack::Mark { .. } = self.unit(id).abilities[ability.0].attack {
            // `_faceToDefault`, although it plays nothing (306B614-30).
            let (c, mut tweens) = self.character_and_tweens(id);
            c.face_deployment(&mut tweens);
        } else if let Some(target) = input.and_then(|input| input.lock(self)) {
            self.face_target(id, target);
        }
        let unit = self.unit_mut(id);
        if let Some(motion) = unit.abilities[ability.0].playback.motion(first) {
            let front = motion.front;
            unit.playing = Some(Playing::start(motion));
            if front {
                let (c, mut tweens) = self.character_and_tweens(id);
                c.show_front(&mut tweens);
            }
        }
        self.do_cast(id, ability, (selector, input), (duration, instant));
        true
    }
    /// AbilityStandard._DoCast 26961C4. It runs even if the cast has ended as it started (268DEEC), and
    /// then finds whom it was cast on gone.
    fn do_cast(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        (selector, input): (Option<Selector>, Option<ObjectPtr>),
        (duration, instant): (Fp, bool),
    ) {
        let a = &mut self.unit_mut(id).abilities[ability.0];
        // BuffAfterAffecting.OnEvent hears of the start of the cast (31189C4).
        a.pending = !a.after.is_empty();
        a.listening = !instant;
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
                        // The event waiter yields before its first predicate check.
                        wait_while_for_fixed_seconds_fp(
                            move |b| b.unit(id).abilities[ability.0].listening,
                            duration,
                        )
                    })
                }
                Phase::Spell => {
                    battle.unit_mut(id).abilities[ability.0].listening = false;
                    battle.raise_ability(BuffEvent::BeforeAbilitySpellOn, id, ability);
                    let found = selector
                        .as_ref()
                        .is_none_or(|selector| battle.update_targets(id, ability, selector, input));
                    let lost = !found || !battle.execute_spell(id, ability, input);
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
        let a = &mut self.unit_mut(id).abilities[ability.0];
        a.routines.push(routine);
    }
    /// The buffs of `owner` hear of `event` of its `ability`.
    pub(super) fn raise_ability(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        ability: AbilityId,
    ) {
        let given = Layer {
            ability: Some(self.ability_ref(owner, ability)),
            ..Layer::default()
        };
        self.raise(event, owner, given);
    }
    fn ability_ref(&self, owner: InstanceId, ability: AbilityId) -> AbilityRef {
        let owner = ObjectPtr::new(self, owner);
        AbilityRef { owner, ability }
    }
    /// AbilityStandard.ExecuteSpell 269225C: all that it brings about finds the ability and its owner in
    /// the context. If the buffs that hear of it first end the cast, its targets are gone.
    fn execute_spell(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        input: Option<ObjectPtr>,
    ) -> bool {
        let own = ObjectPtr::new(self, id);
        let main = input.and_then(|input| input.lock(self));
        self.within(
            |top| {
                top.ability = Some(AbilityRef {
                    owner: own,
                    ability,
                });
                top.source = Some(own);
            },
            |battle| {
                battle.within(
                    |top| top.main_target = main,
                    |battle| battle.raise_ability(BuffEvent::AbilitySpellOn, id, ability),
                );
                battle.spell(id, ability, input)
            },
        )
    }
    /// UpdateTargets 2693B44 for BEFORE_SPELL_START, before the spell (2696368-9C). Returns whether the
    /// cast goes on.
    fn update_targets(
        &mut self,
        id: InstanceId,
        ability: AbilityId,
        selector: &Selector,
        input: Option<ObjectPtr>,
    ) -> bool {
        let mut targets = self.select(id, selector);
        // It takes the place of the last one (2694688-2694824).
        let kept = input.and_then(|input| input.lock(self));
        let kept = kept.filter(|&kept| self.valid_target(kept));
        if let Some(kept) = kept.filter(|kept| !targets.contains(kept)) {
            targets.pop();
            targets.push(kept);
        }
        let targets = targets.into_iter();
        let targets: Vec<_> = targets.map(|t| ObjectPtr::new(self, t)).collect();
        let found = !targets.is_empty() || input.is_none();
        self.unit_mut(id).abilities[ability.0].targets = targets;
        found
    }
    /// What the event of a cast brings about. Returns false if the cast is lost for want of a target.
    fn spell(&mut self, id: InstanceId, ability: AbilityId, input: Option<ObjectPtr>) -> bool {
        // ActiveBuffAbility.DoOnSpellStart 303C144, which ends with the timer (303C3D0).
        if let Attack::Buffs { buffs, .. } = &self.unit(id).abilities[ability.0].attack {
            let buffs = buffs.clone();
            let put = |passive: &AbilityBuff| self.new_buff(id, Some(id), passive);
            let given = buffs.iter().filter_map(put).collect();
            let a = &mut self.unit_mut(id).abilities[ability.0];
            a.given = given;
            a.cooldown.restart();
            return true;
        }
        // One that was cast on no one goes on without any (`_allowNoTarget`), and so does a mark.
        let mark = matches!(
            self.unit(id).abilities[ability.0].attack,
            Attack::Mark { .. }
        );
        let needed = input.is_some() && !mark;
        let input = input.and_then(|input| input.lock(self));
        if !self.reach(id, ability, input) && needed {
            return false;
        }
        // OnOutputAttackOrHeal 2695440, for the first spell of a cast (2692534-90), if the ability deals
        // or heals (2694D04). Here a cast has one spell.
        if !self.unit(id).commons.contains(&ability) {
            self.raise_ability(BuffEvent::OutputAtkOrHeal, id, ability);
            self.gain_sp(id, SpSource::Attack);
            self.raise_ability(BuffEvent::OutputAtkOrHealEachSpell, id, ability);
        }
        true
    }
    /// AbilityStandard.DoCastOnTargets 2693824: one after another, each judged when its turn comes,
    /// wherever it is by then, until the cast has ended. Returns whether there was one.
    fn reach(&mut self, id: InstanceId, ability: AbilityId, input: Option<InstanceId>) -> bool {
        let own = ObjectPtr::new(self, id);
        let mut reached = false;
        for index in 0.. {
            let Ability {
                attack,
                playback,
                first,
                targets,
                ..
            } = &self.unit(id).abilities[ability.0];
            let Some(&aimed) = targets.get(index) else {
                break;
            };
            let hit = match attack {
                Attack::Instant(content) => Some(Hit::Strike(content.clone())),
                Attack::Mark { buffs, .. } => Some(Hit::Buffs(buffs.clone())),
                _ => {
                    let motion = playback.motion(*first);
                    motion.and_then(|motion| motion.hit.clone())
                }
            };
            let Some(target) = aimed.lock(self).filter(|&t| self.valid_target(t)) else {
                continue;
            };
            reached = true;
            self.record(Event::Effect {
                uid: self.instance_uid(id),
                target: self.instance_uid(target),
            });
            // OnCastOnTarget 2691904.
            let layer = |top: &mut Layer| {
                top.target = Some(aimed);
                top.main_target = input;
            };
            self.within(layer, |battle| battle.strike(id, target, hit));
            if own.lock(self).is_some() {
                let given = Layer {
                    ability: Some(AbilityRef {
                        owner: own,
                        ability,
                    }),
                    target: Some(aimed),
                    ..Layer::default()
                };
                self.raise(BuffEvent::AbilityCastOnTarget, id, given);
            }
            // CheckFinished 2693A2C.
            if self.unit(id).abilities[ability.0].cast.is_none() {
                break;
            }
        }
        reached
    }
    fn strike(&mut self, id: InstanceId, target: InstanceId, hit: Option<Hit>) {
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
                    self.new_buff(target, Some(id), passive);
                }
            }
            None => {}
        }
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
                self.remove_buff(buff);
            }
        }
    }
    /// CleanupForNextCast 268AEE8 of every ability of a unit that has left, as each detaches: nothing
    /// hears of the end of its casts, no row shows it and no buff comes after it (100-p57-death, seq
    /// 142246 on).
    pub(super) fn drop_casts(&mut self, id: InstanceId) {
        for index in 0..self.unit(id).abilities.len() {
            self.unit_mut(id).abilities[index].pending = false;
            self.cleanup(id, AbilityId(index));
        }
    }
    /// Unit.OnSwitchMode 2BCEE24 with `restartFSM`: the state of the operator `id`, which is not SKILL,
    /// starts again (462C6D0, 462C190).
    pub(crate) fn restart_state(&mut self, id: InstanceId) {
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
    pub(crate) fn change_mode(&mut self, id: InstanceId, mode: usize) {
        // InactiveMode 2BCB9F4, Ability.DoDetach 268A328-50 and 268A40C.
        for ability in self.unit(id).slots().abilities() {
            let a = &self.unit(id).abilities[ability.0];
            match (a.cast.is_some(), a.interrupt_on_detach) {
                (true, true) => self.end_cast(id, ability, End::Owner),
                _ => {
                    self.cleanup(id, ability);
                }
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
    /// CleanupForNextCast (268AEE8, 268E438) stops what this ability still has to do and forgets the cast
    /// and whom it was on. By itself it leaves the clip playing, and it never removes the listener.
    fn cleanup(&mut self, id: InstanceId, ability: AbilityId) -> Option<Cast> {
        let a = &mut self.unit_mut(id).abilities[ability.0];
        a.targets.clear();
        let cast = a.cast.take();
        for routine in std::mem::take(&mut a.routines) {
            self.stop_battle_coroutine(routine);
        }
        cast
    }
    /// Ends the running cast of `ability`, then lets the unit's state act on it.
    fn end_cast(&mut self, id: InstanceId, ability: AbilityId, reason: End) {
        // FinishIfNot 268B8A8.
        let cast = self.cleanup(id, ability);
        let Cast { duration, by, .. } = cast.expect("only a running cast ends");
        let before = self.unit(id).abilities[ability.0]
            .cooldown
            .remaining
            .raw_value();
        // Entity.OnAbilityFinish 27C326C, called by the first of the OnCastEnd overrides (2693114).
        self.raise_ability(BuffEvent::AbilityFinish, id, ability);
        if reason == End::Owner {
            self.raise_ability(BuffEvent::AbilityInterrupted, id, ability);
        }
        let unit = self.unit_mut(id);
        let stunned = unit.stunned();
        let a = &mut unit.abilities[ability.0];
        // EasyToStartAbility 306E2D8: HALF_FRAME, IsInHalfFrame 99EA408, applies only to a cast as
        // long as the current period.
        if duration.near(a.cooldown.period) && a.cooldown.remaining.below(HALF_FIXED_DELTA_TIME_FP)
        {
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
            // 2B6AD48, 2B8E014.
            self.raise_ability(BuffEvent::AfterAttack, id, ability);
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
    pub(crate) fn deal(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        atk: Fp,
        content: &Content,
    ) {
        // The list of the attachments of a source that has left is empty (93-p56b battle 0, F1699).
        let left = source.is_none_or(|id| !self.on_field(id));
        for HitBuff { buff, attached } in content.buffs.iter() {
            if !(*attached && left) {
                self.new_buff(target, source, buff);
            }
        }
        let atk = match content.base {
            Base::Current => source.map_or(atk, |id| self.unit(id).atk()),
            Base::Launch { .. } => atk,
            Base::TargetMaxHp => self.unit(target).max_hp(),
        };
        let mut info = AttackInfo {
            atk,
            atk_scale: content.scale,
        };
        let damage = content.damage;
        if let (Base::Launch { sourced }, true) = (content.base, damage != DamageType::Heal) {
            // CalculateCachedAtkDamageFromProjectile 2BF8A2C forgets the source only after its event.
            if let Some(source) = source {
                let event = BuffEvent::CalculateCachedProjectileDamage;
                self.raise_attack(event, source, target, &mut info);
            }
            let amount = self.formula(None, target, info, damage);
            self.settle(source.filter(|_| sourced), target, amount, damage);
            return;
        }
        let amount = self.formula(source, target, info, damage);
        self.settle(source, target, amount, damage);
    }
    /// BattleFormula.CalculateDamage 2734A9C, and CalculateHeal 2735C0C, which calls none of the events
    /// (2735BE8-F0). `source` is whoever hears of it.
    pub(super) fn formula(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        mut info: AttackInfo,
        damage: DamageType,
    ) -> Fp {
        let damages = damage != DamageType::Heal;
        let source = source.filter(|_| damages);
        if let Some(source) = source {
            self.raise_attack(BuffEvent::CalculateDamage, source, target, &mut info);
        }
        if damages {
            self.raise_attack(BuffEvent::BeingCalculateDamage, target, target, &mut info);
        }
        let amount = self
            .unit(target)
            .calculate(info.atk * info.atk_scale, damage);
        if let Some(source) = source {
            self.raise_attack(BuffEvent::AfterCalculateDamage, source, target, &mut info);
        }
        amount
    }
    /// The buffs of `owner` hear of `event` of an attack on `target`, which can change `info`.
    fn raise_attack(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        target: InstanceId,
        info: &mut AttackInfo,
    ) {
        let given = Layer {
            target: Some(ObjectPtr::new(self, target)),
            atk_info: *info,
            ..Layer::default()
        };
        *info = self.raise(event, owner, given).atk_info;
    }
    /// What a change of the HP of `target` by this `amount` does. Returns whether it counts.
    pub(super) fn settle(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        amount: Fp,
        damage: DamageType,
    ) -> bool {
        let before = self.unit(target).hp;
        let mut hit = HpChange {
            source,
            target,
            damage,
            change: amount,
            cancelled: None,
        };
        // ApplyModifier returns for an amount of zero before anyone hears of it (27AA040).
        if !hit.is_cancelled() {
            // 275E61C from 27AA09C and 275F82C from 27AA114, before any flag or the HP.
            self.raise_hit(BuffEvent::BeforeApplyingModifier, target, &mut hit);
            if let Some(source) = source {
                self.raise_hit(BuffEvent::OutputModifier, source, &mut hit);
                // 27C10B0, for no heal.
                if damage != DamageType::Heal {
                    self.raise_hit(BuffEvent::OutputDamage, source, &mut hit);
                }
            }
            if let Some(reason) = self.unit(target).cancels(damage) {
                hit.cancelled = Some(reason);
            }
            // OnTakeDamage 27C4568, before the HP is written: for the last hit as well.
            if damage != DamageType::Heal {
                // 27C46DC, 27C6354: also for a hit that a buff then evades (27C46FC).
                if !hit.is_cancelled() {
                    self.gain_sp(target, SpSource::Hit);
                }
                self.raise_hit(BuffEvent::TakeDamage, target, &mut hit);
            } else {
                // OnTakeHeal 27C1960: no buff hears of it.
                let given = Layer {
                    modifier: Modification::Hp(hit),
                    ..Layer::default()
                };
                self.emit(UnitEvent::TakeHeal, target, given);
            }
        }
        self.apply(target, before, amount, &hit);
        // Entity.OnAppliedModifier 27C14C8.
        if !hit.is_cancelled() {
            self.raise_hit(BuffEvent::AppliedModifier, target, &mut hit);
            if let Some(source) = source {
                let event = match damage {
                    DamageType::Heal => BuffEvent::AfterOutputHeal,
                    _ => BuffEvent::AfterOutputDamage,
                };
                self.raise_hit(event, source, &mut hit);
            }
        }
        !hit.is_cancelled()
    }

    /// The heal of a node. The flag SKIP_MODIFIER_EVENT of a `silent` one takes it past every event of
    /// ApplyModifier (27AA080-90): HEAL_FREE does not cancel it, and no buff finishes for it. The two
    /// events that remain, 275F0A8 and 275F9B0, finish some only after an action, which none has.
    /// Returns whether it counts.
    pub(crate) fn heal(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        amount: Fp,
        silent: bool,
    ) -> bool {
        let unit = self.unit(target);
        if !unit.has_hp() {
            return false;
        }
        if !silent {
            return self.settle(source, target, amount, DamageType::Heal);
        }
        let hit = HpChange {
            source,
            target,
            damage: DamageType::Heal,
            change: amount,
            cancelled: None,
        };
        self.apply(target, unit.hp, amount, &hit);
        !hit.is_cancelled()
    }

    /// The buffs of `owner` hear of `event`, which can change `hit`.
    pub(crate) fn raise_hit(&mut self, event: BuffEvent, owner: InstanceId, hit: &mut HpChange) {
        let given = Layer {
            modifier: Modification::Hp(*hit),
            ..Layer::default()
        };
        if let Modification::Hp(changed) = self.raise_modifier(event, owner, given) {
            *hit = changed;
        }
    }

    /// The buffs of `owner` hear of `event`, then its pool, and for some events that of the battle
    /// (27C0E4C, 27C0FB0, 27C14C8, 27C1C94, 27C1F7C, 27C4568). Returns the modifier as the buffs leave
    /// it.
    pub(super) fn raise_modifier(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        given: Layer,
    ) -> Modification {
        let modifier = self.raise(event, owner, given).modifier;
        let (unit, all) = match event {
            BuffEvent::BeforeApplyingModifier => (
                UnitEvent::BeforeApplyingModifier,
                Some(BattleEvent::BeforeApplyingModifier),
            ),
            BuffEvent::AppliedModifier => (
                UnitEvent::AppliedModifier,
                Some(BattleEvent::AppliedModifier),
            ),
            BuffEvent::OutputModifier => (UnitEvent::OutputModifier, None),
            BuffEvent::OutputDamage => (UnitEvent::OutputDamage, None),
            BuffEvent::TakeDamage => (UnitEvent::TakeDamage, None),
            BuffEvent::EvadeDamage => (UnitEvent::EvadeDamage, None),
            _ => return modifier,
        };
        let given = Layer { modifier, ..given };
        self.emit(unit, owner, given);
        if let Some(event) = all {
            self.emit(event, owner, given);
        }
        modifier
    }

    /// ApplyModifier 27A9F3C from 27AA128 on: what `hit` does to the HP that was `before`, unless
    /// something has cancelled it. `amount` is what was asked for.
    pub(super) fn apply(&mut self, target: InstanceId, before: Fp, amount: Fp, hit: &HpChange) {
        let uid = self.instance_uid(target);
        let source = hit.source.map_or(0, |id| self.instance_uid(id));
        let kept = self.unit(target).hp;
        if !hit.is_cancelled() {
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
        if hit.is_cancelled() {
            self.record(Event::Cancel {
                uid,
                source,
                reason: hit.cancelled.unwrap_or(Cancel::None) as i32,
            });
        }
    }
    /// SetHpInternal 27BD378 up to its write. An `hp` that leaves nothing of a unit that is alive is an
    /// attempt, of which its buffs hear first (27BD514-B4). One that is cancelled changes the HP of that
    /// moment by its real delta alone (27BD5E8-610) and leaves 1 at least (27BD974); any other writes
    /// `hp`. Returns the HP before the write, and the consumer for [`Self::settle_zero`].
    pub(super) fn write_hp(&mut self, id: InstanceId, mut hp: Fp) -> (Fp, Option<BuffId>) {
        let unit = self.unit(id);
        let mut attempt = Attempt::new(id, hp - unit.hp);
        let (mut cancelled, mut consumer) = (false, None);
        if unit.has_hp() && hp.at_most(Fp::from(0)) {
            let given = Layer {
                modifier: Modification::ZeroHp(attempt),
                ..Layer::default()
            };
            let raised = self.raise(BuffEvent::BeforeTrySetHpZero, id, given);
            if let Modification::ZeroHp(changed) = raised.modifier {
                attempt = changed;
            }
            consumer = raised.consumer;
            cancelled = attempt.is_cancelled();
            if cancelled {
                hp = self.unit(id).hp + attempt.delta;
            }
        }
        let before = self.unit(id).hp;
        self.unit_mut(id).set_hp(hp, cancelled);
        (before, consumer)
    }
    /// What it does after the write: it ends a unit whose HP it has set to zero, by the hand of
    /// `killer` if that is what has done it, or lets the buffs hear of the `consumer` of the attempt
    /// (27BDB0C-3C). A buff of an enemy that has died sets none.
    pub(super) fn settle_zero(
        &mut self,
        id: InstanceId,
        killer: Option<InstanceId>,
        consumer: Option<BuffId>,
    ) {
        if consumer.is_some() {
            let given = Layer {
                main_buff: consumer,
                ..Layer::default()
            };
            self.raise(BuffEvent::PostTrySetHpZero, id, given);
            return;
        }
        let dead = self.is_enemy(id) && self.enemy(id).state().is_none();
        if self.unit(id).hp == Fp::from(0) && !dead {
            self.record(Event::HpZero {
                uid: self.instance_uid(id),
            });
            // Entity.OnHpZero 27C00E8.
            self.raise(BuffEvent::OwnerBeforeDead, id, Layer::default());
            self.finish_by(id, Reason::Death, killer);
        }
    }
}
