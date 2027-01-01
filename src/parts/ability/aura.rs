//! Contact auras recheck failures, a random one draws whom it affects. Global auras instead subscribe to the unit
//! table.
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffId, CoroutineId, Fp, InstanceId, Listener, ObjectPtr,
    PeriodicTimer, TargetOptions, UnitEvent, Validator,
};
use crate::entity::{AbilityPtr, AbilityRef, Assignment, Dictionary, States};
use crate::sort::legacy_sort;
use std::sync::Arc;

pub(crate) mod non_physics;
pub(crate) mod tiles;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SelfOption {
    Default,
    Include,
    Exclude,
}
#[derive(Clone, Debug)]
pub(crate) struct Grants {
    pub buffs: BuffList,
    pub check: Validator,
    pub own: SelfOption,
    pub remove: bool,
}
type Recipients = Dictionary<ObjectPtr, Vec<BuffId>>;
fn recipients<'a>(b: &'a BattleController, a: &AbilityRef) -> &'a Recipients {
    b.ability(a).own.get::<Recipients>()
}
fn contains(b: &BattleController, a: &AbilityRef, p: ObjectPtr) -> bool {
    recipients(b, a).get(&p).is_some()
}
fn take(b: &mut BattleController, a: &AbilityRef, p: ObjectPtr, remove: bool) {
    // 307148C–14C4, 307F12C–F15C: the slot stays occupied while the buffs come off.
    if remove && p.lock(b).is_some() {
        if let Some(buffs) = recipients(b, a).get(&p).cloned() {
            for buff in buffs {
                b.remove_buff(buff);
            }
        }
    }
    let state = &mut b.ability_mut(a).own;
    state.get_mut::<Recipients>().remove(&p);
    if let Some(watch) = state.find_mut::<Watching>() {
        watch.targets.retain(|&target| target != p);
    }
}
impl Grants {
    fn grant(&self, b: &mut BattleController, a: &AbilityRef, target: InstanceId) -> bool {
        !contains(b, a, ObjectPtr::new(b, target)) && self.give(b, a, target)
    }
    /// Whether it counts as one more of the affected (DealTargetTouched 3070E9C). Of one that it gives to again, only
    /// the last buffs are known (3083458).
    fn give(&self, b: &mut BattleController, a: &AbilityRef, target: InstanceId) -> bool {
        let p = ObjectPtr::new(b, target);
        if self.own == SelfOption::Exclude && b.ability(a).owner == p {
            return false;
        }
        // 3073F88: one that names its host as the source gives nothing without it, but knows the target.
        let own = b.ability(a);
        let source = match own.own.find::<Host>() {
            Some(Host(host)) => host.and_then(|host| host.lock(b)),
            None => own.owner.lock(b),
        };
        let given = own.own.find::<Host>().is_none() || source.is_some();
        // 30712B4–12FC, 307F4F4–F594: publish only after AddBuffsToIdList.
        let (board, by) = (own.board.clone(), AbilityPtr::new(b, a));
        let buffs = self.buffs.iter().filter(|_| given);
        let buffs = buffs
            .filter_map(|data| {
                b.new_buff_from_boards(target, source, data, &board, None, Some(&by))
            })
            .collect();
        let state = &mut b.ability_mut(a).own;
        state.get_mut::<Recipients>().set(p, buffs);
        if let Some(watch) = state.find_mut::<Watching>() {
            watch.targets.push(p);
        }
        true
    }
    /// 307E114: it knows them until all have been asked (307E788).
    fn clear(&self, b: &mut BattleController, a: &AbilityRef, reborn: bool, by_key: bool) {
        let given = recipients(b, a).iter().map(|(ptr, _)| *ptr);
        for ptr in given.filter(|_| self.remove).collect::<Vec<_>>() {
            let Some((id, buffs)) = ptr.lock(b).zip(recipients(b, a).get(&ptr).cloned()) else {
                continue;
            };
            if !(b.alive_or_dying(id) || reborn && b.alive_or_reborn(id)) {
                continue;
            }
            if by_key {
                for data in self.buffs.iter() {
                    b.remove_one_buff(id, &data.key, false);
                }
            } else {
                for buff in buffs {
                    b.remove_buff(buff);
                }
            }
        }
        let state = &mut b.ability_mut(a).own;
        state.get_mut::<Recipients>().clear();
        state.get_mut::<Watching>().targets.clear();
    }
}

#[derive(Debug)]
pub(crate) struct Aura {
    pub grants: Grants,
    pub leave: bool,
    pub once: bool,
    pub fake_death: bool,
    pub real_check: bool,
}
#[derive(Clone, Default)]
struct Overlaps {
    ticks: u8,
    /// RealCheck's m_effectTargets (307362C) is independent of the grants made at attachment.
    checked: Vec<(ObjectPtr, bool)>,
    seen: Vec<ObjectPtr>,
}
impl Aura {
    /// 30710A8. After the layer gate, the validator ignores side (3070028).
    fn enter(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: InstanceId,
        effective: bool,
    ) -> bool {
        let owner = b.ability_owner(a);
        if !b.alive(owner) || !b.alive(target) {
            return false;
        }
        let ptr = ObjectPtr::new(b, target);
        let v = &self.grants.check;
        if !b.aura_tile_eligible(a, target) || !b.validator_takes(v, a, target, true) {
            return false;
        }
        if effective {
            return true;
        }
        if self.once {
            let seen = &mut b.ability_mut(a).own.get_mut::<Overlaps>().seen;
            if seen.contains(&ptr) {
                return false;
            }
            seen.push(ptr);
        }
        if b.ability(a).own.find::<Batch>().is_some() {
            self.grants.draw(b, a, target);
        } else {
            // 30712FC replaces even the owner's attachment entry. RandomAura checks it in draw.
            self.grants.give(b, a, target);
        }
        true
    }
    fn exit(&self, b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
        // 3071414 precedes both DealTargetLeft and the dictionary removal.
        if b.alive_or_dying(target) {
            take(b, a, ObjectPtr::new(b, target), self.leave);
        }
    }
}
#[derive(Clone, Default)]
struct AuraMask(u8);

/// 3071FB8, 2B53E38: exact converted mask, not just membership of one side.
pub(in crate::parts) fn restart(
    b: &mut BattleController,
    a: &AbilityRef,
    owner: InstanceId,
    side: u8,
) {
    let ability = b.ability(a);
    if ability.attached
        && ability
            .own
            .find::<AuraMask>()
            .is_some_and(|mask| mask.0 == side)
    {
        let range = ability.collider.clone().expect("an aura has a range");
        b.aura_colliders(owner, &range, true, false);
    }
}

impl AbilityClass for Aura {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, state: &mut States) {
        state.add(Recipients::default());
        state.add(Overlaps::default());
        state.add(AuraMask::default());
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        b.set_validator(a, &self.grants.check);
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        b.reset_range(&range, &data.range, &b.targeting(a).board);
        b.aura_colliders(owner, &range, b.ability(a).attached, true);
    }
    fn extend_updated(&self, b: &mut BattleController, a: &AbilityRef, value: Fp) {
        b.extend_selector_range(a, value); // 3070E3C, before the range on the aura itself.
        if let Some(range) = b.ability(a).collider.clone() {
            b.extend_range(&range, value, false);
        }
    }
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        b.watch_range(a, owner, &range);
        Passive.attach(b, a, owner, dummy);
        // 307018C–1A0: bind once per attachment, before reactivating the colliders.
        let options = TargetOptions::bind(self.grants.check.options.clone(), b, owner);
        b.ability_mut(a).own.get_mut::<AuraMask>().0 = options.side_mask;
        b.aura_colliders(owner, &range, true, false);
        *b.ability_mut(a).own.get_mut::<Overlaps>() = Overlaps::default();
        // 307035C: INCLUDE on attachment bypasses the advanced validator, not motion or category.
        if self.grants.own == SelfOption::Include
            && b.unit(owner).in_layer_mask(options.side_mask)
            && self.grants.check.options.motion_and_category(b, owner)
        {
            self.grants.grant(b, a, owner);
        }
    }
    /// OnTriggerEnter2D 3071648, OnTriggerExit2D 3071944.
    fn meets(&self, b: &BattleController, a: &AbilityRef, id: InstanceId, entered: bool) -> bool {
        let owner = b.ability(a).owner.lock(b);
        b.ability(a).attached
            && owner.is_some_and(|owner| {
                (self.fake_death || b.alive(owner))
                    && b.unit(id)
                        .in_layer_mask(b.ability(a).own.get::<AuraMask>().0)
                    && b.unit(owner).map_layer == b.unit(id).map_layer
            })
            && match entered {
                true => b.alive(id),
                false => b.alive_or_dying(id),
            }
    }
    fn contact(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, entered: bool) {
        let ptr = ObjectPtr::new(b, id);
        if entered {
            let valid = self.enter(b, a, id, false);
            if b.ability(a).attached && (self.real_check || !valid) {
                b.ability_mut(a)
                    .own
                    .get_mut::<Overlaps>()
                    .checked
                    .push((ptr, valid));
            }
        } else {
            b.ability_mut(a)
                .own
                .get_mut::<Overlaps>()
                .checked
                .retain(|(p, _)| *p != ptr);
            self.exit(b, a, id);
        }
    }
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let state = b.ability_mut(a).own.get_mut::<Overlaps>();
        state.ticks += 1;
        if state.ticks < 10 {
            return;
        }
        state.ticks = 0;
        let mut check = state.checked.clone();
        if !self.real_check {
            check.reverse();
        }
        for (ptr, effective) in check {
            if !b.ability(a).attached {
                break;
            }
            let Some(id) = ptr.lock(b) else {
                continue; // 30735CC, 30726F0
            };
            let valid = self.enter(b, a, id, effective);
            if effective && !valid {
                self.exit(b, a, id);
            }
            if valid != effective {
                let checked = &mut b.ability_mut(a).own.get_mut::<Overlaps>().checked;
                if !self.real_check {
                    checked.retain(|(p, _)| *p != ptr);
                } else if let Some((_, active)) = checked.iter_mut().find(|(p, _)| *p == ptr) {
                    *active = valid;
                }
            }
        }
    }
    /// 3070838.
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detach(b, a);
        // 307097C–09DC: unlike GlobalAura, this is a live enumerator.
        if self.grants.remove {
            let mut next = recipients(b, a).enumerator();
            while let Some(entry) = next(recipients(b, a)) {
                let Ok((ptr, buffs)) = entry else {
                    let uid = b.ability(a).owner.cached_uid();
                    return b.refuse_enumeration("AuraAbility.DoDetach", uid);
                };
                if ptr.lock(b).is_some_and(|id| b.alive_or_dying(id)) {
                    for buff in buffs {
                        b.remove_buff(buff);
                    }
                }
            }
        }
        b.ability_mut(a).own.get_mut::<Recipients>().clear();
        *b.ability_mut(a).own.get_mut::<Overlaps>() = Overlaps::default();
        b.unwatch_range(a);
    }
}

/// RandomAuraAbility: it affects only so many, whoever leaves again. Those of the first frame with any wait for the
/// next one, which draws among them; a later one comes in at once while there is room.
#[derive(Debug)]
pub(crate) struct Random {
    pub aura: Aura,
    pub most: i32,
}
#[derive(Clone)]
struct Batch {
    most: i32,
    affected: i32,
    /// m_waitForFirstBatch and m_isDuringFirstBatch.
    awaited: bool,
    first: bool,
    /// Each time that one came in, with the UID it had then.
    waiting: Vec<(u32, ObjectPtr)>,
    run: CoroutineId,
}
fn batch<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Batch {
    b.ability_mut(a).own.get_mut()
}
impl Grants {
    /// 30834D8. An owner that is included does not count.
    fn draw(&self, b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
        let ptr = ObjectPtr::new(b, target);
        if self.own == SelfOption::Include && b.ability(a).owner == ptr {
            self.grant(b, a, target);
            return;
        }
        let uid = b.instance_uid(target);
        let state = batch(b, a);
        if state.affected >= state.most {
            return;
        }
        if !state.first {
            let more = i32::from(self.grant(b, a, target));
            batch(b, a).affected += more;
            return;
        }
        state.waiting.push((uid, ptr));
        if std::mem::take(&mut state.awaited) {
            let (me, grants) = (a.clone(), self.clone());
            let host = b.ability(a).host;
            let run = b.invoke_next_fixed_frame(Some(host), move |b| grants.settle(b, &me));
            batch(b, a).run = run;
        }
    }
    /// 3083094: the sort by UID (3083A10) takes the order in which they came out of the draw. Only then does it matter
    /// who is still there.
    fn settle(&self, b: &mut BattleController, a: &AbilityRef) {
        let state = batch(b, a);
        (state.awaited, state.first, state.run) = (false, false, CoroutineId::NULL);
        let mut waiting = std::mem::take(&mut state.waiting);
        legacy_sort(&mut waiting, |l, r| l.0.cmp(&r.0));
        let count = waiting.len();
        b.random_imp().shuffle(&mut waiting, count);
        for (_, ptr) in waiting {
            let state = batch(b, a);
            if state.affected >= state.most {
                break;
            }
            if let Some(id) = ptr.lock(b) {
                let more = i32::from(self.give(b, a, id));
                batch(b, a).affected += more;
            }
        }
    }
}
impl AbilityClass for Random {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.aura)
    }
    fn init_state(&self, state: &mut States) {
        self.aura.init_state(state);
        state.add(Batch {
            most: self.most,
            affected: 0,
            awaited: false,
            first: false,
            waiting: Vec::new(),
            run: CoroutineId::NULL,
        });
    }
    /// 3082F08, before anybody is in the range.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        let state = batch(b, a);
        (state.affected, state.awaited, state.first) = (0, true, true);
        self.aura.attach(b, a, owner, dummy);
    }
    /// 3082F84: those that still wait get theirs before all lose them (3070838).
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        let run = std::mem::replace(&mut batch(b, a).run, CoroutineId::NULL);
        b.stop_battle_coroutine(run);
        b.clear_passives(a);
        self.aura.grants.settle(b, a);
        self.aura.detach(b, a);
    }
}

/// AuraWithHostAsSourceAbility, of a token.
#[derive(Debug)]
pub(crate) struct Hosted(pub Aura);
/// m_host
#[derive(Clone)]
struct Host(Option<ObjectPtr>);
impl AbilityClass for Hosted {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, state: &mut States) {
        self.0.init_state(state);
        state.add(Host(None));
    }
    /// 30740E8: the base attaches first, and an owner without a host keeps the one from before.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        self.0.attach(b, a, owner, dummy);
        if dummy || !b.is_character(owner) {
            return;
        }
        let data = b.character_data(owner);
        if data.is_token() && data.linked != 0 {
            let host = b.first_character(data.linked);
            let host = host.map(|id| ObjectPtr::new(b, id));
            b.ability_mut(a).own.get_mut::<Host>().0 = host;
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct GlobalAura {
    pub grants: Grants,
    pub interval: Option<Fp>,
    pub only_initial: bool,
    pub listen_reborn: bool,
    pub remove_first: bool,
    pub durable: bool,
    pub disappear: bool,
    pub by_key: bool,
    pub include_reborn: bool,
    pub exclude_reborn: bool,
}
#[derive(Clone, Default)]
struct Watching {
    /// 307F094: refresh walks m_targetList backwards, not m_targetMap.
    targets: Vec<ObjectPtr>,
    events: Vec<(BattleEvent, Listener)>,
    timer: Option<PeriodicTimer>,
}
impl GlobalAura {
    fn valid(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        b.alive(id)
            && (!self.exclude_reborn || !b.is_reborning(id))
            && b.validator_takes(&self.grants.check, a, id, false)
    }
    fn deal(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
        if !contains(b, a, ObjectPtr::new(b, id)) && self.valid(b, a, id) {
            self.grants.grant(b, a, id);
        }
    }
    /// 307EF3C: backwards on refresh, unlike the initial forward walk.
    fn refresh(&self, b: &mut BattleController, a: &AbilityRef) {
        let old = b.ability(a).own.get::<Watching>().targets.clone();
        for ptr in old.into_iter().rev() {
            let target = ptr.lock(b);
            if target.is_none_or(|id| !self.valid(b, a, id)) {
                take(b, a, ptr, target.is_some_and(|id| b.alive(id)));
            }
        }
        for id in b.aura_units().into_iter().rev() {
            self.deal(b, a, id);
        }
    }
    fn heard(&self, b: &mut BattleController, a: &AbilityRef, event: BattleEvent, id: InstanceId) {
        let p = ObjectPtr::new(b, id);
        match event {
            BattleEvent::RallypointDead => {
                take(b, a, p, false);
                return;
            }
            _ if self.only_initial && b.ability(a).owner != p => return,
            BattleEvent::RallypointlikeSwitch if self.durable => return,
            BattleEvent::RallypointlikeSwitch => take(b, a, p, true),
            // 307F804 hears all three births (307D944, 307D9B8, 307DACC).
            _ if self.remove_first => take(b, a, p, true),
            _ => {}
        }
        self.deal(b, a, id);
    }
}
impl AbilityClass for GlobalAura {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, state: &mut States) {
        state.add(Recipients::default());
        state.add(Watching::default());
    }
    // 307D57C: ready at assignment; reattaching preserves the remainder.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        b.set_validator(a, &self.grants.check);
        b.ability_mut(a).own.get_mut::<Watching>().timer = self.interval.map(PeriodicTimer::new);
    }
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        Passive.attach(b, a, owner, dummy);
        for id in b.aura_units() {
            self.deal(b, a, id);
        }
        let mut events = vec![
            BattleEvent::UnitBorn,
            BattleEvent::RallypointReborn,
            BattleEvent::RallypointDead,
            BattleEvent::RallypointlikeSwitch,
        ];
        if self.listen_reborn {
            events.push(BattleEvent::UnitReborn);
        }
        for event in events {
            let (me, class) = (a.clone(), self.clone());
            let cb: Listener = Arc::new(move |b, (unit, _)| {
                if let Some(id) = unit {
                    class.heard(b, &me, event, id);
                }
            });
            b.events.listen(event, false, &cb);
            b.ability_mut(a)
                .own
                .get_mut::<Watching>()
                .events
                .push((event, cb));
        }
        if self.disappear {
            let (me, class) = (a.clone(), self.clone());
            let cb: Listener = Arc::new(move |b, (_, given)| match given {
                Arg::On(true) => class
                    .grants
                    .clear(b, &me, class.include_reborn, class.by_key),
                Arg::On(false) => class.refresh(b, &me),
                _ => {}
            });
            b.unit_mut(owner)
                .events
                .listen(UnitEvent::AppearOrDisappear, false, &cb);
            b.ability_mut(a)
                .subscriptions
                .push((UnitEvent::AppearOrDisappear, cb));
        }
    }
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let Some(timer) = &mut b.ability_mut(a).own.get_mut::<Watching>().timer else {
            return;
        };
        if timer.update(dt) {
            timer.restart();
            self.refresh(b, a);
        }
    }
    /// 307DD48
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detach(b, a);
        self.grants.clear(b, a, self.include_reborn, self.by_key);
        for (event, cb) in std::mem::take(&mut b.ability_mut(a).own.get_mut::<Watching>().events) {
            b.events.forget(event, &cb);
        }
    }
}
