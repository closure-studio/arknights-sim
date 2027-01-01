//! Ability.SetData, Attach, Detach and AbilityStandard's three cast entries.
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BattleEvent, Blackboard, BuffEvent, Fp, InstanceId, Listener, ObjectPtr,
    PeriodicTimer, Routine, Step, UnitEvent,
};
use crate::entity::{
    Ability, AbilityEvent, AbilityRef, AbilitySpec, Assignment, Behaviour, Cast, Family,
    FinishReason, Finished, SpeedTiming, States, TargetSource, TargetTiming, Targeting,
};
use crate::math::Vec2;
use crate::trace::Event;
use std::sync::Arc;

impl BattleController {
    pub(crate) fn make_abilities(
        &mut self,
        id: InstanceId,
        specs: &[AbilitySpec],
    ) -> Vec<AbilityRef> {
        self.take_abilities(id, specs, &mut Vec::new())
    }

    /// Allocate all components before linking children. Those that the object already has are taken from `spare` by
    /// their path ID. SetData, unlike creation, runs again on reuse.
    pub(crate) fn take_abilities(
        &mut self,
        id: InstanceId,
        specs: &[AbilitySpec],
        spare: &mut Vec<AbilityRef>,
    ) -> Vec<AbilityRef> {
        let owner = ObjectPtr::new(self, id);
        let mut parts = Vec::with_capacity(specs.len());
        let mut made = Vec::new();
        for spec in specs {
            let mut had = spare.iter();
            if let Some(i) = had.position(|a| self.ability(a).path == spec.path) {
                let a = spare.remove(i);
                self.activate_ability_owner(&a, true);
                let own = self.ability_mut(&a);
                own.name = spec.name;
                (own.class, own.meta) = (spec.class.clone(), spec.meta.clone());
                for (behaviour, class) in own.behaviours.iter_mut().zip(&spec.behaviours) {
                    behaviour.class = class.clone();
                }
                parts.push(a);
                continue;
            }
            let mut own = States::default();
            spec.class.init_state(&mut own);
            let behaviours = spec
                .behaviours
                .iter()
                .map(|class| Behaviour {
                    class: class.clone(),
                    own: class.state(),
                    host: self.create_coroutine_host(spec.active),
                })
                .collect();
            let host = self.create_coroutine_host(spec.active);
            let board = self.boards.insert(Blackboard::default());
            let part = Ability {
                path: spec.path,
                name: spec.name,
                class: spec.class.clone(),
                own,
                meta: spec.meta.clone(),
                behaviours,
                owner,
                serial: 0,
                prd_key: None,
                board,
                family: Family::General,
                signal: None,
                range: crate::engine::RangeOptions {
                    id: None,
                    radius: -1.,
                },
                selector: None,
                collider: None,
                children: Vec::new(),
                host,
                attached: false,
                cooldown: PeriodicTimer::new(Fp::from(0)),
                cast: Cast::default(),
                missed: false,
                harms: false,
                purpose: 0,
                passives: Vec::new(),
                validators: Vec::new(),
                subscriptions: Vec::new(),
                on_start: None,
                on_finish: None,
                speed: 1.,
            };
            let a = self.abilities.insert(part);
            made.push(a.clone());
            parts.push(a);
        }
        self.link_abilities(id, specs, &parts);
        for a in &made {
            self.behaviours(a, |b, class, i| class.init(b, a, i));
        }
        parts
    }

    pub(crate) fn link_abilities(
        &mut self,
        id: InstanceId,
        specs: &[AbilitySpec],
        parts: &[AbilityRef],
    ) {
        for (spec, a) in specs.iter().zip(parts) {
            let unit = self.unit(id);
            let selector = spec.selector.map(|s| unit.selectors[s.0].clone());
            let collider = spec.range.map(|r| unit.ranges[r.0].clone());
            let children = spec
                .children
                .iter()
                .map(|(key, trigger)| {
                    (
                        parts[key.0].clone(),
                        trigger.map(|t| unit.triggers[t.0].clone()),
                    )
                })
                .collect();
            let own = self.ability_mut(a);
            (own.selector, own.collider, own.children) = (selector, collider, children);
            self.activate_ability(a, spec.active);
        }
    }

    // 268C498, 273C498, 273C4E4: allocate once per ability, not per launch or cast.
    pub(crate) fn ability_prd_key(&mut self, a: &AbilityRef) -> crate::engine::PrdKey {
        if let Some(key) = self.ability(a).prd_key {
            return key;
        }
        let owner = self.ability_owner(a);
        self.unit_mut(owner).prd_counter += 1;
        let key = crate::engine::PrdKey {
            category: 1,
            p1: self.instance_uid(owner) as i32,
            p2: self.unit(owner).prd_counter,
        };
        self.ability_mut(a).prd_key = Some(key);
        key
    }

    pub(crate) fn activate_ability(&mut self, a: &AbilityRef, active: bool) {
        self.set_coroutine_host_active(self.ability(a).host, active);
        for i in 0..self.ability(a).behaviours.len() {
            let host = self.ability(a).behaviours[i].host;
            self.set_coroutine_host_active(host, active);
        }
    }

    /// SetActive of the object that it belongs to.
    pub(crate) fn activate_ability_owner(&mut self, a: &AbilityRef, active: bool) {
        self.set_coroutine_owner_active(self.ability(a).host, active);
        for i in 0..self.ability(a).behaviours.len() {
            let host = self.ability(a).behaviours[i].host;
            self.set_coroutine_owner_active(host, active);
        }
    }

    /// SetData 2689710 changes identity even when a subclass replaces DoSetData.
    pub(crate) fn give_ability(&mut self, a: &AbilityRef, owner: InstanceId, data: &Assignment) {
        self.ability_mut(a).serial = self.next_unique_id();
        self.ability_mut(a).validators.clear();
        self.set_data(a, owner, data);
    }
    fn projected(&self, a: &AbilityRef, board: &Blackboard) -> Blackboard {
        let prefix = &self.ability(a).meta.prefix;
        if prefix.is_empty() {
            board.clone()
        } else {
            board.project(prefix)
        }
    }
    pub(crate) fn common_set_ability_data(
        &mut self,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        let owner = ObjectPtr::new(self, id);
        let board = self.boards.insert(self.projected(a, &data.board));
        let own = self.ability_mut(a);
        (own.owner, own.board, own.range) = (owner, board, data.range.clone());
        own.family = data.family;
        // 26899B0
        own.signal = match (data.signal.as_deref(), &own.meta.signal) {
            (Some(given), Some(more)) if !given.is_empty() => {
                Some(format!("{given}.{more}").into())
            }
            (_, more) => more.clone().or_else(|| data.signal.clone()),
        };
        self.update_selector(a);
        self.behaviours(a, |b, class, i| class.set_data(b, a, i));
        self.ability_mut(a).purpose = self.purpose(a);
    }
    pub(crate) fn merge_ability_board(&mut self, a: &AbilityRef, extra: &Blackboard) {
        let extra = self.projected(a, extra);
        let board = self.ability(a).board.clone();
        self.boards.get_mut(&board).assign(&extra);
    }
    /// 2689D48: SetData and Reset are different operations on a shared selector.
    pub(crate) fn read_ability_selector(&mut self, a: &AbilityRef) {
        if let Some(s) = self.ability_selector(a) {
            let board = self.ability(a).board.clone();
            let data = self.boards.get(&board).clone();
            self.read_selector_board(&s, &data);
        }
    }
    pub(crate) fn targeting(&self, a: &AbilityRef) -> Targeting {
        let own = self.ability(a);
        Targeting {
            ability: Some(a.clone()),
            board: Arc::new(self.board(Some(&own.board)).clone()),
            range: own.range.clone(),
            purpose: own.purpose,
        }
    }
    pub(crate) fn reset_ability(&mut self, a: &AbilityRef) {
        if let Some(s) = self.ability_selector(a) {
            self.reset_selector(&s, &self.targeting(a), None);
        }
        // Reset (268AEE0), unlike ResetCooldown (268A75C), reads the configured period.
        self.change_cooldown(a, self.cooldown(a), false, false);
    }
    pub(crate) fn attach_ability(&mut self, a: &AbilityRef, id: InstanceId, dummy: bool) {
        if !self.ability(a).attached {
            self.attach(a, id, dummy);
        }
    }
    pub(crate) fn detach_ability(&mut self, a: &AbilityRef) {
        if self.ability(a).attached {
            self.detach(a);
        }
    }
    /// 268A028: passive creation already sees the component on the host, but not yet ready.
    pub(crate) fn common_attach(&mut self, a: &AbilityRef, id: InstanceId, dummy: bool) {
        self.unit_mut(id).attached.push(a.clone());
        self.ability_mut(a).owner = ObjectPtr::new(self, id);
        self.reset(a);
        if !dummy || self.ability(a).meta.passive_on_dummy {
            self.add_passives(a);
        }
        self.ability_mut(a).attached = true;
        self.attached(a);
    }
    pub(crate) fn common_add_passives(&mut self, a: &AbilityRef) {
        let id = self.ability_owner(a);
        for data in self.passives(a).iter() {
            if let Some(buff) = self.give_ability_buff(a, id, data) {
                self.ability_mut(a).passives.push(buff);
            }
        }
    }
    pub(crate) fn clear_passives(&mut self, a: &AbilityRef) {
        let buffs = std::mem::take(&mut self.ability_mut(a).passives);
        if self
            .ability(a)
            .owner
            .lock(self)
            .is_some_and(|id| self.alive_or_dying(id))
        {
            for buff in buffs {
                self.remove_buff(buff);
            }
        }
    }
    /// 268A260. Detach without interrupt discards the cast; it must not emit CAST_END.
    pub(crate) fn common_detach(&mut self, a: &AbilityRef) {
        if self.ability(a).owner.lock(self).is_some() && self.ability(a).meta.interrupt_on_detach {
            self.interrupt_ability(a);
        }
        if let Some(id) = self.ability(a).owner.lock(self) {
            self.unit_mut(id).attached.retain(|other| other != a);
        }
        self.clear_passives(a);
        self.clean(a);
        self.detached(a);
        self.ability_mut(a).attached = false;
    }
    pub(crate) fn standard_attached(&mut self, a: &AbilityRef) {
        self.refresh_speed(a, SpeedTiming::Force);
        self.ability_mut(a).harms = self.is_harmful(a);
        self.ability_event(a, AbilityEvent::Attached);
    }
    pub(crate) fn standard_detached(&mut self, a: &AbilityRef) {
        self.forget_cast(a);
        self.ability_event(a, AbilityEvent::Detached);
    }
    pub(crate) fn standard_tick(&mut self, a: &AbilityRef, dt: Fp) {
        self.ability_mut(a).cooldown.update(dt);
        self.tick_validators(a, dt);
        self.behaviours(a, |b, class, i| class.tick(b, a, i, dt));
    }
    pub(crate) fn standard_stop_affect(&mut self, a: &AbilityRef) {
        self.interrupt_ability(a);
        self.behaviours(a, |b, class, i| class.stop_affect(b, a, i));
    }

    /// CastToTarget 268D79C. A failed gate does not disturb an earlier cast.
    pub(crate) fn standard_cast_on(
        &mut self,
        a: &AbilityRef,
        target: Option<InstanceId>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        if target.is_none() && self.allows_no_target(a) {
            return self.cast_direct(a, once, first);
        }
        self.ability_mut(a).cast.first = first;
        let target = match target {
            None if self.target_source(a) == TargetSource::Owner => {
                self.ability(a).owner.lock(self)
            }
            other => other,
        };
        let Some(target) = target else {
            return false;
        };
        if !self.ready(a) || !self.coroutine_host_active(self.ability(a).host) {
            return false;
        }
        self.clean(a);
        let input = ObjectPtr::new(self, target);
        let point = self.ability_position(target);
        let cast = &mut self.ability_mut(a).cast;
        (cast.input, cast.point) = (Some(input), point);
        self.enter_cast(a, once)
    }
    /// 268DC1C, 268DF44: direct entries may replace a running cast or start while cooling.
    pub(crate) fn cast_at(
        &mut self,
        a: &AbilityRef,
        point: Vec2,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        let Some(owner) = self.ability(a).owner.lock(self) else {
            return false;
        };
        if (!self.allows_no_target(a) && !self.alive(owner))
            || !self.coroutine_host_active(self.ability(a).host)
        {
            return false;
        }
        self.clean(a);
        let cast = &mut self.ability_mut(a).cast;
        (cast.input, cast.point, cast.first) = (None, point, first);
        self.enter_cast(a, once)
    }
    fn enter_cast(&mut self, a: &AbilityRef, once: Option<Finished>) -> bool {
        if matches!(
            self.target_timing(a),
            TargetTiming::Start | TargetTiming::Lost
        ) && !self.update_targets(a, false)
        {
            return false;
        }
        self.ability_mut(a).cast.once = once;
        self.ability_mut(a).cooldown.restart();
        self.start_casting(a);
        // 268DB48: starting succeeded even if a listener has since removed the owner.
        self.start_battle_coroutine(Some(self.ability(a).host), routine(a.clone()));
        true
    }
    /// StartCastingInternal 268C370. A group has no input target.
    pub(crate) fn start_casting(&mut self, a: &AbilityRef) {
        let own = self.ability(a);
        self.record(Event::Cast {
            uid: own.owner.cached_uid(),
            class: own.name.into(),
            target: own.cast.input.map_or(0, ObjectPtr::cached_uid),
            cooldown: own.cooldown.remaining.raw_value(),
        });
        let frame = self.fixed_frame_cnt();
        let cast = &mut self.ability_mut(a).cast;
        (cast.active, cast.frame) = (true, frame);
        self.cast_start(a);
    }
    pub(crate) fn notify_ability(&mut self, a: &AbilityRef, event: BuffEvent) {
        if let Some(owner) = self.ability(a).owner.lock(self) {
            self.raise(
                event,
                owner,
                Layer {
                    ability: Some(a.clone()),
                    ..Layer::default()
                },
            );
        }
    }
    /// 2692944. A direct overwrite reuses the same subscriptions, as in the native callback set.
    pub(crate) fn standard_cast_start(&mut self, a: &AbilityRef) {
        self.ability_mut(a).cast.attack_finished = false;
        self.refresh_speed(a, SpeedTiming::Start);
        if let Some(id) = self.ability(a).owner.lock(self) {
            if !self
                .ability(a)
                .subscriptions
                .iter()
                .any(|(event, _)| *event == UnitEvent::AttackFinished)
            {
                for event in [
                    UnitEvent::AttackFinished,
                    UnitEvent::Stunned(false),
                    UnitEvent::Frozen(false),
                    UnitEvent::Levitate(false),
                ] {
                    let me = a.clone();
                    let callback: Listener = Arc::new(move |b, (_, arg)| {
                        if event != UnitEvent::AttackFinished {
                            b.refresh_speed(&me, SpeedTiming::Recover);
                            return;
                        }
                        if matches!(arg, Arg::Ability(ref other) if other != &me)
                            || b.ability(&me).cast.attack_finished
                        {
                            return;
                        }
                        b.ability_event(&me, AbilityEvent::AttackFinish);
                        b.ability_mut(&me).cast.attack_finished = true;
                    });
                    self.unit_mut(id).events.listen(event, false, &callback);
                    self.ability_mut(a).subscriptions.push((event, callback));
                }
            }
            self.notify_ability(a, BuffEvent::AbilityStart);
        }
        if let Some(cb) = self.ability(a).on_start.clone() {
            cb(self, a);
        }
    }
    fn forget_cast(&mut self, a: &AbilityRef) {
        let callbacks = std::mem::take(&mut self.ability_mut(a).subscriptions);
        if let Some(id) = self.ability(a).owner.lock(self) {
            for (event, cb) in callbacks {
                self.unit_mut(id).events.forget(event, &cb);
            }
        }
    }
    pub(crate) fn standard_cast_end(&mut self, a: &AbilityRef, reason: FinishReason) {
        self.ability_mut(a).cast.reason = Some(reason);
        self.behaviours(a, |b, class, i| class.cast_finish(b, a, i, reason));
        self.forget_cast(a);
        self.notify_ability(a, BuffEvent::AbilityFinish);
        if reason == FinishReason::Interrupted {
            self.notify_ability(a, BuffEvent::AbilityInterrupted);
        }
        self.ability_event(a, AbilityEvent::CastEnd);
    }
    /// 268AEE8, 268E438: spell count survives until the next pre-delay completes.
    pub(crate) fn clean_cast(&mut self, a: &AbilityRef) {
        self.stop_all_battle_coroutines(self.ability(a).host);
        let cast = &mut self.ability_mut(a).cast;
        cast.once = None;
        cast.active = false;
        cast.frame = 0;
        cast.targets.clear();
        cast.tiles.clear();
        cast.predelay = false;
    }
    /// 268B800: neither callback may be followed by writes to the cast it may have replaced.
    pub(crate) fn common_finish_cast(
        &mut self,
        a: &AbilityRef,
        reason: FinishReason,
        reset: bool,
    ) -> bool {
        if !self.ability(a).cast.active {
            return false;
        }
        let once = self.ability_mut(a).cast.once.take();
        let before = self.ability(a).cooldown.remaining.raw_value();
        let uid = self.ability(a).owner.cached_uid();
        self.clean(a);
        self.cast_end(a, reason);
        self.end_cooldown(a, reason, reset);
        if let Some(cb) = self.ability(a).on_finish.clone() {
            cb(self, a, reason, reset);
        }
        if let Some(cb) = once {
            cb(self, a, reason, reset);
        }
        let after = self.ability(a).cooldown.remaining.raw_value();
        self.record(Event::CastEnd {
            uid,
            class: self.ability(a).name.into(),
            reason: reason as i32,
            before,
            after,
        });
        true
    }
    /// UpdateCooldownWhenFinish 268ABBC resets only the remaining time, not the period or child timers.
    pub(crate) fn end_cooldown(&mut self, a: &AbilityRef, reason: FinishReason, reset: bool) {
        if reset {
            self.ability_mut(a).cooldown.restart();
        } else if reason == FinishReason::TargetDead && self.at_precast(a) {
            self.ability_mut(a).cooldown.make_ready();
        }
    }
    pub(crate) fn owner_can_spell(&self, a: &AbilityRef) -> bool {
        let own = self.ability(a);
        own.owner
            .lock(self)
            .is_some_and(|id| own.meta.ignore_dead || self.alive(id))
    }
}

/// AbilityStandard._DoCast 26961C4. The segment wait resumes at selection, not at S84.
fn routine(a: AbilityRef) -> Routine {
    #[derive(Clone, Copy)]
    enum Phase {
        Begin,
        Pre,
        Spell,
        Post,
    }
    let mut phase = Phase::Begin;
    Routine::new(move |b| {
        match phase {
            Phase::Begin => {
                b.behaviours(&a, |b, c, i| c.cast_start(b, &a, i));
                b.ability_event(&a, AbilityEvent::CastStart);
                let now = b.fixed_play_time();
                let cast = &mut b.ability_mut(&a).cast;
                (cast.predelay, cast.started) = (true, now);
                phase = Phase::Pre;
                return Step::Child(b.wait_predelay(&a));
            }
            Phase::Pre => {
                let cast = &mut b.ability_mut(&a).cast;
                (cast.predelay, cast.spells) = (false, 0);
                b.notify_ability(&a, BuffEvent::BeforeAbilitySpellOn);
                phase = Phase::Spell;
            }
            Phase::Spell => {}
            Phase::Post => {
                b.finish_cast(&a, FinishReason::Normal, false);
                b.emit(BattleEvent::AbilityCasted, None, Arg::Ability(a.clone()));
                return Step::Done;
            }
        }
        let timing = b.target_timing(&a);
        let select = match timing {
            TargetTiming::Start => false,
            TargetTiming::Each => true,
            TargetTiming::First => b.ability(&a).cast.spells == 0,
            TargetTiming::Lost => b.input_target(&a).is_none_or(|id| !b.alive(id)),
        };
        if select {
            if !b.update_targets(&a, true) {
                b.finish_cast(&a, FinishReason::TargetDead, false);
                return Step::Done;
            }
            if timing == TargetTiming::Lost {
                if let Some(ptr) = b.ability(&a).cast.targets.first().copied() {
                    if let Some(id) = ptr.lock(b) {
                        let point = b.ability_position(id);
                        let cast = &mut b.ability_mut(&a).cast;
                        (cast.input, cast.point) = (Some(ptr), point);
                    }
                }
            }
        }
        if !b.spell_start(&a) || !b.ability(&a).cast.active {
            return Step::Done;
        }
        b.ability_mut(&a).cast.spells += 1;
        if b.another_spell(&a, b.ability(&a).cast.spells) {
            return Step::Child(b.wait_segment(&a));
        }
        b.ability_event(&a, AbilityEvent::SpellEnd);
        if !b.owner_can_spell(&a) {
            b.finish_cast(&a, FinishReason::OwnerDead, false);
            return Step::Done;
        }
        phase = Phase::Post;
        Step::Child(b.wait_postdelay(&a))
    })
}
