//! A trait stores the charge across mode changes. Only the selected reactor fires it.
use super::group::children;
use super::hit::original_scale;
use super::ranged::{Ranged, RangedKind, Shooting, track};
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, Scaling};
use crate::engine::{
    BattleController as Battle, BlackboardValue, Fp, InstanceId, ObjectPtr, Routine, Validator,
    wait_for_fixed_seconds,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Aim, Assignment, Effects, FinishReason, Finished, MountKind,
    ProjectileData, States,
};
use std::sync::Arc;

#[derive(Clone, Default)]
struct Counter {
    times: i32,
    max: i32,
    charging: bool,
    group: Option<AbilityRef>,
    active: Option<AbilityRef>,
    extra: Option<Extra>,
}
#[derive(Clone, Default)]
struct Extra {
    times: i32,
    max: i32,
    sync: Option<AbilityRef>,
    target: Option<ObjectPtr>,
}
#[derive(Clone, Copy, Default)]
struct Saved(i32, i32);

#[derive(Debug)]
pub(super) struct ExGroup;
impl AbilityClass for ExGroup {
    fn init_state(&self, own: &mut States) {
        own.add(Saved::default());
    }
    fn ready(&self, _: &Battle, _: &AbilityRef) -> bool {
        true
    }
    fn cooldown(&self, _: &Battle, _: &AbilityRef) -> Fp {
        Fp::from(0)
    }
    // 30608E8: this group only synchronizes on detach/attach, not on each charge.
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        b.common_set_ability_data(a, id, data);
        *b.ability_mut(a).own.get_mut::<Saved>() = Saved::default();
        for child in children(b, a) {
            b.give_ability(&child, id, data);
            counter_mut(b, &child).extra.as_mut().unwrap().sync = Some(a.clone());
        }
    }
    // 30613C8 / 30614B4
    fn wait_predelay(&self, _: &mut Battle, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn wait_postdelay(&self, _: &mut Battle, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
}

// 3026424: 3055ABC spends one ex shot before touching the ordinary reserve.
pub(super) fn consume_charge_times(b: &mut Battle, a: &AbilityRef) -> bool {
    let Some(state) = b.ability_mut(a).own.find_mut::<Counter>() else {
        return false;
    };
    let Some(extra) = &mut state.extra else {
        return false;
    };
    if extra.times > 0 {
        extra.times -= 1;
    } else if state.times > 0 {
        state.times -= 1;
    } else {
        return false;
    }
    true
}
/// ChargeRangedAttack::GetChargeTimes (3022B84), ExChargeRangedAttack::GetExChargeTimes (302693C),
/// MultiChargeRangedAttack::GetChargeTimes (302D5EC), AbilityChargeableGroup::GetChargeTimes (305F30C),
/// AbilityExChargeGroup::GetChargeTimes (3060A10) / GetExChargeTimes (3060C28).
pub(crate) fn charge_times(b: &Battle, a: &AbilityRef, ex: bool) -> Option<i32> {
    let own = &b.ability(a).own;
    if own.find::<Saved>().is_some() {
        let Some(child) = children(b, a).into_iter().find(|c| b.ability(c).attached) else {
            return Some(0);
        };
        return charge_times(b, &child, ex);
    }
    if let Some(state) = own.find::<Counter>() {
        return if ex {
            state.extra.as_ref().map(|e| e.times)
        } else {
            Some(state.times)
        };
    }
    if !ex && own.find::<Charging>().is_some() {
        return Some(-1);
    }
    None
}
fn counter<'a>(b: &'a Battle, a: &AbilityRef) -> &'a Counter {
    b.ability(a).own.get()
}
fn counter_mut<'a>(b: &'a mut Battle, a: &AbilityRef) -> &'a mut Counter {
    b.ability_mut(a).own.get_mut()
}
// 305E230, 3022124. Resetting the count does not disconnect a reactor from its counter.
fn assign(b: &mut Battle, a: &AbilityRef, max: i32) {
    let max = b
        .board(Some(&b.ability(a).board))
        .int("times")
        .unwrap_or(max);
    let state = counter_mut(b, a);
    state.times = 0;
    state.max = max;
}
// 30226A8, 305EDF4: only the group clamps the assigned count.
fn set_times(b: &mut Battle, a: &AbilityRef, times: i32) {
    counter_mut(b, a).times = times;
    if let Some(group) = counter(b, a).group.clone() {
        let state = counter_mut(b, &group);
        state.times = times.max(0).min(state.max);
    }
}

// 305E920
fn tell_group(b: &mut Battle, a: &AbilityRef, target: Option<InstanceId>) {
    if let Some(group) = counter(b, a).group.clone() {
        b.behaviours(&group, |b, c, i| c.cast_on_target(b, &group, i, target));
    }
}

#[derive(Debug)]
pub(super) struct Group {
    pub max: i32,
    pub feed: bool,
    pub attach: bool,
}
impl AbilityClass for Group {
    fn init_state(&self, own: &mut States) {
        own.add(Counter::default());
    }
    fn ready(&self, _: &Battle, _: &AbilityRef) -> bool {
        true
    }
    fn cooldown(&self, _: &Battle, _: &AbilityRef) -> Fp {
        Fp::from(0)
    }
    // 305E154: unlike the sequence groups, the child's signal has no suffix.
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        b.common_set_ability_data(a, id, data);
        assign(b, a, self.max);
        if self.feed {
            for c in children(b, a) {
                if b.ability(&c).own.find::<Counter>().is_some() {
                    counter_mut(b, &c).group = Some(a.clone());
                    b.give_ability(&c, id, data);
                }
            }
        }
    }
    // 305E3BC, 305E49C
    fn attach(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, dummy: bool) {
        b.common_attach(a, id, dummy);
        if self.attach {
            for c in children(b, a) {
                b.attach_ability(&c, id, dummy);
            }
        }
    }
    fn detach(&self, b: &mut Battle, a: &AbilityRef) {
        b.common_detach(a);
        if self.attach {
            for c in children(b, a) {
                b.detach_ability(&c);
            }
        }
    }
    // 305E560: the group itself starts even if the child has no shots.
    fn cast_on(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        b.standard_cast_on(a, target, once.clone(), first);
        let Some(child) = counter(b, a).active.clone() else {
            return false;
        };
        set_times(b, &child, counter(b, a).times);
        b.cast_on(&child, target, once, first)
    }
    // 30604C4, 30605D8: one sharedWaitForFixedUpdate each.
    fn wait_predelay(&self, _: &mut Battle, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn wait_postdelay(&self, _: &mut Battle, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
}

#[derive(Debug)]
pub(super) struct ExtraShot {
    pub points: Vec<MountKind>,
    pub shot: Arc<ProjectileData>,
    pub max: i32,
    pub force: bool,
    pub refresh: bool,
    pub check: Option<Validator>,
}
impl ExtraShot {
    // 3025E58: a missing validator never qualifies a target.
    fn valid(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId) -> bool {
        self.check
            .as_ref()
            .is_some_and(|v| b.validator_takes(v, a, id, false))
    }
    fn limit(&self, b: &Battle, a: &AbilityRef) -> i32 {
        b.board(Some(&b.ability(a).board))
            .int("times_2")
            .unwrap_or(self.max)
    }
}
#[derive(Debug)]
pub(super) struct Stored {
    pub points: Vec<MountKind>,
    pub extra: Option<ExtraShot>,
    /// `_mergeProjectileKey` of a MergeableChargeRangeAttack that fires by itself.
    pub merged: Option<Arc<ProjectileData>>,
}
fn fire(b: &mut Battle, a: &AbilityRef, target: Aim, mount: MountKind, data: &Arc<ProjectileData>) {
    if let Some(id) = b.launch(Launch {
        data,
        from: Origin::Ability(a.clone()),
        start: b.aim_at(b.ability_owner(a), mount),
        target,
    }) {
        track(b, a, id);
        if let Some(graphic) = b.shot(id).graphic.lock(b) {
            track(b, a, graphic);
        }
    }
}
// 3022300 / 302603C: both volleys append to the ranged list, including fake projectiles.
fn volley(
    b: &mut Battle,
    a: &AbilityRef,
    target: Aim,
    points: &[MountKind],
    data: &Arc<ProjectileData>,
    count: fn(&Counter) -> i32,
) -> bool {
    if count(counter(b, a)) > points.len() as i32 {
        return false;
    }
    for (i, &mount) in points.iter().enumerate() {
        if i as i32 >= count(counter(b, a)) {
            break;
        }
        fire(b, a, target, mount, data);
    }
    true
}
impl RangedKind for Stored {
    fn create(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        // 302A7B4: more shots than mounts fire nothing and keep the reserve.
        if let Some(shot) = &self.merged {
            let (times, size) = (counter(b, a).times, b.ability(a).own.get::<Merging>().size);
            let merged = times / size;
            let count = usize::try_from(times % size + merged).unwrap_or_default();
            if let Some(points) = self.points.get(..count) {
                for (i, &mount) in (0..).zip(points) {
                    let whole = i < merged;
                    b.ability_mut(a).own.get_mut::<Merging>().whole = whole;
                    fire(b, a, target, mount, if whole { shot } else { &own.shot });
                }
                set_times(b, a, 0);
            }
            return None;
        }
        if volley(b, a, target, &self.points, &own.shot, |c| c.times) {
            set_times(b, a, 0);
        }
        let extra = self.extra.as_ref()?;
        let id = counter(b, a).extra.as_ref()?.target?.lock(b)?;
        if extra.valid(b, a, id)
            && volley(b, a, target, &extra.points, &extra.shot, |c| {
                c.extra.as_ref().unwrap().times
            })
        {
            counter_mut(b, a).extra.as_mut()?.times = 0;
        }
        None
    }
}
#[derive(Debug)]
pub(super) struct Reactor {
    pub base: Ranged<Stored>,
    pub max: i32,
}
impl AbilityClass for Reactor {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Counter::default());
    }
    fn ready(&self, _: &Battle, _: &AbilityRef) -> bool {
        true
    }
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, id, data);
        assign(b, a, self.max);
        // 3025858: validator receives the assignment, capacities use the projected board.
        if let Some(ex) = &self.base.kind.extra {
            if let Some(check) = &ex.check {
                check.set_data(&data.board, &mut b.ability_mut(a).validators);
            }
            let mut max = ex.limit(b, a);
            let state = counter_mut(b, a);
            if ex.force {
                max += state.max;
                state.max = 0;
            }
            let extra = state.extra.get_or_insert_default();
            extra.max = max;
            extra.times = 0;
        }
    }
    // 3025A88: spill each pool's excess into the other, then clamp again.
    fn attached(&self, b: &mut Battle, a: &AbilityRef) {
        if let Some(group) = counter(b, a).extra.as_ref().and_then(|e| e.sync.clone()) {
            let ex = self.base.kind.extra.as_ref().unwrap();
            if ex.refresh {
                b.ability_mut(a).board = b.ability(&group).board.clone();
                counter_mut(b, a).extra.as_mut().unwrap().max = ex.limit(b, a);
            }
            let Saved(normal, bonus) = *b.ability(&group).own.get();
            let state = counter_mut(b, a);
            let extra = state.extra.as_mut().unwrap();
            let keep = normal.min(state.max);
            let keep_ex = bonus.min(extra.max);
            state.times = (keep + (bonus - keep_ex)).min(state.max);
            extra.times = (keep_ex + (normal - keep)).min(extra.max);
        }
        self.base.attached(b, a);
    }
    // 3025C80: the base detach runs before the transfer.
    fn detached(&self, b: &mut Battle, a: &AbilityRef) {
        self.base.detached(b, a);
        let state = counter_mut(b, a);
        let Some(extra) = &mut state.extra else {
            return;
        };
        if let Some(group) = extra.sync.clone() {
            let saved = Saved(state.times, extra.times);
            state.times = 0;
            extra.times = 0;
            *b.ability_mut(&group).own.get_mut() = saved;
        }
    }
    // 3022184 / 3025D64: never take the parent's callback.
    fn cast_on(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: Option<Finished>,
        first: bool,
    ) -> bool {
        let state = counter(b, a);
        let fire = state.charging
            || state.times > 0
            || state.extra.as_ref().is_some_and(|e| e.times > 0)
                && self
                    .base
                    .kind
                    .extra
                    .as_ref()
                    .is_some_and(|ex| target.is_some_and(|id| ex.valid(b, a, id)));
        fire && self.base.cast_on(b, a, target, None, first)
    }
    // 3023330
    fn cast_on_target(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        // 3026000: keep the actual cast target, not the projectile destination.
        if self.base.kind.extra.is_some() {
            counter_mut(b, a).extra.as_mut().unwrap().target =
                target.map(|id| ObjectPtr::new(b, id));
        }
        self.base.cast_on_target(b, a, target, effects);
        tell_group(b, a, target);
    }
    // 30235DC
    fn wait_postdelay(&self, _: &mut Battle, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
}

#[derive(Clone, Default)]
struct Merging {
    size: i32,
    hits: i32,
    /// m_isMergedSpell, of the shot that is made now.
    whole: bool,
}
/// MergeableChargeRangeAttack: every full `size` of the reserve flies as one merged shot, before the rest.
#[derive(Debug)]
pub(super) struct Mergeable {
    pub base: Reactor,
    pub size: i32,
    pub hits: i32,
    pub hits_key: String,
    pub buffs: BuffList,
    /// `_baseAbility` with `_onlyAssignChargeCntToBaseAbility`: only this one learns the reserve, nothing flies.
    pub assigns: Option<i64>,
}
impl AbilityClass for Mergeable {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Merging::default());
    }
    // 302A054
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, id, data);
        let board = b.board(Some(&b.ability(a).board));
        let state = Merging {
            size: board.int("merge_cnt").unwrap_or(self.size).max(1),
            hits: board.int(&self.hits_key).unwrap_or(self.hits),
            whole: false,
        };
        *b.ability_mut(a).own.get_mut() = state;
    }
    // 302A18C
    fn cast_start(&self, b: &mut Battle, a: &AbilityRef) {
        b.ability_mut(a).own.get_mut::<Merging>().whole = false;
        self.base.cast_start(b, a);
    }
    // 302A200, 302A2F0: before the base asks whether there is anything to fire.
    fn cast_on(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        if let Some(path) = self.assigns {
            let times = counter(b, a).times;
            let own = b.ability(a).own.get::<Merging>();
            let hits = times % own.size + times / own.size * own.hits + 1;
            let parts = &b.unit(b.ability_owner(a)).parts;
            let main = parts.iter().find(|p| b.ability(p).path == path);
            let board = b.ability(main.expect("checked on load")).board.clone();
            b.write(
                Some(&board),
                "hit_times",
                BlackboardValue::Number(hits as f32),
            );
        }
        self.base.cast_on(b, a, target, once, first)
    }
    // 302A3E4
    fn cast_on_target(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        if self.assigns.is_none() {
            return self.base.cast_on_target(b, a, target, effects);
        }
        tell_group(b, a, target);
        set_times(b, a, 0);
    }
    // 302A638
    fn shot_actions(&self, b: &mut Battle, a: &AbilityRef, event: u8) -> Option<ActionList> {
        if event == 0 {
            let own = b.ability(a).own.get::<Merging>();
            let (scale, overwrite) = if own.whole {
                (Some(Fp::from(own.size)), false)
            } else {
                (original_scale(b, a), true)
            };
            if let Some(scale) = scale {
                let how = Scaling {
                    overwrite,
                    ..Scaling::default()
                };
                b.scale_shot(a, scale, how);
            }
        }
        self.base.shot_actions(b, a, event)
    }
    // 302A730
    fn active_buffs(&self, b: &Battle, a: &AbilityRef) -> BuffList {
        if b.ability(a).own.get::<Merging>().whole {
            self.buffs.clone()
        } else {
            self.base.active_buffs(b, a)
        }
    }
}

#[derive(Clone, Default)]
struct Charging {
    now: bool,
    /// The place of the reactor in the group of the trait.
    slot: Option<usize>,
}
#[derive(Debug)]
pub(super) struct MainShot;
impl RangedKind for MainShot {
    // 302D014
    fn create(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        if b.ability(a).own.get::<Charging>().now {
            return None;
        }
        own.create(b, a, &own.shot, target)
    }
}
#[derive(Debug)]
pub(super) struct Multi {
    pub base: Ranged<MainShot>,
    pub slot: Option<usize>,
    pub attach: bool,
    pub keys: [Arc<str>; 3],
}
// 302C340, 305EEC0, 3026774 (the separate ex bit only drives visuals).
fn charging(b: &mut Battle, a: &AbilityRef, root: &AbilityRef, value: bool) {
    b.ability_mut(a).own.get_mut::<Charging>().now = value;
    counter_mut(b, root).charging = value;
    if let Some(child) = counter(b, root).active.clone() {
        counter_mut(b, &child).charging = value;
    }
}
// 305F054, 3022A54
fn event(b: &mut Battle, root: &AbilityRef, ev: AbilityEvent) {
    b.ability_event(root, ev);
    if let Some(child) = counter(b, root).active.clone() {
        b.ability_event(&child, ev);
    }
}
// 305F1D0
fn select(b: &mut Battle, root: &AbilityRef, next: Option<AbilityRef>) {
    if let Some(old) = counter(b, root).active.clone() {
        b.interrupt_ability(&old);
    }
    counter_mut(b, root).active = next;
}
// 302C288 / 302C4DC: a sync group is not _chargeableGroup. Address its child directly.
fn links(b: &Battle, a: &AbilityRef) -> (AbilityRef, AbilityRef) {
    let root = b
        .own_trait_ability(b.ability_owner(a))
        .expect("validated charge trait");
    let slot = b.ability(a).own.get::<Charging>().slot;
    let child = slot.map_or_else(|| root.clone(), |i| b.ability(&root).children[i].0.clone());
    if b.ability(&root).own.find::<Saved>().is_some() {
        (child.clone(), child)
    } else {
        (root, child)
    }
}
/// Of the reactor of a MultiChargeRangedAttack: GetIsChargeAction 3022DE4 and GetCounterChargeTime 3022BEC.
pub(crate) fn reserve(b: &Battle, a: &AbilityRef) -> Option<(bool, i32)> {
    b.ability(a).own.find::<Charging>()?;
    let own = counter(b, &links(b, a).1);
    let store = own.group.as_ref().map_or(own, |group| counter(b, group));
    Some((own.charging, store.times))
}
impl AbilityClass for Multi {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Charging {
            now: false,
            slot: self.slot,
        });
    }
    // 302BF84, 302C05C
    fn attached(&self, b: &mut Battle, a: &AbilityRef) {
        self.base.attached(b, a);
        let (root, child) = links(b, a);
        if self.attach {
            b.attach_ability(&child, b.ability_owner(a), false);
        }
        b.charge_scale(&child, original_scale(b, a));
        if child != root {
            select(b, &root, Some(child));
        }
    }
    fn detached(&self, b: &mut Battle, a: &AbilityRef) {
        self.base.detached(b, a);
        let (root, child) = links(b, a);
        b.interrupt_ability(&child);
        b.charge_scale(&child, None);
        if self.attach {
            b.detach_ability(&child);
        }
        if child != root {
            select(b, &root, None);
        }
    }
    // 302D654, 302C420, 305ECFC, 3022960
    fn always_trigger(&self, b: &Battle, a: &AbilityRef) -> bool {
        // 3026828
        let state = counter(b, &links(b, a).0);
        state.times < state.max || state.extra.as_ref().is_some_and(|e| e.times < e.max)
    }
    // 302C150
    fn cast_on(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        mut target: Option<InstanceId>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        let (root, _) = links(b, a);
        charging(b, a, &root, false);
        if target.is_none() && b.ready(a) {
            if !self.always_trigger(b, a) {
                return false;
            }
            charging(b, a, &root, true);
            target = b.ability(a).owner.lock(b);
            event(b, &root, AbilityEvent::CastStart);
        } else {
            b.cast_on(&root, target, once.clone(), first);
        }
        self.base.cast_on(b, a, target, once, first)
    }
    // 302C4E4, 305ED70, 30228F0
    fn cast_on_target(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        if b.ability(a).own.get::<Charging>().now {
            let (root, _) = links(b, a);
            event(b, &root, AbilityEvent::SpellOn);
            // 30266CC: fill ordinary shots first.
            let state = counter_mut(b, &root);
            if let Some(extra) = state.extra.as_mut().filter(|_| state.times >= state.max) {
                extra.times += 1;
            } else {
                state.times += 1;
            }
        }
        self.base.cast_on_target(b, a, target, effects);
    }
    // 302CE6C, 305E78C, 3022ADC
    fn cast_end(&self, b: &mut Battle, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        let (root, _) = links(b, a);
        if b.ability(a).own.get::<Charging>().now {
            charging(b, a, &root, false);
        } else {
            b.finish_cast(&root, reason, false);
            if let Some(child) = counter(b, &root).active.clone() {
                b.finish_cast(&child, reason, false);
            }
        }
    }
    // 302D478: same directional tests as Animated, only the keys change.
    fn anim_key(&self, b: &Battle, a: &AbilityRef) -> Option<Arc<str>> {
        if !b.ability(a).own.get::<Charging>().now {
            return self.base.anim_key(b, a);
        }
        let mut anim = self.base.base.base.clone();
        anim.keys.clone_from(&self.keys);
        anim.anim_key(b, a)
    }
}
