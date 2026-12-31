//! Children finish synchronously through their one-shot callback. Groups have no casting coroutine.
use crate::engine::ability::AbilityClass;
use crate::engine::{
    BattleController, Blackboard, BlackboardValue, Fp, InstanceId, ObjectPtr, Validator,
};
use crate::entity::{AbilityEvent, AbilityRef, Assignment, FinishReason, Finished, States};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct Group<G> {
    pub plan: Arc<G>,
    pub speed: bool,
    pub after_attach: bool,
    pub clear: bool,
    pub interrupt: bool,
    pub escape: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Jobs {
    burst: Option<usize>,
    on_burst: Option<Finished>,
    period: Fp,
    escape: Fp,
    started: usize,
    pub(crate) running: usize,
    pub(crate) selected: Option<usize>,
    next: usize,
    target: Option<ObjectPtr>,
    first: bool,
    direct: bool,
    pool: Vec<usize>,
    weights: Vec<f32>,
    limit: usize,
}
pub(in crate::parts) fn has_burst(b: &BattleController, a: &AbilityRef) -> bool {
    b.ability(a)
        .own
        .find::<Jobs>()
        .is_some_and(|job| job.burst.is_some())
}
pub(in crate::parts) fn arm_burst(
    b: &mut BattleController,
    a: &AbilityRef,
    done: Finished,
) -> bool {
    if jobs(b, a).on_burst.is_some() {
        return false;
    }
    b.stop_affect(a);
    b.reset_cooldown(a, false);
    jobs_mut(b, a).on_burst = Some(done);
    true
}
fn jobs<'a>(b: &'a BattleController, a: &AbilityRef) -> &'a Jobs {
    b.ability(a).own.get()
}
fn jobs_mut<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Jobs {
    b.ability_mut(a).own.get_mut()
}
fn child(b: &BattleController, a: &AbilityRef, i: usize) -> AbilityRef {
    b.ability(a).children[i].0.clone()
}
/// 306862C, 30AB158, 30A5D94: the signal numbers slots, not distinct children.
pub(super) fn child_data(data: &Assignment, index: usize) -> Assignment {
    let signal = format!("{}.{}", data.signal.as_deref().unwrap_or(""), index + 1);
    Assignment {
        signal: Some(signal.into()),
        ..data.clone()
    }
}
/// 3063884, 3068D34, 30AB134: the group's array excludes ExtraAbilities.
fn slots<'a>(
    b: &'a BattleController,
    a: &AbilityRef,
) -> &'a [(AbilityRef, Option<crate::engine::TriggerRef>)] {
    let own = b.ability(a);
    let count = own
        .own
        .find::<crate::parts::behaviour::extra::ConfigCount>()
        .map_or(own.children.len(), |n| n.0);
    &own.children[..count]
}
pub(super) fn children(b: &BattleController, a: &AbilityRef) -> Vec<AbilityRef> {
    slots(b, a).iter().map(|(c, _)| c.clone()).collect()
}
fn active(b: &BattleController, a: &AbilityRef) -> bool {
    slots(b, a).iter().any(|(c, _)| b.active_category(c))
}
fn affecting(b: &BattleController, a: &AbilityRef) -> bool {
    slots(b, a).iter().any(|(c, _)| b.affecting(c))
}
fn period(b: &BattleController, a: &AbilityRef, sum: bool) -> Fp {
    slots(b, a)
        .iter()
        .filter(|(c, _)| b.active_category(c))
        .map(|(c, _)| b.cooldown(c))
        .fold(
            Fp::from(0),
            |total, x| if sum { total + x } else { total.max(x) },
        )
}
fn retime(b: &mut BattleController, a: &AbilityRef, period: Fp) {
    jobs_mut(b, a).period = period;
    b.ability_mut(a).cooldown.retime(period);
}

pub(crate) trait Plan: Debug + Send + Sync + UnwindSafe + RefUnwindSafe + 'static {
    fn period(&self, b: &BattleController, a: &AbilityRef) -> Fp;
    fn active(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    fn affects(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.ability(a).cast.active
    }
    fn attack_period(&self) -> bool {
        true
    }
    fn assign_once(&self) -> bool {
        false
    }
    fn assigned(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn reset(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn start(self: &Arc<Self>, b: &mut BattleController, a: &AbilityRef) -> bool;
    fn started(&self, _: &mut BattleController, _: &AbilityRef) {}
    /// The slot that was cast and the ability that says it is over, which can be one that the child has cast.
    fn done(
        self: &Arc<Self>,
        b: &mut BattleController,
        a: &AbilityRef,
        _: (usize, &AbilityRef),
        reason: FinishReason,
        reset: bool,
    ) {
        b.finish_cast(a, reason, reset);
    }
    fn interrupt(&self, b: &mut BattleController, a: &AbilityRef) {
        for c in children(b, a) {
            b.interrupt_ability(&c);
        }
    }
    fn end(&self, b: &mut BattleController, a: &AbilityRef, interrupt: bool, clear: bool) {
        if interrupt {
            self.interrupt(b, a);
        }
        if clear {
            for c in children(b, a) {
                b.reset_cooldown(&c, false);
            }
        }
    }
    fn before_interrupt(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn reset_children(&self) -> bool {
        false
    }
    fn stop_children(&self) -> bool {
        false
    }
    fn extend_children(&self) -> bool {
        false
    }
    fn pass_assignments(&self) -> bool {
        false
    }
    fn follow_cast(&self) -> bool {
        false
    }
    fn share_board(&self) -> bool {
        false
    }
    fn always(&self, _: &BattleController, _: &AbilityRef) -> bool {
        false
    }
    /// Only three classes replace that of AbilityStandard (268E3C4), and a group itself casts no spell.
    fn precast(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.ability(a).cast.spells == 0
    }
    fn escape(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        jobs(b, a).escape
    }
}
/// None of the five asks whether the group itself still casts; only FinishIfNot (268B800) does.
fn callback<G: Plan>(plan: &Arc<G>, a: &AbilityRef, index: usize) -> Finished {
    let (plan, me) = (plan.clone(), a.clone());
    Arc::new(move |b, own, reason, reset| plan.done(b, &me, (index, own), reason, reset))
}
fn try_child<G: Plan>(plan: &Arc<G>, b: &mut BattleController, a: &AbilityRef, i: usize) -> bool {
    let c = child(b, a, i);
    let state = jobs(b, a);
    let first = state.first;
    let cb = Some(callback(plan, a, i));
    if state.direct {
        b.cast_direct(&c, cb, first)
    } else {
        b.cast_on(&c, state.target.and_then(|p| p.lock(b)), cb, first)
    }
}
impl<G: Plan> Group<G> {
    fn begin(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        direct: bool,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        let point = target.map_or_else(|| b.casts_at(a), |id| b.ability_position(id));
        let target = target.map(|id| ObjectPtr::new(b, id));
        let state = jobs_mut(b, a);
        (state.target, state.direct, state.first) = (target, direct, first);
        b.ability_mut(a).cast.point = point;
        b.ability_mut(a).cast.once = if let Some(done) = jobs(b, a).on_burst.clone() {
            let both: Finished = Arc::new(move |b, a, r, reset| {
                if let Some(cb) = &once {
                    cb(b, a, r, reset);
                }
                done(b, a, r, reset);
            });
            Some(both)
        } else {
            once
        };
        if !self.plan.start(b, a) {
            if direct {
                jobs_mut(b, a).on_burst = None;
            }
            b.ability_mut(a).cast.once = None;
            return false;
        }
        b.start_casting(a);
        b.reset_cooldown(a, true);
        self.plan.started(b, a);
        true
    }
}
impl<G: Plan> AbilityClass for Group<G> {
    fn init_state(&self, own: &mut States) {
        own.add(Jobs::default());
    }
    fn active_category(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.plan.active(b, a)
    }
    fn affecting(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.plan.affects(b, a)
    }
    fn always_trigger(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.plan.always(b, a)
    }
    fn at_precast(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.plan.precast(b, a)
    }
    fn escape_time(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        if self.escape {
            self.plan.escape(b, a)
        } else {
            Fp::from(0)
        }
    }
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        if self.speed && self.plan.attack_period() {
            b.unit(b.ability_owner(a)).attack_time()
        } else {
            jobs(b, a).period
        }
    }
    fn attack_time_changed(&self, b: &mut BattleController, a: &AbilityRef, time: Fp) {
        if self.plan.follow_cast() && b.ability(a).cast.active {
            let current = child(b, a, jobs(b, a).selected.expect("casting child"));
            b.attack_time_changed(&current, time);
            retime(b, a, b.cooldown(&current));
        } else if self.speed && (self.plan.attack_period() || self.clear) {
            retime(b, a, time);
        }
    }
    /// 3068508: each child gets its own projection of the assignment, not the previous child's board.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        b.common_set_ability_data(a, id, data);
        *jobs_mut(b, a) = Jobs::default();
        for i in 0..slots(b, a).len() {
            let (c, trigger) = b.ability(a).children[i].clone();
            if self.plan.assign_once()
                && b.ability(a).children[..i].iter().any(|(old, _)| old == &c)
            {
                continue;
            }
            // 3061CF8, 30638FC: maximum over children, sampled before the child takes its data.
            if self.escape {
                jobs_mut(b, a).escape = jobs(b, a).escape.max(b.escape_time(&c));
            }
            b.give_ability(&c, id, &child_data(data, i));
            if let Some(t) = trigger {
                b.reset_trigger(&t, &b.targeting(&c));
            }
        }
        self.plan.assigned(b, a);
        jobs_mut(b, a).period = self.plan.period(b, a);
    }
    fn update_board(&self, b: &mut BattleController, a: &AbilityRef, extra: &Blackboard) {
        b.merge_ability_board(a, extra);
        if self.plan.share_board() {
            for c in children(b, a) {
                b.ability(&c).class.clone().update_board(b, &c, extra);
            }
        }
    }
    fn assign_ability_board(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        key: &str,
        value: BlackboardValue,
    ) {
        b.write(Some(&b.ability(a).board.clone()), key, value.clone());
        if self.plan.pass_assignments() {
            for c in children(b, a) {
                b.ability(&c)
                    .class
                    .clone()
                    .assign_ability_board(b, &c, key, value.clone());
            }
        }
    }
    fn update_selector(&self, b: &mut BattleController, a: &AbilityRef) {
        b.read_ability_selector(a);
        if self.plan.pass_assignments() {
            for c in children(b, a) {
                b.update_selector(&c);
            }
        }
    }
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        b.reset_ability(a);
        self.plan.reset(b, a);
    }
    fn extend_updated(&self, b: &mut BattleController, a: &AbilityRef, value: Fp) {
        b.extend_selector_range(a, value);
        if self.plan.extend_children() {
            for c in children(b, a) {
                b.extend_updated(&c, value);
            }
        } else if let Some(i) = jobs(b, a).burst {
            b.extend_updated(&child(b, a, i), value);
        }
    }
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        b.common_attach(a, id, dummy);
        jobs_mut(b, a).on_burst = None;
        for c in children(b, a) {
            b.attach_ability(&c, id, dummy);
        }
        if self.after_attach {
            jobs_mut(b, a).period = self.plan.period(b, a);
            b.update_cooldown(a, b.cooldown(a), false, true);
        }
        // 30ABD90, 3062444: without the explicit refresh, indexed groups still sample the child.
        let time = if !self.after_attach && !self.plan.attack_period() {
            self.plan.period(b, a)
        } else {
            b.cooldown(a)
        };
        b.attack_time_changed(a, time);
    }
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        b.common_detach(a);
        jobs_mut(b, a).on_burst = None;
        for c in children(b, a) {
            b.detach_ability(&c);
        }
    }
    fn cast_on(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        self.begin(b, a, target, false, once, first)
    }
    fn cast_direct(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        self.begin(b, a, None, true, once, first)
    }
    fn interrupt_ability(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        self.plan.before_interrupt(b, a);
        b.finish_cast(a, FinishReason::Interrupted, false)
    }
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        b.standard_cast_end(a, reason);
        self.plan.end(
            b,
            a,
            self.interrupt && reason == FinishReason::Interrupted,
            self.clear,
        );
    }
    fn reset_cooldown(&self, b: &mut BattleController, a: &AbilityRef, wait: bool) {
        if jobs(b, a).on_burst.is_some() {
            b.reset_cooldown(&child(b, a, jobs(b, a).burst.unwrap()), wait);
            return;
        }
        // 3063D58 calls ResetCooldown, keeping the period borrowed by a replacement (268AAF8).
        b.ability_mut(a).cooldown.reset(wait);
        if self.plan.reset_children() {
            for c in children(b, a) {
                b.reset_cooldown(&c, wait);
            }
        }
        // 30ABB50 -> 30ABB5C: _SyncCooldownOnCastStartByOption runs in ResetCooldown, after StartCastingInternal.
        if self.plan.follow_cast() {
            if let Some(i) = jobs(b, a).selected {
                let period = b.cooldown(&child(b, a, i));
                retime(b, a, period);
            }
        }
    }
    fn stop_affect(&self, b: &mut BattleController, a: &AbilityRef) {
        b.standard_stop_affect(a);
        if self.plan.stop_children() {
            for c in children(b, a) {
                b.stop_affect(&c);
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct Sequence {
    pub skip_repeated_data: bool,
    pub stop_if_idle: bool,
    pub longest: bool,
    pub always_next: bool,
    pub skip_failed: bool,
    pub check: bool,
    pub fire: bool,
    pub stop: bool,
    pub reset: bool,
    pub interruptible: Vec<usize>,
    pub stop_on_death: bool,
    pub at_point: bool,
    pub loops: Vec<(usize, Validator)>,
}
impl Sequence {
    /// 3068CA8. `selected` is `m_currentIndex`, which runs one past the last child.
    fn seek(&self, b: &mut BattleController, a: &AbilityRef, from: usize) -> bool {
        jobs_mut(b, a).selected = Some(from);
        if !self.always_next && self.stop_if_idle && from != 0 && !b.ability(a).cast.active {
            return false;
        }
        let children = slots(b, a);
        let next = (from..children.len()).find(|&i| b.active_category(&children[i].0));
        jobs_mut(b, a).selected = Some(next.unwrap_or(children.len()));
        next.is_some()
    }
    /// `point_first` is for a child cast at the input position, whose target is gone.
    fn cast_child(
        self: &Arc<Self>,
        b: &mut BattleController,
        a: &AbilityRef,
        point_first: bool,
    ) -> bool {
        let job = jobs(b, a);
        let i = job.selected.expect("a sought child");
        if job.direct || !self.at_point || job.target.and_then(|p| p.lock(b)).is_some() {
            return try_child(self, b, a, i);
        }
        let point = b.ability(a).cast.point;
        let done = Some(callback(self, a, i));
        b.cast_at(&child(b, a, i), point, done, point_first)
    }
}
impl Plan for Sequence {
    fn assigned(&self, b: &mut BattleController, a: &AbilityRef) {
        for (_, v) in &self.loops {
            b.set_validator(a, v);
        }
    }
    fn precast(&self, b: &BattleController, a: &AbilityRef) -> bool {
        jobs(b, a).selected == Some(0)
    }
    fn assign_once(&self) -> bool {
        self.skip_repeated_data
    }
    fn active(&self, b: &BattleController, a: &AbilityRef) -> bool {
        active(b, a)
    }
    fn period(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        period(b, a, !self.longest)
    }
    fn affects(&self, b: &BattleController, a: &AbilityRef) -> bool {
        !b.ability(a).cooldown.ready() || affecting(b, a)
    }
    fn start(self: &Arc<Self>, b: &mut BattleController, a: &AbilityRef) -> bool {
        self.seek(b, a, 0) && self.cast_child(b, a, jobs(b, a).first)
    }
    fn started(&self, b: &mut BattleController, a: &AbilityRef) {
        if self.fire {
            b.behaviours(a, |b, c, i| c.cast_start(b, a, i));
            b.ability_event(a, AbilityEvent::CastStart);
        }
    }
    fn reset_children(&self) -> bool {
        self.reset
    }
    fn stop_children(&self) -> bool {
        self.stop
    }
    fn interrupt(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(i) = jobs(b, a)
            .selected
            .filter(|i| self.interruptible.contains(i))
        {
            b.interrupt_ability(&child(b, a, i));
        }
    }
    /// 30697BC: `_alwaysNext` is tested before target death or a loop validator.
    fn done(
        self: &Arc<Self>,
        b: &mut BattleController,
        a: &AbilityRef,
        _: (usize, &AbilityRef),
        reason: FinishReason,
        reset: bool,
    ) {
        let reason = loop {
            if reason != FinishReason::Normal && !self.always_next {
                break reason;
            }
            let target = jobs(b, a).target.and_then(|p| p.lock(b));
            if self.stop_on_death && target.is_none_or(|id| !b.alive(id)) {
                break FinishReason::TargetDead;
            }
            let at = jobs(b, a).selected.expect("a cast child");
            let mut loops = self.loops.iter().filter(|(i, _)| *i == at);
            let again = loops.any(|(_, v)| b.validator_takes(v, a, b.ability_owner(a), false));
            if !self.seek(b, a, if again { at } else { at + 1 }) {
                break FinishReason::Normal;
            }
            let can = !self.check || b.unit(b.ability_owner(a)).can_use_ability();
            // 3069A74 asks the group for its own `firstAttack`, which no start of a group sets.
            if can && self.cast_child(b, a, false) {
                return;
            }
            if !self.skip_failed {
                break FinishReason::Interrupted;
            }
        };
        b.finish_cast(a, reason, reset);
    }
}

#[derive(Debug)]
pub(crate) struct Parallel {
    pub check_children: bool,
    pub finish_all: bool,
    pub main: Option<usize>,
}
impl Plan for Parallel {
    fn active(&self, b: &BattleController, a: &AbilityRef) -> bool {
        active(b, a)
    }
    fn period(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        period(b, a, false)
    }
    fn affects(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.ability(a).cast.active || self.check_children && affecting(b, a)
    }
    fn pass_assignments(&self) -> bool {
        true
    }
    fn precast(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let job = jobs(b, a);
        if self.finish_all {
            job.running == 0 && self.main.is_none_or(|i| b.at_precast(&child(b, a, i)))
        } else {
            job.started == job.running
        }
    }
    fn end(&self, b: &mut BattleController, a: &AbilityRef, interrupt: bool, _: bool) {
        for c in children(b, a) {
            if interrupt {
                b.interrupt_ability(&c);
            }
            b.reset_cooldown(&c, false);
        }
    }
    fn start(self: &Arc<Self>, b: &mut BattleController, a: &AbilityRef) -> bool {
        // 3063B50 counts the ready children first, so that one that ends at once is counted too.
        let ready = children(b, a).iter().filter(|c| b.ready(c)).count();
        let job = jobs_mut(b, a);
        (job.started, job.running) = (ready, ready);
        let mut any = false;
        for (i, c) in children(b, a).iter().enumerate() {
            if !b.ready(c) {
                continue;
            }
            if try_child(self, b, a, i) {
                any = true;
                jobs_mut(b, a).selected = Some(i);
            } else {
                let job = jobs_mut(b, a);
                job.running = job.running.saturating_sub(1);
            }
        }
        any
    }
    /// 3064448: finishing siblings re-enters this callback. Only the last one ends the group.
    fn done(
        self: &Arc<Self>,
        b: &mut BattleController,
        a: &AbilityRef,
        (i, _): (usize, &AbilityRef),
        reason: FinishReason,
        reset: bool,
    ) {
        if self.finish_all && self.main.is_none_or(|main| main == i) {
            for c in children(b, a) {
                if b.ability(&c).cast.active {
                    b.finish_cast(&c, reason, reset);
                }
            }
        }
        let job = jobs_mut(b, a);
        job.running = job.running.saturating_sub(1);
        if job.running == 0 {
            b.finish_cast(a, reason, reset);
        }
    }
}

#[derive(Debug)]
pub(crate) struct FirstSucceed {
    pub index: usize,
    pub follow: bool,
}
impl Plan for FirstSucceed {
    fn period(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.cooldown(&child(b, a, self.index))
    }
    fn attack_period(&self) -> bool {
        false
    }
    fn affects(&self, b: &BattleController, a: &AbilityRef) -> bool {
        if let Some(i) = jobs(b, a).selected.filter(|_| self.follow) {
            b.affecting(&child(b, a, i))
        } else {
            b.ability(a).cast.active
        }
    }
    fn start(self: &Arc<Self>, b: &mut BattleController, a: &AbilityRef) -> bool {
        for (i, c) in children(b, a).iter().enumerate() {
            if b.ready(c) && try_child(self, b, a, i) {
                jobs_mut(b, a).selected = Some(i);
                if self.follow {
                    retime(b, a, b.cooldown(c));
                }
                return true;
            }
        }
        false
    }
}

#[derive(Debug)]
pub(crate) struct Selection {
    pub trigger_direct: bool,
    pub input: bool,
}
#[derive(Debug)]
pub(crate) struct Selectable {
    pub burst: Option<(Selection, crate::engine::ability::BuffList)>,
    pub slots: Vec<Selection>,
    pub index: usize,
    pub sequential: bool,
    pub first_changed: bool,
    pub follow: bool,
    pub reset: bool,
    pub reset_cd: bool,
    pub extend: bool,
    pub check_always: bool,
    pub sub_precast: bool,
    pub current_only: bool,
    pub escape_index: Option<usize>,
}
impl Plan for Selectable {
    fn assigned(&self, b: &mut BattleController, a: &AbilityRef) {
        jobs_mut(b, a).burst = self.burst.as_ref().map(|_| self.slots.len());
    }
    fn pass_assignments(&self) -> bool {
        true
    }
    fn follow_cast(&self) -> bool {
        self.follow
    }
    fn end(&self, b: &mut BattleController, a: &AbilityRef, interrupt: bool, clear: bool) {
        if clear {
            for c in children(b, a) {
                b.reset_cooldown(&c, false);
            }
        }
        if interrupt {
            self.interrupt(b, a);
        }
        if jobs_mut(b, a).on_burst.take().is_some() {
            b.interrupt_ability(&child(b, a, self.slots.len()));
        }
    }
    fn period(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.cooldown(&child(b, a, self.index))
    }
    fn attack_period(&self) -> bool {
        false
    }
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        if self.reset {
            for c in children(b, a) {
                b.reset(&c);
            }
        }
    }
    fn reset_children(&self) -> bool {
        self.reset_cd
    }
    fn extend_children(&self) -> bool {
        self.extend
    }
    fn always(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.check_always && slots(b, a).iter().any(|(c, _)| b.always_trigger(c))
    }
    fn precast(&self, b: &BattleController, a: &AbilityRef) -> bool {
        if let Some(i) = jobs(b, a).selected.filter(|_| self.sub_precast) {
            return b.at_precast(&child(b, a, i));
        }
        // 30AC78C.
        b.ability(a).cast.spells == 0
    }
    fn escape(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        self.escape_index
            .map_or(Fp::from(0), |i| b.escape_time(&child(b, a, i)))
    }
    /// 30AC574, and 30E5BBC of the burst, which asks nothing. 30AC658 compares with the ability at
    /// m_curAbilityIndex: one after the other, that is already the next one (30AB6B4).
    fn done(
        self: &Arc<Self>,
        b: &mut BattleController,
        a: &AbilityRef,
        (i, own): (usize, &AbilityRef),
        reason: FinishReason,
        reset: bool,
    ) {
        let job = jobs(b, a);
        let current = match self.sequential {
            true => job.next,
            false => job.selected.unwrap_or(0),
        };
        let burst = i == self.slots.len();
        if !self.current_only || burst || *own == child(b, a, current) {
            b.finish_cast(a, reason, reset);
        }
    }
    fn start(self: &Arc<Self>, b: &mut BattleController, a: &AbilityRef) -> bool {
        let job = jobs(b, a);
        let (direct, first, last, input) = (job.direct, job.first, job.selected, job.target);
        if let Some((config, buffs)) = self.burst.as_ref().filter(|_| job.on_burst.is_some()) {
            let id = b.ability_owner(a);
            for buff in buffs.iter() {
                b.give_ability_buff(a, id, buff);
            }
            let i = self.slots.len();
            let (c, t) = b.ability(a).children[i].clone();
            if !b.ready(&c)
                || config.trigger_direct && !t.is_some_and(|t| b.search_trigger(&t, true))
            {
                return false;
            }
            // 30E5DAC: even the targeted overload casts the burst directly.
            jobs_mut(b, a).selected = Some(i);
            return b.cast_direct(&c, Some(callback(self, a, i)), first);
        }
        let indices = if self.sequential {
            job.next..job.next + 1
        } else {
            0..self.slots.len()
        };
        for i in indices {
            let (c, trigger) = b.ability(a).children[i].clone();
            if !b.ready(&c) {
                continue;
            }
            let config = &self.slots[i];
            let first = first || self.first_changed && last != Some(i);
            let cb = Some(callback(self, a, i));
            let success = if direct && !config.trigger_direct {
                b.cast_direct(&c, cb, first)
            } else {
                let Some(t) = trigger else {
                    continue;
                };
                if !b.search_trigger(&t, true) {
                    continue;
                }
                let target = input
                    .and_then(|p| p.lock(b))
                    .filter(|&id| config.input && b.alive(id))
                    .or_else(|| b.trigger_target(&t).filter(|&id| b.alive(id)));
                b.cast_on(&c, target, cb, first)
            };
            if success {
                let job = jobs_mut(b, a);
                job.selected = Some(i);
                job.next = (i + 1) % self.slots.len();
                return true;
            }
        }
        false
    }
}

#[derive(Debug)]
pub(crate) enum Draw {
    Loop,
    Weighted(Vec<String>),
    All,
    Different,
    Uniform,
}
#[derive(Debug)]
pub(crate) struct Random {
    pub index: usize,
    pub draw: Draw,
}
impl Random {
    /// 3066B6C. Even the first attack excludes a recorded predecessor; LOOP increments first.
    fn pick(&self, b: &mut BattleController, a: &AbilityRef) -> Option<usize> {
        let job = jobs(b, a);
        let n = job.limit;
        if n == 0 {
            return None;
        }
        match &self.draw {
            Draw::Loop => {
                let i = (job.next + 1) % n;
                jobs_mut(b, a).next = i;
                Some(i)
            }
            Draw::Weighted(_) => {
                let weights = job.weights.clone();
                b.random_imp().uniform_with_weight(&weights)
            }
            Draw::All => {
                if job.pool.is_empty() {
                    jobs_mut(b, a).pool = (0..n).collect();
                }
                let pool = jobs(b, a).pool.clone();
                let i = *b.random_imp().uniform(&pool)?; // 3066134
                jobs_mut(b, a).pool.retain(|&left| left != i);
                Some(i)
            }
            Draw::Different => {
                // 30663C0: exclude every alias of the previous ability, not its slot.
                let children = &b.ability(a).children;
                let candidates = (0..n)
                    .filter(|&i| {
                        job.selected
                            .is_none_or(|last| children[i].0 != children[last].0)
                    })
                    .collect::<Vec<_>>();
                b.random_imp().uniform(&candidates).copied()
            }
            Draw::Uniform => Some(b.random_imp().range_int(0, n as i32) as usize),
        }
    }
}
impl Plan for Random {
    fn share_board(&self) -> bool {
        true
    }
    fn period(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.cooldown(&child(b, a, self.index))
    }
    fn assigned(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Draw::Weighted(keys) = &self.draw {
            let board = b.board(Some(&b.ability(a).board));
            let weights = keys
                .iter()
                .map(|key| {
                    board
                        .number(if key.is_empty() { "prob" } else { key })
                        .unwrap_or(1.)
                })
                .collect();
            jobs_mut(b, a).weights = weights;
        }
    }
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        jobs_mut(b, a).next = 0; // 3065714
        let count = slots(b, a).len();
        let limit = b
            .board(Some(&b.ability(a).board))
            .int("random_range_num")
            .filter(|&v| v > 0)
            .map_or(count, |v| count.min(v as usize));
        jobs_mut(b, a).limit = limit;
    }
    fn start(self: &Arc<Self>, b: &mut BattleController, a: &AbilityRef) -> bool {
        let Some(i) = self.pick(b, a) else {
            return false;
        };
        if !matches!(self.draw, Draw::Loop | Draw::All) {
            jobs_mut(b, a).selected = Some(i);
        }
        b.ready(&child(b, a, i)) && try_child(self, b, a, i)
    }
    fn before_interrupt(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(i) = jobs(b, a).selected {
            let c = child(b, a, i);
            if b.ability(&c).cast.active {
                b.interrupt_ability(&c);
            }
        }
    }
}
