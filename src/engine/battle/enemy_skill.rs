//! How an enemy picks what it casts, its skills among that, and what the end of a cast brings about: AttackWrapper
//! (cs 477610), CombatWrapper (cs 477680) and EnemySkill (cs 489000).
use super::BattleController;
use super::ability::Channel;
use crate::engine::{Attribute, EnemyState, Flag, Fp, InstanceId, ObjectPtr, PeriodicTimer};
use crate::entity::{
    AbilityRef, EnemySkill, EnemySkillBehaviour, FinishReason, Finished, Masks, Pick, Provider,
    Started, StateMachine, Targeting,
};
use crate::trace::Event;
use std::sync::Arc;

impl BattleController {
    fn enemy_skill(&self, id: InstanceId, i: usize) -> &EnemySkill {
        &self.enemy(id).skills[i]
    }

    /// Whether the objects above it are on: that of the enemy, and of the others only those of the modes can be off.
    fn below_active(&self, id: InstanceId, i: usize) -> bool {
        !self.enemy(id).hidden && self.in_mode(id, i)
    }
    fn in_mode(&self, id: InstanceId, i: usize) -> bool {
        let mode = self.enemy_skill(id, i).spec.mode;
        mode.is_none_or(|mode| mode == self.unit(id).mode)
    }

    /// Enemy.TryFindFirstEnabledEnemySkill 2B8C2E4: the first one of the name `key`, or of those that are on if it
    /// `asks` for that. Without that it is TryGetFirstAttachedSkill 2B9EC1C too.
    pub(crate) fn find_enemy_skill(&self, id: InstanceId, key: &str, asks: bool) -> Option<usize> {
        self.enemy(id)
            .skills
            .iter()
            .enumerate()
            .position(|(i, own)| {
                // activeInHierarchy.
                (!asks || own.on && self.below_active(id, i)) && *own.spec.key == *key
            })
    }

    /// _AssignSkill 2B8B54C, whose abilities have their data by now.
    pub(crate) fn assign_enemy_skills(&mut self, id: InstanceId) {
        let combat = Arc::clone(&self.unit(id).combat);
        let unit = self.unit(id);
        let skills = combat.enemy_skills.iter().map(|spec| {
            let ability = unit.parts[spec.ability.0].clone();
            let trigger = spec.trigger.map(|own| unit.triggers[own.0].clone());
            EnemySkill::new(Arc::clone(spec), ability, trigger)
        });
        let skills: Vec<_> = skills.collect();
        self.enemy_mut(id).skills = skills;
        for i in 0..combat.enemy_skills.len() {
            let (ability, active) = (self.enemy_skill(id, i).ability.clone(), self.in_mode(id, i));
            self.activate_ability(&ability, active);
            // _OnCastStart 27ADE14.
            let owner = ObjectPtr::new(self, id);
            let begins: Started = Arc::new(move |battle, _| {
                if let Some(id) = owner.lock(battle) {
                    battle.each_skill_part(id, i, |battle, own| own.cast_start(battle, id, i));
                }
            });
            self.ability_mut(&ability).on_start = Some(begins);
        }
    }

    /// Enemy.OnInit 2B8CBCC-CC40.
    pub(crate) fn init_enemy_skills(&mut self, id: InstanceId) {
        for i in 0..self.enemy(id).skills.len() {
            self.init_enemy_skill(id, i);
            if self.enemy_skill(id, i).spec.mode.is_none() {
                self.attach_enemy_skill(id, i);
            }
        }
    }

    /// Those of an enemy that comes back (2B89110) begin anew without being attached again.
    pub(crate) fn reset_enemy_skills(&mut self, id: InstanceId) {
        for i in 0..self.enemy(id).skills.len() {
            self.init_enemy_skill(id, i);
        }
    }

    /// EnemySkill.Init 27ABB3C.
    fn init_enemy_skill(&mut self, id: InstanceId, i: usize) {
        let own = self.enemy_skill(id, i);
        let (trigger, spec) = (own.trigger.clone(), Arc::clone(&own.spec));
        if let Some(trigger) = trigger {
            // Its data came with the board of the row, not with that of the ability (27AB8BC).
            let ability = Targeting {
                board: Arc::clone(&spec.board),
                ..self.targeting(&own.ability)
            };
            self.reset_trigger(&trigger, &ability);
        }
        let period = Fp::from_float(spec.initial);
        let own = &mut self.enemy_mut(id).skills[i];
        own.used = 0;
        own.timer = PeriodicTimer {
            period,
            remaining: period,
        };
        self.register_enemy_skill(id, i, false);
    }

    fn each_skill_part(
        &mut self,
        id: InstanceId,
        i: usize,
        mut act: impl FnMut(&mut Self, &dyn EnemySkillBehaviour),
    ) {
        for own in &Arc::clone(&self.enemy_skill(id, i).spec).behaviours {
            act(self, own.as_ref());
        }
    }

    /// SetEnabledInternal 27AA540. Whether that changes what isEnabled says.
    fn enable_enemy_skill(&mut self, id: InstanceId, i: usize, on: bool) -> bool {
        let changes = self.is_skill_on(id, i) != on;
        if changes {
            self.enemy_mut(id).skills[i].on = on;
        }
        let own = self.enemy_skill(id, i);
        let (ability, on) = (own.ability.clone(), own.on);
        self.activate_ability(&ability, on && self.in_mode(id, i));
        changes
    }

    /// Attach 27ABCE0.
    fn attach_enemy_skill(&mut self, id: InstanceId, i: usize) {
        if self.enable_enemy_skill(id, i, true) {
            self.each_skill_part(id, i, |battle, own| own.attached(battle, id, i));
        }
        let ability = self.enemy_skill(id, i).ability.clone();
        self.attach_ability(&ability, id, self.unit(id).dummy);
    }

    /// Detach 27ABE3C.
    fn detach_enemy_skill(&mut self, id: InstanceId, i: usize) {
        let ability = self.enemy_skill(id, i).ability.clone();
        self.detach_ability(&ability);
        if self.enable_enemy_skill(id, i, false) {
            self.each_skill_part(id, i, |battle, own| own.detached(battle, id, i));
        }
    }
    /// The part of Enemy.OnFinish for all of them (2B8D1C4).
    pub(crate) fn detach_enemy_skills(&mut self, id: InstanceId) {
        for i in 0..self.enemy(id).skills.len() {
            self.detach_enemy_skill(id, i);
        }
    }

    /// Enemy.OnSwitchMode 2B882B0, after the abilities of both modes.
    pub(crate) fn switch_enemy_skills(&mut self, id: InstanceId, last: Option<usize>) {
        let next = self.unit(id).mode;
        for i in 0..self.enemy(id).skills.len() {
            let mode = self.enemy_skill(id, i).spec.mode;
            if mode == Some(next) {
                self.attach_enemy_skill(id, i);
            } else if mode.is_some() && mode == last {
                self.detach_enemy_skill(id, i);
            }
        }
    }

    /// Tick 27ADAFC of each that is on. Those that come during it wait for the next one (2B8D978).
    pub(crate) fn tick_enemy_skills(&mut self, id: InstanceId, dt: Fp) {
        for i in 0..self.enemy(id).skills.len() {
            if !self.is_skill_on(id, i) {
                continue;
            }
            // OnTick 27ADC64.
            if !self.ability(&self.enemy_skill(id, i).ability).cast.active {
                let slowed = dt * self.unit(id).get(Attribute::SlowDown);
                self.enemy_mut(id).skills[i].timer.update(slowed);
            }
            self.each_skill_part(id, i, |battle, own| own.tick(battle, id, i, dt));
        }
    }

    /// isEnabled 27AA42C.
    fn is_skill_on(&self, id: InstanceId, i: usize) -> bool {
        let own = self.enemy_skill(id, i);
        own.on && (!own.spec.asks_parents || self.below_active(id, i))
    }

    /// CheckAvailable 27AC698.
    pub(crate) fn enemy_skill_available(&self, id: InstanceId, i: usize) -> bool {
        let (own, unit) = (self.enemy_skill(id, i), self.unit(id));
        let held = || unit.has(Flag::Silenced) || unit.stunned();
        self.is_skill_on(id, i)
            && own.timer.ready()
            && self.ready(&own.ability)
            // isUsedUp 27AA978.
            && own.spec.limit.is_none_or(|limit| own.used < limit)
            && (own.spec.ignores_silence || !held())
            && !unit.has(Flag::SkillNotActivatable)
            && unit.sp.value() >= Fp::from(own.spec.cost)
    }

    /// CheckTrigger 27AC550. `alone` is what one without a trigger says.
    pub(crate) fn enemy_skill_triggers(
        &mut self,
        id: InstanceId,
        i: usize,
        alone: bool,
        force: bool,
    ) -> bool {
        self.enemy_skill_available(id, i)
            && match self.enemy_skill(id, i).trigger.clone() {
                Some(trigger) => self.search_trigger(&trigger, force),
                None => alone,
            }
    }

    /// One of `among` (2B9E934, 2B9FE58). A single one takes nothing from the stream.
    fn draw_skill(&mut self, id: InstanceId, among: &[usize]) -> (usize, AbilityRef) {
        let i = *self
            .random_imp()
            .uniform(among)
            .expect("a skill has triggered");
        (i, self.enemy_skill(id, i).ability.clone())
    }

    /// isValid of the wrapper of `kind` (2B9ED78, 2B9EDAC): whether the unit can use that attack at all; and whether
    /// its own ability for it is ready.
    fn main_ready(&self, id: InstanceId, kind: Channel) -> Option<AbilityRef> {
        let has = match kind {
            Channel::Attack => self.has_channel(id, kind),
            Channel::Combat => self.has_combat(id),
        };
        let main = self.raw_channel(id, kind).filter(|_| has)?;
        (self.unit(id).can_attack() && self.ready(&main)).then_some(main)
    }

    /// AttackWrapper.SearchTarget 2B9E378. The first skill that triggers settles the priority, and then the
    /// others of the same one can come instead, whether they are for an attack or not.
    pub(crate) fn pick_attack(&mut self, id: InstanceId) -> bool {
        let Some(main) = self.main_ready(id, Channel::Attack) else {
            return false;
        };
        let trigger = self.attack_trigger(id);
        let hits = trigger.is_some_and(|own| self.search_trigger(&own, false));
        let count = self.enemy(id).skills.len();
        let mut first = None;
        for i in 0..count {
            if self.enemy_skill(id, i).spec.ranged && self.enemy_skill_triggers(id, i, hits, false)
            {
                first = Some(i);
                break;
            }
        }
        let main_target = |battle: &Self| {
            let trigger = battle.attack_trigger(id)?;
            battle.trigger_target(&trigger)
        };
        let (ability, target, skill) = if let Some(first) = first {
            let priority = |battle: &Self, i| battle.enemy_skill(id, i).spec.priority;
            let level = priority(self, first);
            let mut among = vec![first];
            for i in 0..count {
                let equal = i != first && priority(self, i) == level;
                if equal && self.enemy_skill_triggers(id, i, hits, true) {
                    among.push(i);
                }
            }
            let (i, ability) = self.draw_skill(id, &among);
            let target = match self.enemy_skill(id, i).trigger.clone() {
                Some(own) => self.trigger_target(&own),
                None => main_target(self),
            };
            (ability, target, Some(i))
        } else if hits {
            (main, main_target(self), None)
        } else {
            self.enemy_mut(id).pick = None;
            return false;
        };
        let target = target.map(|target| ObjectPtr::new(self, target));
        self.enemy_mut(id).pick = Some(Pick {
            ability,
            target,
            skill,
        });
        true
    }

    /// CombatWrapper.PickCombatAbility 2B94E20. Its skills come one by one until one of a lower priority than that of the first one
    /// that triggers. Without any the enemy strikes, if it can.
    pub(crate) fn pick_combat(&mut self, id: InstanceId) -> Option<Pick> {
        let main = self.main_ready(id, Channel::Combat)?;
        let mut among = Vec::new();
        let mut level = None;
        for i in 0..self.enemy(id).skills.len() {
            let spec = &self.enemy_skill(id, i).spec;
            let (melee, priority) = (spec.melee, spec.priority);
            if level.is_some_and(|level| level != priority) {
                break;
            }
            if melee && self.enemy_skill_triggers(id, i, true, false) {
                among.push(i);
                level = Some(priority);
            }
        }
        let (ability, skill) = if !among.is_empty() {
            let (i, ability) = self.draw_skill(id, &among);
            (ability, Some(i))
        } else if self.unit(id).has(Flag::DisarmedCombat) {
            // combatable 2B7BB4C.
            return None;
        } else {
            (main, None)
        };
        Some(Pick {
            ability,
            target: None,
            skill,
        })
    }

    /// CombatWrapper.GetTarget 2B94D1C: its blocker, or the first that it blocks itself and can strike.
    pub(crate) fn opponent(&self, id: InstanceId) -> Option<InstanceId> {
        self.blocker(id).or_else(|| self.first_blockee(id))
    }
    /// TryGetCombatTargetBlockee 2B8E7B4.
    pub(crate) fn first_blockee(&self, id: InstanceId) -> Option<InstanceId> {
        if !self.can_block(id) {
            return None;
        }
        // TryGetCombatTarget 2BB2C68.
        let mut blocked = self.blocked_by(id).into_iter();
        blocked.find(|&own| self.alive(own) && !self.unit(own).invincible())
    }

    /// AttackWrapper.Cast 2B927B4 of what [`Self::pick_attack`] has found.
    pub(crate) fn cast_attack(&mut self, id: InstanceId, tells: bool) -> bool {
        self.enemy_mut(id).casted[0] = None;
        let Some(pick) = self.enemy_mut(id).pick.take() else {
            return false;
        };
        let target = pick.target.and_then(|target| target.lock(self));
        if target.is_none() && !self.allows_no_target(&pick.ability) {
            return false;
        }
        self.enemy_mut(id).casted[0] = Some(pick.ability.clone());
        // AttackState._AttackFinishCallback 2B92E58.
        let owner = ObjectPtr::new(self, id);
        let done: Finished = Arc::new(move |battle, ability, reason, _| {
            if let Some(id) = owner.lock(battle) {
                battle.after_enemy_attack(id, Channel::Attack, ability, reason);
            }
        });
        self.cast_pick(
            id,
            Channel::Attack,
            &pick,
            target,
            tells.then_some(done),
            true,
        )
    }

    /// NextCombatOrExit 2B94F0C: without anybody to strike, or if the cast does not begin, the enemy leaves as
    /// soon as the time after its last strike is over.
    pub(crate) fn next_combat(&mut self, id: InstanceId, pick: &Pick, first: bool) {
        if let Some(target) = self.opponent(id) {
            self.enemy_mut(id).casted[1] = Some(pick.ability.clone());
            self.enemy_mut(id).combat_interrupted = false;
            if self.cast_combat(id, pick, Some(target), first) {
                return;
            }
        }
        if self.fixed_play_time() >= self.unit(id).escape {
            self.request_state(id, StateMachine::DEFAULT);
        }
    }

    fn cast_combat(
        &mut self,
        id: InstanceId,
        pick: &Pick,
        target: Option<InstanceId>,
        first: bool,
    ) -> bool {
        // CombatFinishCallback 2B9F4D8.
        let owner = ObjectPtr::new(self, id);
        let done: Finished = Arc::new(move |battle, ability, reason, _| {
            let Some(id) = owner.lock(battle) else {
                return;
            };
            if reason == FinishReason::Interrupted
                && battle.unit(id).has(Flag::DisarmedCombat)
                && battle.enemy(id).combat_interrupted
            {
                battle.enemy_mut(id).combat_interrupted = false;
                battle.play_state_clip(id, "Idle", false);
            }
            let escape = battle.fixed_play_time() + battle.escape_time(ability);
            battle.unit_mut(id).escape = escape;
            battle.after_enemy_attack(id, Channel::Combat, ability, reason);
            if reason == FinishReason::Interrupted {
                return;
            }
            if let Some(pick) = battle.pick_combat(id) {
                battle.next_combat(id, &pick, false);
            }
        });
        self.cast_pick(id, Channel::Combat, pick, target, Some(done), first)
    }

    /// Enemy.lastAttackOrCombatAbility 2B7D118 selects by current blocking, not the FSM state.
    pub(crate) fn last_attack_or_combat(&self, id: InstanceId) -> Option<&AbilityRef> {
        self.enemy(id).last_abilities[usize::from(self.in_combat(id))].as_ref()
    }

    /// What both wrappers do with a pick (2B9291C, 2B9F6EC).
    fn cast_pick(
        &mut self,
        id: InstanceId,
        kind: Channel,
        pick: &Pick,
        target: Option<InstanceId>,
        done: Option<Finished>,
        first: bool,
    ) -> bool {
        let ability = &pick.ability;
        let owner = ObjectPtr::new(self, id);
        // _OnCastFinish 2B9EA1C, 2BA004C.
        self.ability_mut(ability).on_finish =
            Some(Arc::new(move |battle, ability, reason, reset| {
                let main = owner
                    .lock(battle)
                    .and_then(|id| battle.raw_channel(id, kind));
                if let Some(main) = main.filter(|main| main != ability) {
                    battle.end_cooldown(&main, reason, reset);
                }
                battle.ability_mut(ability).on_finish = None;
            }));
        // Enemy.OnBeforeAttack 2B8DCB0, which nothing can veto.
        for hook in self.unit(id).attack_hooks.talents.clone() {
            hook.before(self, id, kind, ability);
        }
        self.raise(
            crate::engine::BuffEvent::BeforeAttack,
            id,
            Default::default(),
        );
        let main = self.raw_channel(id, kind);
        let begun = match pick.skill {
            Some(i) => self.cast_enemy_skill(id, i, target, main.clone(), done, first),
            None => self.cast_on(ability, target, done, first),
        };
        if !begun {
            self.ability_mut(ability).on_finish = None;
            return false;
        }
        if owner.lock(self).is_some() {
            // 2B92A70 / 2B9F8C4: after CastToTarget succeeds, even when not assigned to the state.
            self.enemy_mut(id).last_abilities[kind as usize] = Some(ability.clone());
            self.record(Event::Cast {
                uid: self.instance_uid(id),
                target: target.map_or(0, |target| self.instance_uid(target)),
                cooldown: self.ability(ability).cooldown.remaining.raw_value(),
            });
        }
        if let Some(main) = main.filter(|main| main != ability) {
            self.reset_cooldown(&main, true);
        }
        true
    }

    /// Enemy.OnAfterAttack 2B8DE60.
    fn after_enemy_attack(
        &mut self,
        id: InstanceId,
        kind: Channel,
        ability: &AbilityRef,
        reason: FinishReason,
    ) {
        for hook in self.unit(id).attack_hooks.talents.clone() {
            hook.after(self, id, kind, ability, reason);
        }
        self.notify_ability(ability, crate::engine::BuffEvent::AfterAttack);
    }

    /// EnemySkill.CastToTarget 27ABF78.
    fn cast_enemy_skill(
        &mut self,
        id: InstanceId,
        i: usize,
        target: Option<InstanceId>,
        main: Option<AbilityRef>,
        done: Option<Finished>,
        first: bool,
    ) -> bool {
        let own = &mut self.enemy_mut(id).skills[i];
        (own.done, own.main) = (done, main);
        let (ability, spec) = (own.ability.clone(), Arc::clone(&own.spec));
        let owner = ObjectPtr::new(self, id);
        let finish: Finished = Arc::new(move |battle, ability, reason, reset| {
            if let Some(id) = owner.lock(battle) {
                battle.end_enemy_skill(id, i, ability, reason, reset);
            }
        });
        // TryReduceSp 27AC1A4.
        let begun = self.enemy_skill(id, i).on
            && self.below_active(id, i)
            && (spec.cost < 1 || self.change_own_sp(id, -Fp::from(spec.cost), false))
            && self.cast_on(&ability, target, Some(finish), first);
        if owner.lock(self).is_none() {
            return begun;
        }
        let own = &mut self.enemy_mut(id).skills[i];
        if !begun {
            (own.done, own.main) = (None, None);
            return false;
        }
        own.timer.restart();
        if let Some(period) = spec.class.next_cooldown(own) {
            let period = Fp::from_float(period);
            own.timer = PeriodicTimer {
                period,
                remaining: period,
            };
        }
        own.used += 1;
        self.register_enemy_skill(id, i, true);
        true
    }

    /// _OnCastFinish 27ADF10. What the callback has begun loses its own callback here, as it does there.
    fn end_enemy_skill(
        &mut self,
        id: InstanceId,
        i: usize,
        ability: &AbilityRef,
        reason: FinishReason,
        reset: bool,
    ) {
        let own = &mut self.enemy_mut(id).skills[i];
        own.timer.restart();
        let (main, done, spec) = (own.main.take(), own.done.clone(), Arc::clone(&own.spec));
        if let Some(main) = main.filter(|_| spec.resets_main) {
            self.reset_cooldown(&main, spec.waits_first);
        }
        if let Some(done) = done {
            done(self, ability, reason, reset);
            self.enemy_mut(id).skills[i].done = None;
        }
        self.register_enemy_skill(id, i, false);
        self.each_skill_part(id, i, |battle, own| own.cast_finish(battle, id, i, reason));
    }

    /// _UpdateRegisterAsModifier 27AB024: an enemy gets no SP while one of its skills is cast (27AB340).
    fn register_enemy_skill(&mut self, id: InstanceId, i: usize, on: bool) {
        let immune = self.enemy_skill(id, i).spec.immune_stun;
        let masks = Masks {
            flags: Flag::SpRecoverStopped.bit(),
            immunes: if immune { Flag::Stunned.bit() } else { 0 },
            ..Masks::default()
        };
        self.give_masks(id, Provider::EnemySkill(i), &masks, on);
    }

    /// Enemy.TriggerEnemySkill 2B7FA98: the skill `i` at once in the state that it is for, else as the enemy enters
    /// its attack, which has only been asked for then. `assign` is whether the combat waits for its end.
    pub(crate) fn trigger_enemy_skill(
        &mut self,
        id: InstanceId,
        i: usize,
        target: Option<InstanceId>,
        assign: bool,
    ) -> bool {
        let own = self.enemy_skill(id, i);
        let (ability, ranged, melee) = (own.ability.clone(), own.spec.ranged, own.spec.melee);
        let pick = Pick {
            ability,
            target: target.map(|target| ObjectPtr::new(self, target)),
            skill: Some(i),
        };
        let state = self.unit(id).machine.current();
        if ranged && state == EnemyState::Attack as i32 {
            self.enemy_mut(id).pick = Some(pick);
            return self.cast_attack(id, false);
        }
        if melee && state == EnemyState::Combat as i32 {
            if assign {
                self.enemy_mut(id).casted[1] = Some(pick.ability.clone());
            }
            return self.cast_combat(id, &pick, target, false);
        }
        let next = EnemyState::Attack as i32;
        if !ranged || state <= StateMachine::STOPPED || !self.lets_out(id, state, next) {
            return false;
        }
        self.enemy_mut(id).pick = Some(pick);
        self.request_state(id, next);
        true
    }
}
