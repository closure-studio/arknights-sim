//! A trait stores the charge across mode changes. Only the selected reactor fires it.
use super::group::children;
use super::hit::original_scale;
use super::ranged::{Ranged, RangedKind, Shooting, track};
use crate::engine::ability::AbilityClass;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{BattleController as Battle, Fp, InstanceId, Routine, wait_for_fixed_seconds};
use crate::entity::{
    AbilityEvent, AbilityRef, Aim, Assignment, Effects, FinishReason, Finished, MountKind, States,
};
use std::sync::Arc;

#[derive(Clone, Default)]
struct Counter {
    times: i32,
    max: i32,
    charging: bool,
    group: Option<AbilityRef>,
    active: Option<AbilityRef>,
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
pub(super) struct Stored(pub Vec<MountKind>);
impl RangedKind for Stored {
    // 3022300: all shots enter the ranged list here, not via the single return slot.
    fn create(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        if counter(b, a).times > self.0.len() as i32 {
            return None;
        }
        for (i, &mount) in self.0.iter().enumerate() {
            if i as i32 >= counter(b, a).times {
                break;
            }
            if let Some(id) = b.launch(Launch {
                data: &own.shot,
                from: Origin::Ability(a.clone()),
                start: b.aim_at(b.ability_owner(a), mount),
                target: target.clone(),
            }) {
                track(b, a, id);
                if let Some(graphic) = b.shot(id).graphic.lock(b) {
                    track(b, a, graphic);
                }
            }
        }
        set_times(b, a, 0);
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
    }
    // 3022184: never take the parent's callback.
    fn cast_on(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: Option<Finished>,
        first: bool,
    ) -> bool {
        let state = counter(b, a);
        (state.charging || state.times > 0) && self.base.cast_on(b, a, target, None, first)
    }
    // 3023330, 305E920
    fn cast_on_target(
        &self,
        b: &mut Battle,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        self.base.cast_on_target(b, a, target, effects);
        if let Some(group) = counter(b, a).group.clone() {
            b.behaviours(&group, |b, c, i| c.cast_on_target(b, &group, i, target));
        }
    }
    // 30235DC
    fn wait_postdelay(&self, _: &mut Battle, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
}

#[derive(Clone, Default)]
struct Charging(bool);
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
        if b.ability(a).own.get::<Charging>().0 {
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
fn store(b: &Battle, a: &AbilityRef) -> AbilityRef {
    b.own_trait_ability(b.ability_owner(a))
        .expect("validated charge trait")
}
// 302C340, 305EEC0
fn charging(b: &mut Battle, a: &AbilityRef, value: bool) {
    b.ability_mut(a).own.get_mut::<Charging>().0 = value;
    let root = store(b, a);
    counter_mut(b, &root).charging = value;
    if let Some(child) = counter(b, &root).active.clone() {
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
impl Multi {
    fn reactor(&self, b: &Battle, root: &AbilityRef) -> AbilityRef {
        self.slot
            .map_or_else(|| root.clone(), |i| b.ability(root).children[i].0.clone())
    }
}
impl AbilityClass for Multi {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Charging::default());
    }
    // 302BF84, 302C05C
    fn attached(&self, b: &mut Battle, a: &AbilityRef) {
        self.base.attached(b, a);
        let root = store(b, a);
        let child = self.reactor(b, &root);
        if self.attach {
            b.attach_ability(&child, b.ability_owner(a), false);
        }
        b.charge_scale(&child, original_scale(b, a));
        if self.slot.is_some() {
            select(b, &root, Some(child));
        }
    }
    fn detached(&self, b: &mut Battle, a: &AbilityRef) {
        self.base.detached(b, a);
        let root = store(b, a);
        let child = self.reactor(b, &root);
        b.interrupt_ability(&child);
        b.charge_scale(&child, None);
        if self.attach {
            b.detach_ability(&child);
        }
        if self.slot.is_some() {
            select(b, &root, None);
        }
    }
    // 302D654, 302C420, 305ECFC, 3022960
    fn always_trigger(&self, b: &Battle, a: &AbilityRef) -> bool {
        let state = counter(b, &store(b, a));
        state.times < state.max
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
        charging(b, a, false);
        let root = store(b, a);
        if target.is_none() && b.ready(a) {
            if !self.always_trigger(b, a) {
                return false;
            }
            charging(b, a, true);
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
        if b.ability(a).own.get::<Charging>().0 {
            let root = store(b, a);
            event(b, &root, AbilityEvent::SpellOn);
            counter_mut(b, &root).times += 1;
        }
        self.base.cast_on_target(b, a, target, effects);
    }
    // 302CE6C, 305E78C, 3022ADC
    fn cast_end(&self, b: &mut Battle, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if b.ability(a).own.get::<Charging>().0 {
            charging(b, a, false);
        } else {
            let root = store(b, a);
            b.finish_cast(&root, reason, false);
            if let Some(child) = counter(b, &root).active.clone() {
                b.finish_cast(&child, reason, false);
            }
        }
    }
    // 302D478: same directional tests as Animated, only the keys change.
    fn anim_key(&self, b: &Battle, a: &AbilityRef) -> Option<Arc<str>> {
        if !b.ability(a).own.get::<Charging>().0 {
            return self.base.anim_key(b, a);
        }
        let mut anim = self.base.base.base.clone();
        anim.keys.clone_from(&self.keys);
        anim.anim_key(b, a)
    }
}
