//! BasicSkill: the attempt, state, cast and effect have separate lifetimes.
use super::BattleController;
use crate::engine::{
    Arg, BattleEvent, BlackboardValue, BuffEvent, Flag, Fp, InstanceId, Listener, Modifier,
    ObjectPtr, Routine, Step, UnitEvent,
    ability::{AttackHook, Channel},
    wait_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityBuff, AbilityRef, Character, FinishReason, Finished, Recovery, Skill, SkillEvent,
    StateMachine,
};
use crate::stage::SkillType;
use std::sync::Arc;

struct SkillHook;
impl AttackHook for SkillHook {
    fn before(&self, b: &mut BattleController, id: InstanceId, c: Channel, a: &AbilityRef) -> bool {
        b.skill(id).class.clone().before(b, id, c, a)
    }
    fn after(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        channel: Channel,
        a: &AbilityRef,
        r: FinishReason,
    ) {
        b.skill_event(id, SkillEvent::AfterAttack);
        b.skill(id).class.clone().after(b, id, channel, a, r);
    }
}

impl BattleController {
    pub(crate) fn has_skill(&self, id: InstanceId) -> bool {
        !self.is_enemy(id) && self.character(id).skill.is_some()
    }
    pub(crate) fn skill(&self, id: InstanceId) -> &Skill {
        self.character(id).skill.as_ref().expect("selected skill")
    }
    pub(crate) fn skill_mut(&mut self, id: InstanceId) -> &mut Skill {
        self.character_mut(id)
            .skill
            .as_mut()
            .expect("selected skill")
    }
    pub(crate) fn main_skill(&self, id: InstanceId) -> AbilityRef {
        self.skill(id).ability(self.unit(id))
    }
    pub(crate) fn skill_trigger(&self, id: InstanceId) -> Option<crate::engine::TriggerRef> {
        self.skill(id)
            .trigger
            .map(|t| self.unit(id).triggers[t.0].clone())
    }
    pub(crate) fn skill_event(&mut self, id: InstanceId, event: SkillEvent) {
        let owner = ObjectPtr::new(self, id);
        for i in 0..self.skill(id).behaviours.len() {
            self.skill(id).behaviours[i]
                .0
                .clone()
                .event(self, id, i, event);
            if owner.lock(self).is_none() {
                break;
            }
        }
    }
    // NextAttackOrCombatSkill.AssignData 2A6ED40; CastSkill.OnInit 2A625A0.
    pub(super) fn reset_skill_trigger(&mut self, id: InstanceId, assigning: bool) {
        if self.has_skill(id) && self.skill(id).class.next_attack() == assigning {
            if let Some(t) = self.skill_trigger(id) {
                self.reset_trigger(&t, &self.targeting(&self.main_skill(id)));
            }
        }
    }
    pub(crate) fn init_skill_ability(&mut self, id: InstanceId) {
        if !self.has_skill(id) {
            return;
        }
        self.unit_mut(id).attack_hooks.skill = Some(Arc::new(SkillHook));
        self.skill_event(id, SkillEvent::Init);
        let a = self.main_skill(id);
        let owner = ObjectPtr::new(self, id);
        self.ability_mut(&a).on_start = Some(Arc::new(move |b, a| {
            if let Some(id) = owner
                .lock(b)
                .filter(|&id| b.has_skill(id) && b.main_skill(id) == *a)
            {
                b.skill_start(id);
            }
        }));
        self.ability_mut(&a).on_finish = Some(Arc::new(move |b, a, reason, reset| {
            if let Some(id) = owner
                .lock(b)
                .filter(|&id| b.has_skill(id) && b.main_skill(id) == *a)
            {
                b.skill(id)
                    .class
                    .clone()
                    .cast_finish(b, id, a, reason, reset);
            }
        }));
        let fields = self.skill(id).fields.clone();
        if let Some(v) = &fields.begin_validator {
            self.set_validator(&a, v);
        }
        self.skill_event(id, SkillEvent::Assign);
        if let Some(v) = &fields.validator {
            self.set_validator(&a, v);
        }
        self.skill_event(id, SkillEvent::Postprocess);
        self.reset_skill_trigger(id, false);
        // 2A62618 / 2A6FBDC: a display selector builds its boxes even on a card preview.
        if let Some(r) = self.skill(id).display {
            let range = self.unit(id).ranges[r.0].clone();
            let t = self.targeting(&a);
            self.reset_range(&range, &t.range, &t.board);
        }
        self.skill_mut(id).state.count = 0;
        self.skill(id).class.clone().init(self, id);
        self.skill_event(id, SkillEvent::OnInit);
    }
    pub(crate) fn attach_main_skill(&mut self, id: InstanceId) {
        let a = self.main_skill(id);
        self.attach_ability(&a, id, self.unit(id).dummy);
    }
    pub(crate) fn skill_born(&mut self, id: InstanceId) {
        if !self.has_skill(id) {
            return;
        }
        if self.used_up(id) {
            self.register_sp_stop(id, true);
        }
        for key in self.skill(id).extra.clone() {
            let a = self.unit(id).parts[key.0].clone();
            self.attach_ability(&a, id, false);
        }
        self.skill_event(id, SkillEvent::Born);
        self.skill(id).class.clone().born(self, id);
    }
    pub(crate) fn skill_located(&mut self, id: InstanceId) {
        if self.has_skill(id) {
            self.skill(id).class.clone().locate(self, id);
        }
    }
    pub(crate) fn used_up(&self, id: InstanceId) -> bool {
        let s = self.skill(id);
        let count = if s.fields.global {
            self.skill_count(id)
        } else {
            s.state.count
        };
        s.state.maximum >= 0 && count >= s.state.maximum
    }
    fn register_sp_stop(&mut self, id: InstanceId, on: bool) {
        if self.skill(id).config.recovers_during_effect {
            self.give_flags(id, crate::entity::Provider::Skill, &[], on);
        } else {
            self.stop_sp(id, on);
        }
    }
    pub(crate) fn update_recovery(&mut self, id: InstanceId) {
        if self.skill(id).class.stop_for_stock(self, id) {
            self.register_sp_stop(id, true);
            return;
        }
        if !self.skill(id).config.recovers_during_effect && !self.used_up(id) {
            self.register_sp_stop(id, self.skill_affecting(id));
        }
    }
    pub(crate) fn update_sp_data(&mut self, id: InstanceId, config: Recovery, only_cost: bool) {
        self.skill_mut(id).config = config;
        let unit = self.unit_mut(id);
        let period = if unit.has(Flag::SpRecoverStopped) {
            Fp::from(0)
        } else {
            unit.sp_period()
        };
        unit.sp.update(config, only_cost, period);
    }
    /// BasicSkill.ReduceSp 2A52138; the minimum affects the gate, not the debit.
    pub(crate) fn pay(&mut self, id: InstanceId) -> bool {
        let s = self.skill(id);
        let cost = s.config.cost;
        if cost == 0 || s.fields.free || s.state.free {
            return true;
        }
        self.change_own_sp(id, -Fp::from(cost), false)
    }
    pub(crate) fn change_own_sp(&mut self, id: InstanceId, change: Fp, force: bool) -> bool {
        let own = ObjectPtr::new(self, id);
        let mut modifier = Modifier::sp(change, Some(own), own);
        if force && change > Fp::from(0) {
            modifier.flags |= 4;
        }
        self.apply_modifier(id, &mut modifier, force)
    }
    pub(crate) fn clear_sp(&mut self, id: InstanceId, force: bool) {
        self.change_own_sp(id, -self.unit(id).sp.value(), force);
        self.unit_mut(id).sp.restart();
    }
    pub(crate) fn enough(&self, id: InstanceId) -> bool {
        let s = self.skill(id);
        if s.fields.skip_sp && self.character(id).state() == Character::SKILL {
            return true;
        }
        let cost = if s.state.minimum >= 0 {
            s.state.minimum
        } else if s.fields.free || s.state.free {
            0
        } else {
            s.config.cost
        };
        Fp::from(cost).at_most(self.unit(id).sp.value())
    }
    fn has_irresistible_status(&self, id: InstanceId) -> bool {
        let buffs = &self.unit(id).buffs;
        buffs.listed().any(|uid| {
            buffs.is_enabled(uid)
                && !buffs.resistable(uid)
                && [Flag::Stunned, Flag::Frozen, Flag::Doze, Flag::Levitate]
                    .iter()
                    .any(|&f| buffs.masks(uid).has(f))
        })
    }
    /// 2B6BB90. The abnormal-state check only removes resistable effects once a next attack has a target.
    pub(crate) fn ensure_abnormal_skill(&mut self, id: InstanceId) {
        let u = self.unit(id);
        if !u.has(Flag::SkillActivableInAbnormal)
            || u.has(Flag::ForceDisarmed)
            || !self.has_skill(id)
            || !self.skill(id).class.next_attack()
            || !self.skill_available(id)
            || self.has_irresistible_status(id)
        {
            return;
        }
        // 2B6BD28/DA4: neither an override nor a disabled combat slot adds a readiness gate.
        let ready = |kind| self.channel(id, kind).is_some_and(|a| self.ready(&a));
        if self.has_channel(id, Channel::Attack) && !ready(Channel::Attack)
            || self.has_combat(id) && !ready(Channel::Combat)
        {
            return;
        }
        // 2B6BE80/2B6BF2C: neither search bypasses its trigger's interval.
        let found = match self.skill_trigger(id) {
            Some(t) => self.search_trigger(&t, false),
            None => {
                self.attack_trigger(id)
                    .is_some_and(|t| self.search_trigger(&t, false))
                    || self.combat_target(id).is_some()
            }
        };
        if found {
            self.remove_resistable_buffs(id);
        }
    }
    pub(crate) fn skill_owner_ready(&self, id: InstanceId) -> bool {
        let u = self.unit(id);
        u.machine.current() != Character::DYING
            && !u.has(Flag::SkillNotActivatable)
            && !u.has(Flag::Silenced)
            && (self.skill(id).fields.abnormal
                || u.has(Flag::SkillActivableInAbnormal)
                || u.can_use_ability() && !u.has(Flag::Levitate))
    }
    pub(crate) fn skill_faces_down(&self, id: InstanceId) -> bool {
        crate::entity::parse_direction(self.unit(id).face_to, 0.) == 2
    }
    pub(crate) fn basic_available(&mut self, id: InstanceId) -> bool {
        if self.skill(id).kind == SkillType::Passive
            || self.skill(id).fields.requires_token && !self.token_or_host_valid(id)
            || !self.enough(id)
            || !self.skill_owner_ready(id)
        {
            return false;
        }
        let fields = self.skill(id).fields.clone();
        fields
            .validator
            .as_ref()
            .is_none_or(|v| self.validator_takes(v, &self.main_skill(id), id, false))
    }
    pub(crate) fn cast_available(&mut self, id: InstanceId) -> bool {
        !self.used_up(id) && self.ready(&self.main_skill(id)) && self.basic_available(id)
    }
    pub(crate) fn skill_available(&mut self, id: InstanceId) -> bool {
        self.has_skill(id) && self.skill(id).class.clone().available(self, id)
    }
    pub(crate) fn progress_action(
        &mut self,
        id: InstanceId,
        action: crate::entity::ProgressAction,
    ) -> bool {
        for i in 0..self.skill(id).behaviours.len() {
            if let Some(result) = self.skill(id).behaviours[i]
                .0
                .clone()
                .progress(self, id, i, action)
            {
                return result;
            }
        }
        false
    }
    pub(crate) fn skill_affecting(&self, id: InstanceId) -> bool {
        let s = self.skill(id);
        s.state
            .locked_progress
            .map_or_else(|| s.class.affecting(self, id), |v| v.above(Fp::from(0)))
    }
    pub(crate) fn skill_progress(&self, id: InstanceId) -> Fp {
        let s = self.skill(id);
        if let Some(v) = s
            .state
            .locked_progress
            .or_else(|| s.class.progress(self, id))
        {
            return v;
        }
        if s.fields.progress_sp && self.unit(id).sp.max > 0 {
            return self.unit(id).sp.value() / Fp::from(self.unit(id).sp.max);
        }
        Fp::from(1) - self.ability(&self.main_skill(id)).cooldown.progress()
    }
    pub(crate) fn force_overload(&mut self, id: InstanceId) -> bool {
        if !self.has_skill(id) {
            return false;
        }
        let s = self.skill(id);
        if !s.fields.overload
            || s.state.overloaded
            || !self.skill_affecting(id)
            || s.state.locked_progress.is_some()
            || s.fields.progress_sp
        {
            return false;
        }
        let half = Fp::from_float(0.5);
        if !self.skill_progress(id).at_most(half) {
            let a = self.main_skill(id);
            let timer = &mut self.ability_mut(&a).cooldown;
            timer.remaining = timer.period * half;
        }
        true
    }
    /// 2A52CC4: recovery precedes deferred end, silence and overload, never folded into end.
    pub(crate) fn tick_skill(&mut self, id: InstanceId, dt: Fp) {
        if !self.has_skill(id) {
            return;
        }
        let owner = ObjectPtr::new(self, id);
        self.update_recovery(id);
        if self.skill(id).state.waiting_end && !self.skill_affecting(id) {
            self.skill_end(id);
        }
        if self.skill(id).fields.silenced
            && self.skill_affecting(id)
            && self.unit(id).has(Flag::Silenced)
        {
            self.stop_skill(id);
        }
        if self.skill(id).fields.overload
            && !self.skill(id).state.overloaded
            && self.skill_affecting(id)
        {
            let half = Fp::from_float(0.5);
            let remaining = self.skill_progress(id);
            if remaining <= half && (remaining / half).above(Fp::from(0)) {
                self.skill_mut(id).state.overloaded = true;
                self.on_overload(&self.main_skill(id));
            }
        }
        if owner.lock(self).is_none() {
            return;
        }
        self.skill(id).class.clone().tick(self, id, dt);
        if owner.lock(self).is_some() {
            self.skill_event(id, SkillEvent::Tick(dt));
        }
    }
    pub(crate) fn skill_cast_check(&mut self, id: InstanceId) -> bool {
        self.alive(id) && self.skill_available(id) && self.skill_trigger_allows(id)
    }
    pub(crate) fn skill_trigger_allows(&mut self, id: InstanceId) -> bool {
        if self
            .skill_trigger(id)
            .is_some_and(|t| !self.search_trigger(&t, false))
        {
            return false;
        }
        self.skill(id).class.can_cast_check(self, id)
    }
    pub(crate) fn automatic_skill(&mut self, id: InstanceId) -> bool {
        self.skill_cast_check(id) && self.skill(id).class.clone().use_skill(self, id)
    }
    pub(crate) fn use_auto_skill_to_target(
        &mut self,
        id: InstanceId,
        target: Option<InstanceId>,
    ) -> bool {
        if !self.skill_available(id)
            || self.skill(id).kind != SkillType::Auto
            || self.skill(id).state.pending.is_some()
            || target.is_none() && !self.allows_no_target(&self.main_skill(id))
        {
            return false;
        }
        self.skill_mut(id).state.pending = Some(target.map(|t| ObjectPtr::new(self, t)));
        let ok = self.skill(id).class.clone().use_skill(self, id);
        if !ok {
            self.skill_mut(id).state.pending = None;
        }
        ok
    }
    pub(super) fn use_skill(&mut self, id: InstanceId) -> bool {
        self.has_skill(id) && !self.skill(id).fields.hidden && self.op_trig_skill(id, false, false)
    }
    pub(crate) fn op_trig_skill(&mut self, id: InstanceId, remote: bool, retrigger: bool) -> bool {
        if !self.alive(id) || !self.has_skill(id) {
            return false;
        }
        let s = self.skill(id);
        if !remote && s.fields.remote {
            return false;
        }
        if retrigger {
            return s.class.clone().retrigger(self, id);
        }
        let available = self.skill_available(id);
        let s = self.skill(id);
        let suspend = s.state.chanting()
            && s.behaviours
                .iter()
                .filter_map(|(c, _)| c.chant())
                .any(|c| c.suspend[usize::from(s.state.chant[1].is_some())]);
        if !(available && s.kind == SkillType::Manual || s.class.discardable(self, id) || suspend) {
            return false;
        }
        if !s.class.can_trigger(self, id, remote)
            || !remote && (s.state.chanting() && !suspend || !s.class.clickable(self, id))
        {
            return false;
        }
        s.class.clone().use_skill(self, id)
    }
    /// CastSkill.UseSkill 2A63028: success here can mean a state request only.
    pub(crate) fn begin_skill(&mut self, id: InstanceId) -> bool {
        let s = self.skill(id);
        if self.character(id).state() == Character::BORN && !s.fields.during_born {
            return false;
        }
        if !s.fields.switch {
            return self.cast_skill(id, false);
        }
        if s.state.chanting() {
            self.request_state(id, StateMachine::DEFAULT);
            return true;
        }
        if self.unit(id).has(Flag::SkillActivableInAbnormal) && !self.has_irresistible_status(id) {
            self.remove_resistable_buffs(id);
        }
        self.request_state(id, Character::SKILL);
        self.emit(UnitEvent::SkillUsed, id, Arg::Nothing);
        true
    }
    pub(crate) fn start_skill(&mut self, id: InstanceId) {
        if !self.has_skill(id) {
            self.request_state(id, StateMachine::DEFAULT);
            return;
        }
        self.skill_mut(id).state.escape = None;
        let s = self.skill(id);
        if s.state.wait.is_some() {
            return;
        }
        let a = self.main_skill(id);
        let chant = s
            .behaviours
            .iter()
            .enumerate()
            .find_map(|(i, (c, _))| c.chant().map(|_| (i, c.clone())));
        let key = s.class.begin_key(self, id);
        let fields = s.fields.clone();
        let valid = fields
            .begin_validator
            .as_ref()
            .is_none_or(|v| self.validator_takes(v, &a, id, false));
        let stop = fields.force_front;
        let check = fields.precheck;
        if valid
            && (key.is_some() || chant.is_some())
            && self.skill_available(id)
            && (!check
                || self
                    .skill_trigger(id)
                    .is_none_or(|t| self.search_trigger(&t, false)))
        {
            if stop {
                self.face_front(id, true);
            }
            self.skill(id).class.clone().before_begin(self, id);
            self.skill_event(id, SkillEvent::BeforeAnimation);
            if self.skill(id).fields.early_voice {
                self.emit(BattleEvent::SkillBeginVoice, id, Arg::Nothing);
            }
            let mut steps = if let Some((_, part)) = &chant {
                let steps = part.chant().unwrap().sequence(self, id);
                if steps.is_empty() {
                    return;
                }
                self.skill_event(id, SkillEvent::ChantStart);
                steps
            } else if let Some((k, (time, speed))) =
                key.and_then(|k| self.clip_time(id, &k).map(|t| (k, t)))
            {
                vec![(0, Some(k), speed, Fp::from_float(time))]
            } else {
                vec![(0, None, 1., Fp::from(0))]
            }
            .into_iter();
            let owner = ObjectPtr::new(self, id);
            let routine = Routine::new(move |b| {
                if let Some((stage, clip, speed, time)) = steps.next() {
                    if let Some((i, part)) = &chant {
                        return Step::Child(part.chant().unwrap().wait_stage(
                            b,
                            id,
                            *i,
                            (stage, clip, speed, time),
                        ));
                    }
                    if let Some(k) = clip {
                        b.play_ability_clip(&a, &k, speed);
                    }
                    return Step::Child(wait_for_fixed_seconds_fp(time));
                }
                if let Some(id) = owner
                    .lock(b)
                    .filter(|&id| b.has_skill(id) && b.character(id).state() == Character::SKILL)
                {
                    b.skill_mut(id).state.wait = None;
                    if chant.is_some() {
                        b.skill_event(id, SkillEvent::ChantFinish);
                    }
                    b.continue_skill(id);
                }
                Step::Done
            });
            let token = self.start_battle_coroutine(None, routine);
            self.skill_mut(id).state.wait = Some(token);
        } else {
            self.continue_skill(id);
        }
    }
    fn continue_skill(&mut self, id: InstanceId) {
        self.skill(id).class.clone().entered(self, id);
        let a = self.main_skill(id);
        if self.skill(id).fields.like_attack {
            self.emit(BattleEvent::CharacterAtkOrCbt, id, Arg::Nothing);
            for hook in self.unit(id).attack_hooks.talents.clone() {
                if !hook.before(self, id, Channel::Attack, &a) {
                    self.request_state(id, StateMachine::DEFAULT);
                    return;
                }
            }
        }
        let escape = if self.skill(id).fields.escape {
            self.escape_time(&a)
        } else {
            Fp::from(0)
        };
        self.skill_mut(id).state.escape = Some(escape);
        if !self.cast_skill(id, true) {
            self.after_skill(id, &a, FinishReason::Interrupted);
            self.request_state(id, StateMachine::DEFAULT);
        } else if self.ability(&a).cast.active {
            self.reset_cooldown(&a, true);
        }
    }
    fn after_skill(&mut self, id: InstanceId, a: &AbilityRef, r: FinishReason) {
        if self.skill(id).fields.like_attack {
            for hook in self.unit(id).attack_hooks.talents.clone() {
                hook.after(self, id, Channel::Attack, a, r);
            }
        }
    }
    pub(crate) fn skill_once(&self, id: InstanceId, state: bool) -> Option<Finished> {
        if !state {
            return None;
        }
        let owner = ObjectPtr::new(self, id);
        let escape = self.skill(id).state.escape.unwrap_or_default();
        Some(Arc::new(move |b, a, r, _| {
            let Some(id) = owner.lock(b) else { return };
            b.after_skill(id, a, r);
            if b.character(id).state() != Character::SKILL {
                return;
            }
            if escape.above(Fp::from(0)) {
                b.skill_mut(id).state.escape = Some(escape);
            } else {
                b.request_state(id, StateMachine::DEFAULT);
            }
        }))
    }
    pub(crate) fn tick_skill_state(&mut self, id: InstanceId, dt: Fp) {
        let a = self.main_skill(id);
        if !self.unit(id).can_use_ability() && !self.skill(id).class.protected(self, id) {
            self.skill_mut(id).state.pending = None;
            self.skill_event(id, SkillEvent::Failed);
            self.request_state(id, StateMachine::DEFAULT);
            return;
        }
        if let Some(left) = self
            .skill(id)
            .state
            .escape
            .filter(|t| !self.ability(&a).cast.active && t.above(Fp::from(0)))
        {
            self.skill_mut(id).state.escape = Some(left - dt);
            if (left - dt).at_most(Fp::from(0)) {
                self.request_state(id, StateMachine::DEFAULT);
            }
        }
    }
    pub(crate) fn cast_skill(&mut self, id: InstanceId, state: bool) -> bool {
        if !self.skill_available(id) {
            return false;
        }
        if !self.skill(id).class.clone().do_cast(self, id, state) {
            self.skill_event(id, SkillEvent::Failed);
            return false;
        }
        self.cast_succeeds(id);
        true
    }
    /// 2A62980. An explicit empty/stale request never falls back to the trigger's target.
    pub(crate) fn cast_main(
        &mut self,
        id: InstanceId,
        state: bool,
        cost_flags: Option<&dyn Fn(i32) -> u32>,
    ) -> bool {
        if !self.alive(id) || !self.enough(id) {
            return false;
        }
        let request = self.skill_mut(id).state.pending.take();
        let a = self.main_skill(id);
        let trigger = self.skill_trigger(id);
        if let Some(t) = trigger
            .as_ref()
            .filter(|_| self.skill(id).fields.force_search)
        {
            self.search_trigger(t, true);
        }
        let target = if let Some(ptr) = request {
            let found = ptr.and_then(|p| p.lock(self));
            if found.is_none() && !self.allows_no_target(&a) {
                return false;
            }
            found
        } else if let Some(t) = trigger {
            let found = self.trigger_target(&t);
            let fields = &self.skill(id).fields;
            if found.is_none() && (fields.precheck || !fields.no_target) {
                return false;
            }
            found
        } else {
            None
        };
        if let Some(flags) = cost_flags {
            if !self.pay(id) {
                return false;
            }
            // 2A658DC: a cost of nothing is paid as well.
            let cost = self
                .skill(id)
                .state
                .required_cost
                .expect("initialized cost skill");
            self.modify_cost_with(Some(id), cost.wrapping_neg(), flags(cost));
        }
        let once = self.skill_once(id, state);
        let cast = if let Some(target) = target {
            self.cast_on(&a, Some(target), once, false)
        } else {
            self.cast_direct(&a, once, false)
        };
        if cast && cost_flags.is_none() {
            self.pay(id);
        }
        cast
    }
    pub(crate) fn skill_start(&mut self, id: InstanceId) {
        let s = &mut self.skill_mut(id).state;
        s.waiting_end = false;
        s.overloaded = false;
        s.reported = false;
        if self.unit(id).has(Flag::SkillActivableInAbnormal) {
            self.remove_resistable_buffs(id);
        }
        self.notify_ability(&self.main_skill(id), BuffEvent::SkillStart);
        self.emit(UnitEvent::SkillStart, id, Arg::Nothing);
        self.skill_event(id, SkillEvent::Start);
        if self.skill(id).fields.early_end {
            let owner = ObjectPtr::new(self, id);
            let l: Listener = Arc::new(move |b, _| {
                // 2A59214-2A59260: only this way of telling it is remembered.
                let Some(id) = owner.lock(b) else { return };
                if !std::mem::replace(&mut b.skill_mut(id).state.reported, true) {
                    b.notify_skill_end(id);
                }
            });
            self.unit_mut(id)
                .events
                .listen(UnitEvent::AttackFinished, true, &l);
            self.skill_mut(id).state.early = Some(l);
        }
    }
    pub(crate) fn cast_succeeds(&mut self, id: InstanceId) {
        if !self.skill(id).config.recovers_during_effect {
            self.register_sp_stop(id, true);
        }
        self.skill_mut(id).state.count += 1;
        self.count_skill(id);
        if self.used_up(id) {
            self.register_sp_stop(id, true);
            self.unit_mut(id).sp.retime(Fp::from(0));
        }
        self.skill_event(id, SkillEvent::Succeed);
        self.notify_ability(&self.main_skill(id), BuffEvent::SkillCastSucceed);
        self.emit(BattleEvent::SkillCastSucceed, id, Arg::Nothing);
    }
    pub(crate) fn skill_cast_end(&mut self, id: InstanceId, a: &AbilityRef, r: FinishReason) {
        if self.skill_affecting(id) {
            self.skill_mut(id).state.waiting_end = true;
        } else {
            self.skill_end(id);
        }
        let s = self.skill(id);
        let refund = s.fields.refund
            && r == FinishReason::TargetDead
            && self.at_precast(a)
            && (!s.class.next_attack()
                || self.has_replacement(id, crate::entity::Registrant::Skill));
        let reset = s.fields.reset;
        if refund {
            self.refund_skill(id);
        }
        if reset {
            self.reset_cooldown(a, false);
        }
    }
    pub(super) fn refund_skill(&mut self, id: InstanceId) {
        let cost = self.skill(id).config.cost;
        if cost != 0 {
            self.change_own_sp(id, Fp::from(cost), true);
        }
    }
    fn notify_skill_end(&mut self, id: InstanceId) {
        self.notify_ability(&self.main_skill(id), BuffEvent::SkillFinish);
        self.emit(UnitEvent::SkillEnd, id, Arg::Nothing);
    }
    pub(crate) fn skill_end(&mut self, id: InstanceId) {
        let s = &mut self.skill_mut(id).state;
        s.waiting_end = false;
        s.overloaded = false;
        if let Some(l) = s.early.take() {
            self.unit_mut(id)
                .events
                .forget(UnitEvent::AttackFinished, &l);
        }
        if !self.skill(id).state.reported {
            self.notify_skill_end(id);
        }
        self.skill_event(id, SkillEvent::End);
        self.skill(id).class.clone().ended(self, id);
    }
    pub(crate) fn finish_skill(&mut self, id: InstanceId) {
        if !self.has_skill(id) {
            return;
        }
        self.stop_skill(id);
        self.skill(id).class.clone().finish(self, id);
        let a = self.main_skill(id);
        self.detach_ability(&a);
        self.skill_mut(id).state.waiting_end = false;
        self.register_sp_stop(id, false);
        self.skill_event(id, SkillEvent::Leave);
        self.ability_mut(&a).on_start = None;
        self.ability_mut(&a).on_finish = None;
    }
    pub(crate) fn stop_skill(&mut self, id: InstanceId) {
        if !self.has_skill(id) {
            return;
        }
        if let Some(token) = self.skill_mut(id).state.wait.take() {
            self.stop_battle_coroutine(token);
        }
        if self.skill(id).state.chanting() {
            self.skill_event(id, SkillEvent::ChantInterrupt);
        }
        let a = self.main_skill(id);
        self.interrupt_skill(id);
        if self.skill(id).fields.stop_on_interrupt {
            self.stop_affect(&a);
        }
    }
    pub(crate) fn interrupt_skill(&mut self, id: InstanceId) {
        if self.has_skill(id) {
            self.interrupt_ability(&self.main_skill(id));
            self.skill(id).class.clone().interrupted(self, id);
        }
    }
    pub(crate) fn discard_skill(&mut self, id: InstanceId, refresh: bool) {
        for data in self.skill(id).discard.clone() {
            let board = self.skill(id).board.clone();
            let source = crate::entity::AbilityPtr::new(self, &self.main_skill(id));
            self.new_buff(id, Some(id), &AbilityBuff { data, board }, Some(&source));
        }
        let a = self.main_skill(id);
        self.stop_affect(&a);
        self.reset_cooldown(&a, false);
        if refresh {
            self.finish_buffs(id);
        }
    }
    pub(crate) fn update_skill_selector(
        &mut self,
        id: InstanceId,
        key: &str,
        value: BlackboardValue,
    ) {
        let a = self.main_skill(id);
        self.assign_ability_board(&a, key, value);
        self.update_selector(&a);
    }
}
