//! An attack channel supplies one input. Only the ability decides the list it hits.
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffEvent, Fp, InstanceId, ObjectPtr, TriggerRef,
};
use crate::entity::{
    AbilityRef, Assignment, Dynamic, Family, FinishReason, Finished, Mode, Replaced, StateMachine,
};
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Channel {
    Attack,
    Combat,
}

/// The skill may change the wrapper. Root and current mode talents see the new one (2B6A874).
pub(crate) trait AttackHook: Send + Sync + UnwindSafe + RefUnwindSafe {
    fn before(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        channel: Channel,
        a: &AbilityRef,
    ) -> bool;
    fn after(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        channel: Channel,
        a: &AbilityRef,
        reason: FinishReason,
    );
}
#[derive(Clone, Default)]
pub(crate) struct AttackHooks {
    pub skill: Option<Arc<dyn AttackHook>>,
    pub talents: Vec<Arc<dyn AttackHook>>,
}
impl Mode {
    fn regular(&self) -> impl Iterator<Item = &AbilityRef> {
        self.generals.iter().chain(&self.combat).chain(&self.attack)
    }
}
impl BattleController {
    pub(crate) fn common_tick(&mut self, id: InstanceId, dt: Fp) {
        self.tick_state(id, dt);
        self.tick_buffs(id, dt);
        self.finish_buffs(id);
        if !self.alive(id) {
            return;
        }
        self.recover_hp(id, dt);
        self.recover_ep(id, dt);
        self.recover_sp(id, dt);
        self.tick_break(id, dt);
        self.tick_abilities(id, dt);
    }
    /// 27C36AC: only the tick walks a snapshot; an ability that started this frame skips it.
    pub(crate) fn tick_abilities(&mut self, id: InstanceId, dt: Fp) {
        let owner = ObjectPtr::new(self, id);
        let list = self.unit(id).attached.clone();
        for a in list {
            if self.ability(&a).cast.frame != self.fixed_frame_cnt() {
                self.tick_ability(&a, dt);
            }
            if owner.lock(self).is_none() {
                break;
            }
        }
    }
    pub(crate) fn owner_located(&mut self, id: InstanceId) {
        self.unit_mut(id).attack_tiles = [None, None];
        for a in self.unit(id).attached.clone() {
            self.located(&a);
        }
        self.emit(crate::engine::UnitEvent::Locate, id, Arg::Nothing);
    }
    pub(crate) fn push_attack_time(&mut self, id: InstanceId) {
        let time = self.unit(id).attack_time();
        for i in 0.. {
            let Some(a) = self.unit(id).attached.get(i).cloned() else {
                break;
            };
            self.attack_time_changed(&a, time);
        }
    }
    pub(crate) fn push_slow_down(&mut self, id: InstanceId) {
        for i in 0.. {
            let Some(a) = self.unit(id).attached.get(i).cloned() else {
                break;
            };
            self.slow_down_changed(&a);
        }
    }
    pub(crate) fn extend_selector_range(&mut self, a: &AbilityRef, extend: Fp) {
        if let Some(selector) = self.ability_selector(a) {
            self.extend_selector(&selector, extend);
        }
    }
    pub(crate) fn named_ability(&self, id: InstanceId, name: &str) -> Option<AbilityRef> {
        self.unit(id)
            .attached
            .iter()
            .find(|a| self.ability(a).meta.name.as_ref() == name)
            .cloned()
    }
    pub(crate) fn all_apply_way(&self, id: InstanceId) -> u8 {
        if self.is_enemy(id) {
            return self.enemy(id).way;
        }
        let u = self.unit(id);
        let Some(mode) = u.modes.get(u.mode) else {
            return 0;
        };
        mode.combat
            .iter()
            .chain(&mode.attack)
            .fold(0, |ways, a| ways | self.apply_way(a))
    }
    /// Unit.hasCombat 2BC3F88 and hasAttack 2BC4110: whether its mode has one, whatever stands in for it.
    pub(crate) fn has_channel(&self, id: InstanceId, channel: Channel) -> bool {
        let unit = self.unit(id);
        let mode = &unit.modes[unit.mode];
        match channel {
            Channel::Attack => mode.attack.is_some(),
            Channel::Combat => mode.combat.is_some(),
        }
    }
    pub(crate) fn raw_channel(&self, id: InstanceId, channel: Channel) -> Option<AbilityRef> {
        let u = self.unit(id);
        let mode = &u.modes[u.mode];
        match channel {
            Channel::Attack => u.attack_override.as_ref().or(mode.attack.as_ref()),
            Channel::Combat => u.combat_override.as_ref().or(mode.combat.as_ref()),
        }
        .cloned()
    }
    pub(crate) fn channel(&self, id: InstanceId, kind: Channel) -> Option<AbilityRef> {
        self.unit(id)
            .replacement
            .as_ref()
            .map(|r| r.ability.clone())
            .or_else(|| self.raw_channel(id, kind))
    }
    pub(crate) fn attack_trigger(&self, id: InstanceId) -> Option<TriggerRef> {
        let unit = self.unit(id);
        unit.replacement
            .as_ref()
            .and_then(|r| r.trigger.clone())
            .or_else(|| unit.modes[unit.mode].trigger.clone())
    }
    pub(crate) fn has_replacement(&self, id: InstanceId, by: crate::entity::Registrant) -> bool {
        self.unit(id)
            .replacement
            .as_ref()
            .is_some_and(|r| r.by == by)
    }
    pub(crate) fn cancel_replacement(
        &mut self,
        id: InstanceId,
        by: crate::entity::Registrant,
    ) -> bool {
        let Some(old) = self.unit(id).replacement.clone().filter(|r| r.by == by) else {
            return false;
        };
        self.unregister_replacement(id, &old.ability)
    }
    pub(crate) fn register_replacement(&mut self, id: InstanceId, by: Replaced) {
        if let Some(old) = self.unit(id).replacement.clone() {
            self.unregister_replacement(id, &old.ability);
        }
        let a = by.ability.clone();
        let left = self
            .raw_channel(id, Channel::Attack)
            .map(|a| self.ability(&a).cooldown.remaining);
        self.unit_mut(id).replacement = Some(by);
        self.attach_ability(&a, id, false);
        if let Some(left) = left {
            let timer = &mut self.ability_mut(&a).cooldown;
            timer.remaining = left.min(timer.period);
        }
    }
    /// 268AA1C: only the remaining time crosses back to the original slots.
    pub(crate) fn unregister_replacement(&mut self, id: InstanceId, a: &AbilityRef) -> bool {
        if self
            .unit(id)
            .replacement
            .as_ref()
            .is_none_or(|r| &r.ability != a)
        {
            return false;
        }
        self.unit_mut(id).replacement = None;
        let remaining = self.ability(a).cooldown.remaining;
        for kind in [Channel::Combat, Channel::Attack] {
            if let Some(slot) = self.channel(id, kind) {
                let timer = &mut self.ability_mut(&slot).cooldown;
                timer.remaining = remaining.min(timer.period);
            }
        }
        self.detach_ability(a);
        true
    }
    pub(crate) fn interrupt_channel(&mut self, id: InstanceId, kind: Channel) {
        let current = self.channel(id, kind);
        let original = self.raw_channel(id, kind);
        if let Some(a) = &current {
            self.interrupt_ability(a);
        }
        if let Some(a) = original.filter(|a| current.as_ref() != Some(a)) {
            self.interrupt_ability(&a);
        }
    }
    pub(crate) fn blockees(&self, id: InstanceId) -> Vec<InstanceId> {
        if self.is_enemy(id) {
            self.blocker(id).into_iter().collect()
        } else {
            self.blocked_by(id)
        }
    }
    /// Character._FetchCombatTarget 2B678A4: an override cannot supply a missing mode slot.
    pub(crate) fn combat_target(&self, id: InstanceId) -> Option<InstanceId> {
        if !self.has_combat(id) {
            return None;
        }
        // BlockManager.TryGetCombatTarget 2BB2CE4–CF8 does not release a skipped enemy.
        self.blocked_by(id)
            .into_iter()
            .find(|&target| self.alive(target) && !self.unit(target).invincible())
    }
    fn in_channel(&self, id: InstanceId, kind: Channel) -> bool {
        let state = match kind {
            Channel::Attack => crate::entity::Character::ATTACK,
            Channel::Combat => crate::entity::Character::COMBAT,
        };
        self.unit(id).machine.current() == state
    }
    pub(crate) fn search_attack(&mut self, id: InstanceId) -> bool {
        if !self.unit(id).can_attack()
            || !self
                .channel(id, Channel::Attack)
                .is_some_and(|a| self.ready(&a))
        {
            return false;
        }
        if let Some(result) = self.try_hook_search_target(id) {
            return result;
        }
        self.attack_trigger(id)
            .is_some_and(|trigger| self.search_trigger(&trigger, false))
    }
    /// 2A70788. A failed takeover isn't a request to search with the original trigger.
    fn try_hook_search_target(&mut self, id: InstanceId) -> Option<bool> {
        let r = self.unit(id).replacement.clone()?;
        let trigger = r.trigger?;
        let success = self.search_trigger(&trigger, r.cancel_on_miss);
        if !success
            && r.cancel_on_miss
            && self.cancel_replacement(id, r.by)
            && r.by == crate::entity::Registrant::Skill
        {
            self.skill_mut(id).state.pre_registered = false;
        }
        Some(success)
    }
    pub(crate) fn before_channel(&mut self, id: InstanceId, kind: Channel) -> bool {
        if let Some(skill) = self.unit(id).attack_hooks.skill.clone() {
            let Some(a) = self.channel(id, kind) else {
                return false;
            };
            if !skill.before(self, id, kind, &a) {
                return false;
            }
        }
        self.emit(BattleEvent::CharacterAtkOrCbt, id, Arg::Nothing);
        let Some(a) = self.channel(id, kind) else {
            return false;
        };
        for hook in self.unit(id).attack_hooks.talents.clone() {
            if !hook.before(self, id, kind, &a) {
                return false;
            }
        }
        self.raise(BuffEvent::BeforeAttack, id, Layer::default());
        true
    }
    // A replacement may have been removed or switched to another mode before the callback.
    fn after_channel(
        &mut self,
        id: InstanceId,
        kind: Channel,
        a: &AbilityRef,
        reason: FinishReason,
    ) {
        if let Some(skill) = self.unit(id).attack_hooks.skill.clone() {
            skill.after(self, id, kind, a, reason);
        }
        for hook in self.unit(id).attack_hooks.talents.clone() {
            hook.after(self, id, kind, a, reason);
        }
        self.notify_ability(a, BuffEvent::AfterAttack);
    }
    /// 2B736E8: a mode change consumes the attack attempt. Combat does not have this gate.
    pub(crate) fn start_channel(&mut self, id: InstanceId, kind: Channel, first: bool) -> bool {
        // 2B7364C: a dialog can begin between consecutive attacks, before the next state tick.
        if kind == Channel::Attack && self.dialog_target(id) {
            return false;
        }
        // 2B71830–40, 2B71DD4: combat has its input before the hooks can release a block.
        let mut target = None;
        if kind == Channel::Combat {
            target = self.combat_target(id);
            if target.is_none() {
                return false;
            }
        }
        let mode = self.unit(id).mode;
        if !self.before_channel(id, kind) {
            return false;
        }
        if kind == Channel::Attack && mode != self.unit(id).mode {
            return true;
        }
        let Some(a) = self.channel(id, kind) else {
            return false;
        };
        if kind == Channel::Attack {
            target = self
                .attack_trigger(id)
                .and_then(|t| self.trigger_target(&t));
        }
        let owner = ObjectPtr::new(self, id);
        let cb: Finished = Arc::new(move |b, a, reason, _| {
            let Some(id) = owner.lock(b) else {
                return;
            };
            let deadline = b.fixed_play_time() + b.escape_time(a);
            b.unit_mut(id).escape[kind as usize] = deadline;
            b.after_channel(id, kind, a, reason);
            if reason == FinishReason::Interrupted {
                return;
            }
            if b.in_channel(id, kind) {
                b.next_channel(id, kind, false);
            }
        });
        if !self.cast_on(&a, target, Some(cb), first) {
            self.after_channel(id, kind, &a, FinishReason::Interrupted);
            return false;
        }
        true
    }
    /// 2B717A0, 2B73AF0: wait for readiness; only a failed attempt checks the deadline.
    pub(crate) fn next_channel(&mut self, id: InstanceId, kind: Channel, first: bool) {
        if !self.channel(id, kind).is_some_and(|a| self.ready(&a)) {
            return;
        }
        if (kind == Channel::Combat || self.search_attack(id))
            && self.start_channel(id, kind, first)
        {
            return;
        }
        if self.fixed_play_time() >= self.unit(id).escape[kind as usize] {
            self.request_state(id, StateMachine::DEFAULT);
        }
    }
    /// Unit.InactiveMode 2BCB9F4: only a mode switch also deactivates the components.
    pub(crate) fn detach_mode(&mut self, id: InstanceId, deactivate: bool) {
        let u = self.unit(id);
        let Some(mode) = u.modes.get(u.mode).cloned() else {
            return;
        };
        for a in mode.regular() {
            self.detach_ability(a);
        }
        self.detach_talents(id, true);
        for d in &mode.dynamics {
            self.detach_ability(&d.ability);
        }
        if deactivate {
            for a in mode.ordered() {
                self.activate_ability(a, false);
            }
        }
    }
    /// 2BC7690. Trigger progress belongs to assignment, not to mode activation.
    pub(crate) fn switch_ability_mode(
        &mut self,
        id: InstanceId,
        next: usize,
        force: bool,
        restart: bool,
        initial: bool,
    ) -> bool {
        let u = self.unit(id);
        if next >= u.modes.len() || (!initial && !force && next == u.mode) {
            return false;
        }
        let (to, direction, last) = (u.face_to, u.direction, u.mode);
        let dummy = u.dummy;
        if !initial {
            if !self.usable_mode(id, next) {
                return false;
            }
            self.detach_mode(id, true);
        }
        self.places
            .mode(id, if initial { next } else { last }, false);
        self.unit_mut(id).mode = next;
        self.places.mode(id, next, true);
        let mode = self.unit(id).modes[next].clone();
        for a in mode.ordered() {
            self.activate_ability(a, true);
        }
        for a in mode.regular() {
            self.attach_ability(a, id, dummy);
        }
        if !initial {
            self.attach_mode_talents(id);
        }
        for d in &mode.dynamics {
            self.attach_ability(&d.ability, id, dummy);
        }
        if !initial && restart && self.unit(id).machine.current() != StateMachine::STOPPED {
            self.restart_state(id);
        }
        self.mark_range_dirty(id);
        self.emit(BattleEvent::RangeChanged, id, Arg::Nothing);
        self.raise(BuffEvent::UnitSwitchMode, id, Layer::default());
        self.mode_changed(id, (!initial).then_some(last));
        if !initial {
            self.face_to(id, to, true, false);
            self.set_direction(id, direction);
        }
        true
    }
    fn general_range(&self, id: InstanceId, index: usize) -> crate::engine::RangeOptions {
        let mut range = self.unit(id).modes[index].general_range.clone();
        if self.has_skill(id) {
            range.id = self.skill(id).ranges.get(index, 4).map(Arc::from);
        }
        range
    }
    pub(crate) fn assign_mode(
        &mut self,
        id: InstanceId,
        index: usize,
        given: &Assignment,
        [combat, attack]: [Option<Arc<str>>; 2],
    ) {
        let mode = self.unit(id).modes[index].clone();
        let mut data = given.clone();
        if let Some(a) = &mode.combat {
            (data.family, data.signal) = (Family::Combat, combat);
            self.give_ability(a, id, &data);
        }
        if let Some(a) = &mode.attack {
            (data.family, data.signal) = (Family::Attack, attack);
            self.give_ability(a, id, &data);
        }
        data.family = Family::General;
        data.signal.clone_from(&given.signal);
        data.range = self.general_range(id, index);
        for a in &mode.generals {
            self.give_ability(a, id, &data);
        }
        for d in &mode.dynamics {
            self.give_ability(&d.ability, id, &d.data);
        }
        if let (Some(t), Some(a)) = (&mode.trigger, &mode.attack) {
            self.reset_trigger(t, &self.targeting(a));
        }
    }
    pub(crate) fn assign_commons(&mut self, id: InstanceId, default: &Assignment) {
        let mut data = Assignment {
            family: Family::General,
            ..default.clone()
        };
        data.range.id = self.general_range(id, self.unit(id).default_mode).id;
        for a in self.unit(id).commons.clone() {
            self.give_ability(&a, id, &data);
        }
        for d in self.unit(id).dynamics.clone() {
            self.give_ability(&d.ability, id, &d.data);
        }
    }
    pub(crate) fn birth_commons(&mut self, id: InstanceId) {
        let dummy = self.unit(id).dummy;
        for a in self.unit(id).commons.clone() {
            self.attach_ability(&a, id, dummy);
        }
        for d in self.unit(id).dynamics.clone() {
            self.attach_ability(&d.ability, id, dummy);
        }
    }
    pub(crate) fn common_assign_dynamic(
        &mut self,
        id: InstanceId,
        rows: &[crate::entity::card::DynamicAbility],
    ) {
        if self.unit(id).dummy {
            return;
        }
        self.remove_dynamic(id, |_, _, _| true);
        for row in rows {
            self.register_dynamic(id, row.name.clone(), &row.data, row.at_root, |b, mode| {
                let parts = b.make_abilities(id, &row.graph);
                let a = parts[row.root.0].clone();
                b.places.dynamic(id, &row.tree, a.clone(), mode);
                Some(a)
            });
        }
    }
    /// 2BCC71C, 2BCD2C0. `create` constructs an independent component for each registration.
    pub(crate) fn register_dynamic(
        &mut self,
        id: InstanceId,
        name: Arc<str>,
        data: &Assignment,
        root: bool,
        mut create: impl FnMut(&mut Self, Option<usize>) -> Option<AbilityRef>,
    ) {
        let u = self.unit(id);
        if u.dummy
            || u.commons
                .iter()
                .any(|a| self.ability(a).meta.object_name == name)
        {
            return;
        }
        let root = root
            || data
                .board
                .number("DYNAMIC_ABILITY_AT_ROOT")
                .is_some_and(|n| Fp::from_float(n).above(Fp::from(0)));
        let alias = data.board.text("alias").map(Arc::from);
        let count = if root { 1 } else { u.modes.len() };
        for i in 0..count {
            let mode = (!root).then_some(i);
            let Some(a) = create(self, mode) else {
                continue;
            };
            let mut given = data.clone();
            given.family = Family::General;
            if let Some(range) = given.board.text("range_id").filter(|s| !s.is_empty()) {
                given.range.id = Some(Arc::from(range));
            } else {
                given.range = self.general_range(id, mode.unwrap_or(self.unit(id).default_mode));
                if root {
                    given.range.radius = self.unit(id).combat.common_radius;
                }
            }
            if let Some(radius) = data.board.number("range_radius") {
                given.range.radius = radius;
            }
            let entry = Dynamic {
                name: name.clone(),
                alias: alias.clone(),
                ability: a.clone(),
                data: given.clone(),
            };
            let u = self.unit_mut(id);
            if root {
                u.dynamics.push(entry);
            } else {
                u.modes[i].dynamics.push(entry);
            }
            if u.inited {
                self.give_ability(&a, id, &given);
                if root || i == self.unit(id).mode {
                    self.attach_ability(&a, id, false);
                }
            }
        }
    }
    /// 2BCE064: first remove all matches, then allow detach callbacks to change the registrations.
    pub(crate) fn remove_dynamic(
        &mut self,
        id: InstanceId,
        matches: impl Fn(&AbilityRef, &str, Option<&str>) -> bool,
    ) {
        let u = self.unit_mut(id);
        let mut removed = Vec::new();
        for list in
            std::iter::once(&mut u.dynamics).chain(u.modes.iter_mut().map(|m| &mut m.dynamics))
        {
            list.retain(|d| {
                if !matches(&d.ability, &d.name, d.alias.as_deref()) {
                    return true;
                }
                removed.push(d.ability.clone());
                false
            });
        }
        for a in removed.into_iter().rev() {
            self.detach_ability(&a);
            self.activate_ability(&a, false);
            self.places.remove_dynamic(id, &a);
        }
    }
}
