//! CharacterNonPhysicsAuraAbility: it reaches the characters on the attack range of its owner, and asks again at each
//! event that can change who that is. No collider takes part.
use super::*;

#[derive(Clone, Debug)]
pub(crate) struct NonPhysics {
    pub grants: Grants,
    pub interval: Option<Fp>,
    pub listen_reborn: bool,
    pub remove_first: bool,
    pub durable: bool,
    pub by_key: bool,
    pub include_reborn: bool,
    pub exclude_reborn: bool,
}
/// _CheckTargetInRange 307689C: Character.rangeToShow 2B5BD68, that of the mode, else that of the skill.
fn in_range(b: &BattleController, owner: InstanceId, id: InstanceId) -> bool {
    let u = b.unit(owner);
    let display = u.combat.modes.get(u.mode).and_then(|mode| mode.display);
    let shown = display.map(|key| u.selectors[key.0].clone());
    match shown.or_else(|| b.mode_selector(owner)) {
        Some(selector) => {
            let range = b.selector(&selector).range.as_ref();
            range.is_some_and(|range| b.range_holds_target(range, id))
        }
        None => b.attack_contains(owner, b.grid(id).center(), false),
    }
}
fn remove(b: &mut BattleController, a: &AbilityRef, ptr: ObjectPtr) {
    // 307704C.
    let lives = ptr.lock(b).is_some_and(|id| b.alive_or_dying(id));
    take(b, a, ptr, lives);
}
impl NonPhysics {
    /// _VerifyTarget 3076680, then the range.
    fn holds(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return false;
        };
        (!self.exclude_reborn || !b.is_reborning(id))
            && b.validator_takes(&self.grants.check, a, id, false)
            && b.unit(id).map_layer == b.unit(owner).map_layer
            && in_range(b, owner, id)
    }
    /// _DealTarget 30752A4
    fn deal(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
        if b.alive(id)
            && !contains(b, a, ObjectPtr::new(b, id))
            && b.is_character(id)
            && self.holds(b, a, id)
        {
            self.grants.grant(b, a, id);
        }
    }
    fn deal_all(&self, b: &mut BattleController, a: &AbilityRef) {
        for id in b.aura_units() {
            self.deal(b, a, id);
        }
    }
    /// _UpdateTargets 30770C8: backwards through those it knows, forwards through all others.
    fn refresh(&self, b: &mut BattleController, a: &AbilityRef) {
        let known = b.ability(a).own.get::<Watching>().targets.clone();
        for ptr in known.into_iter().rev() {
            match ptr.lock(b).filter(|&id| b.alive(id)) {
                Some(id) if self.holds(b, a, id) => {}
                Some(_) => remove(b, a, ptr),
                // 3077288: whoever is gone keeps what it has.
                None => take(b, a, ptr, false),
            }
        }
        self.deal_all(b, a);
    }
    fn clear(&self, b: &mut BattleController, a: &AbilityRef) {
        // 3075E08: by key it never asks for those that come back.
        let reborn = self.include_reborn && !self.by_key;
        self.grants.clear(b, a, reborn, self.by_key);
    }
    fn heard(&self, b: &mut BattleController, a: &AbilityRef, event: BattleEvent, id: InstanceId) {
        let ptr = ObjectPtr::new(b, id);
        match event {
            // 307778C, 3077ACC
            BattleEvent::UnitFinish | BattleEvent::RallypointDead => take(b, a, ptr, false),
            // 3077E20
            BattleEvent::RangeChanged => {
                if b.ability(a).owner == ptr {
                    self.refresh(b, a);
                }
            }
            // 3077CAC
            BattleEvent::RallypointlikeSwitch => {
                if !self.durable {
                    remove(b, a, ptr);
                    self.deal(b, a, id);
                }
            }
            // 30775C0, 3077958
            _ => {
                if self.remove_first {
                    remove(b, a, ptr);
                }
                self.deal(b, a, id);
            }
        }
    }
}
impl AbilityClass for NonPhysics {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, state: &mut States) {
        state.add(Recipients::default());
        state.add(Watching::default());
    }
    /// 3074974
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
    /// 3074ADC
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        Passive.attach(b, a, owner, dummy);
        self.deal_all(b, a);
        let mut events = vec![
            BattleEvent::UnitBorn,
            BattleEvent::UnitFinish,
            BattleEvent::RallypointReborn,
            BattleEvent::RallypointDead,
            BattleEvent::RallypointlikeSwitch,
            BattleEvent::RangeChanged,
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
            let watch = b.ability_mut(a).own.get_mut::<Watching>();
            watch.events.push((event, cb));
        }
        // 3077F68
        let (me, class) = (a.clone(), self.clone());
        let cb: Listener = Arc::new(move |b, _| {
            class.clear(b, &me);
            class.deal_all(b, &me);
        });
        let layer = UnitEvent::MapLayerChanged;
        b.unit_mut(owner).events.listen(layer, false, &cb);
        b.ability_mut(a).subscriptions.push((layer, cb));
    }
    /// 307807C. The pass at 3078158 is one of online battles.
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
    /// 3075640
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detach(b, a);
        self.clear(b, a);
        for (event, cb) in std::mem::take(&mut b.ability_mut(a).own.get_mut::<Watching>().events) {
            b.events.forget(event, &cb);
        }
    }
}
