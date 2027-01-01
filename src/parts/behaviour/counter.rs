//! AbilityEventCounter (31204D0). A skill queries progress; the counter never ends the skill.
use crate::engine::ability::{BehaviourClass, BuffList};
use crate::engine::{Arg, BattleController, BattleEvent, BlackboardValue, BuffId, Fp};
use crate::entity::{AbilityEvent, AbilityRef, PartState};
use crate::parts::ability::charge;
use std::sync::Arc;

/// BehaviourLink 313F828, TriggerExtraBehaviours 314DDE0 and AbilityBehaviourEventLink 26968F4 forward
/// only OnEvent; the last one only the events that it lists.
#[derive(Debug)]
pub(crate) struct Link {
    pub counters: Vec<i64>,
    pub only: Option<Vec<AbilityEvent>>,
}

impl BehaviourClass for Link {
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if self.only.as_ref().is_some_and(|own| !own.contains(&event)) {
            return;
        }
        for &path in &self.counters {
            let parts = &b.unit(b.ability_owner(a)).parts;
            let Some(host) = parts.iter().find(|p| b.ability(p).path == path).cloned() else {
                continue;
            };
            let i = b.behaviour_index::<Count>(&host).expect("linked counter");
            let linked = b.ability(&host).behaviours[i].class.clone();
            linked.event(b, &host, i, event);
        }
    }
}

#[derive(Debug)]
pub(crate) struct DiscardRemaining {
    pub event: AbilityEvent,
    pub counters: Vec<i64>,
}

impl BehaviourClass for DiscardRemaining {
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if event != self.event {
            return;
        }
        let owner = b.ability_owner(a);
        for &path in &self.counters {
            let parts = &b.unit(owner).parts;
            let Some(host) = parts.iter().find(|p| b.ability(p).path == path).cloned() else {
                continue;
            };
            let Some(i) = b.behaviour_index::<Count>(&host) else {
                continue;
            };
            if b.behaviour::<Count>(&host, i).event != Some(event) {
                continue;
            }
            b.behaviour_mut::<Count>(&host, i).discard(false);
            Count::sync(b, &host, i);
        }
    }
}
#[derive(Debug)]
pub(crate) struct EventCounter {
    pub event: AbilityEvent,
    pub alternate: bool,
    pub maximum: i32,
    pub cost: i32,
    pub repeat: bool,
    pub after_end: bool,
    pub immediate: bool,
    pub attack_finish: bool,
    pub wait_period: bool,
    pub recover_limit: Option<i32>,
}
#[derive(Clone, Default)]
pub(crate) struct Count {
    pub event: Option<AbilityEvent>,
    /// `_remainingCountSharedBBKey` of a [`SharedCounter`].
    shared: Option<Arc<str>>,
    pub used: i32,
    pub maximum: i32,
    pub addition: i32,
    pub recover_limit: Option<i32>,
    recovered: i32,
    pub ready_to_reset: bool,
    pub skip_next: bool,
    pub ignore_until_cast: bool,
    triggered: bool,
    granted: Vec<BuffId>,
    /// m_nextEmitCount and m_nextConsumedCount of a MultiChargeAbilityEventCounter.
    emit: i32,
    consumed: i32,
}
impl Count {
    fn clear_buffs(b: &mut BattleController, a: &AbilityRef, i: usize) {
        let owner = b.ability(a).owner.lock(b);
        for buff in std::mem::take(&mut b.behaviour_mut::<Self>(a, i).granted) {
            if Some(buff.target) == owner {
                b.remove_buff(buff);
            }
        }
    }
    // 312067C / 31220A0: the ability, not the skill, owns these buffs.
    pub(in crate::parts) fn reset_on(b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Self>(a, i).reset();
        Self::clear_buffs(b, a, i);
    }
    /// _SyncPersistedCountToSharedBlackboard 3120800. Only a character has that board (311FB90).
    pub(in crate::parts) fn sync(b: &mut BattleController, a: &AbilityRef, i: usize) {
        let count = b.behaviour::<Self>(a, i);
        let Some(key) = count.shared.clone() else {
            return;
        };
        let left = (count.max_count() - count.used) as f32;
        let owner = b.ability_owner(a);
        if b.is_character(owner) {
            b.shared_data(owner)
                .put(&key, BlackboardValue::Number(left));
        }
    }
    /// _TryRestoreRemainingCountFromSharedBlackboard 31206BC.
    fn restore(b: &mut BattleController, a: &AbilityRef, i: usize) {
        let owner = b.ability_owner(a);
        let count = b.behaviour::<Self>(a, i);
        let left = count
            .shared
            .as_ref()
            .filter(|_| b.is_character(owner))
            .and_then(|key| b.shared(owner).board.int(key));
        if let Some(left) = left.filter(|&left| left != -1) {
            let count = b.behaviour_mut::<Self>(a, i);
            let most = count.maximum.max(0);
            count.used = most - left.clamp(0, most);
        }
    }
    pub fn reset(&mut self) {
        self.ready_to_reset = false;
        self.used = 0;
        self.recovered = 0;
    }
    pub fn discard(&mut self, soft: bool) {
        self.used = self.maximum + self.addition;
        if !soft {
            self.ready_to_reset = true;
        }
    }
    fn recovery_left(&self) -> i32 {
        self.recover_limit.unwrap_or(self.maximum + self.addition) - self.recovered
    }
    /// 3120304.
    pub(in crate::parts) fn can_recover(&self) -> bool {
        self.used >= 1 && self.recovery_left() >= 1 && !self.ready_to_reset
    }
    pub fn recover(&mut self, amount: i32, skip_limit: bool) -> i32 {
        if self.ready_to_reset {
            return 0;
        }
        let mut amount = amount.min(self.used).max(0);
        if !skip_limit {
            amount = amount.min(self.recovery_left().max(0));
            self.recovered += amount;
        }
        self.used -= amount;
        amount
    }
    // 311FD00: the original count is not clamped.
    pub(in crate::parts) fn max_count(&self) -> i32 {
        (self.maximum + self.addition).max(1)
    }
    fn limit(&self) -> Fp {
        Fp::from(self.max_count())
    }
    pub fn progress(&self) -> Fp {
        let n = self.limit();
        ((n - Fp::from(self.used)) / n).clamp(Fp::from(0), Fp::from(1))
    }
    pub fn exhausted(&self, cost: i32) -> bool {
        let p = self.progress();
        p.near(Fp::from(0)) || p.below(Fp::from(cost) / self.limit())
    }
}
#[derive(Debug)]
pub(crate) struct BuffCounter {
    pub base: EventCounter,
    pub buffs: BuffList,
    pub only_counted: bool,
}
impl BehaviourClass for BuffCounter {
    fn state(&self) -> Box<dyn PartState> {
        self.base.state()
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        Count::reset_on(b, a, i);
        self.base.set_data(b, a, i);
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        self.base.cast_start(b, a, i);
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, dt: Fp) {
        self.base.tick(b, a, i, dt);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        // 3120994 / 3121E94: even a repeated event sees the count before this shot.
        let c = b.behaviour::<Count>(a, i);
        let skipped = c.skip_next || c.triggered || c.ignore_until_cast;
        if event == self.base.event && !(self.only_counted && skipped) {
            let index = c.used.max(0) as usize;
            Count::clear_buffs(b, a, i);
            let data = self.buffs.get(index).or_else(|| self.buffs.last());
            let owner = b.ability(a).owner.lock(b);
            if let Some(buff) = data
                .zip(owner)
                .and_then(|(data, id)| b.give_ability_buff(a, id, data))
            {
                b.behaviour_mut::<Count>(a, i).granted.push(buff);
            }
        }
        self.base.event(b, a, i, event);
    }
}

impl EventCounter {
    /// DealCountEvent 3120B18: the event carries GetConsumedCount even when GetExpendCount returned zero.
    fn deal(b: &mut BattleController, a: &AbilityRef, i: usize, expend: i32, consumed: i32) {
        let c = b.behaviour_mut::<Count>(a, i);
        c.triggered = true;
        c.used += expend;
        b.emit(
            BattleEvent::AmmoConsume,
            b.ability_owner(a),
            Arg::Ammo(consumed),
        );
        Count::sync(b, a, i);
    }
    /// 31208A8 around the virtual DealCountEvent.
    fn handle(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        event: AbilityEvent,
        deal: impl FnOnce(&mut BattleController),
    ) {
        let c = b.behaviour::<Count>(a, i);
        if event == self.event && !c.ignore_until_cast && (!c.triggered || self.repeat) {
            deal(b);
        }
        let c = b.behaviour_mut::<Count>(a, i);
        if matches!(event, AbilityEvent::Detached | AbilityEvent::CastEnd) {
            c.skip_next = false;
            c.triggered = false;
            if self.after_end && c.exhausted(self.cost) {
                c.ready_to_reset = true;
                if self.wait_period {
                    b.reset_cooldown(a, true);
                }
            }
        } else if event == AbilityEvent::AttackFinish && self.attack_finish {
            c.skip_next = false;
            c.triggered = false;
            if c.exhausted(self.cost) {
                c.ready_to_reset = true;
            }
        }
    }
}
/// An AbilityEventCounter that keeps the count it has left on the shared board of its character.
#[derive(Debug)]
pub(crate) struct SharedCounter {
    pub base: EventCounter,
    pub key: Arc<str>,
}
impl BehaviourClass for SharedCounter {
    fn state(&self) -> Box<dyn PartState> {
        self.base.state()
    }
    // 3120600, 3120608.
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        self.base.set_data(b, a, i);
        b.behaviour_mut::<Count>(a, i).shared = Some(self.key.clone());
        Count::restore(b, a, i);
        Count::sync(b, a, i);
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        self.base.cast_start(b, a, i);
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, dt: Fp) {
        self.base.tick(b, a, i, dt);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        self.base.event(b, a, i, event);
    }
}
/// MultiChargeAbilityEventCounter: a charge only reserves its shots, and the attack that fires them pays for all.
#[derive(Debug)]
pub(crate) struct ChargeCounter(pub EventCounter);
impl ChargeCounter {
    /// Max(0, Min(remainingCount - reserved, wanted)).
    fn room(b: &BattleController, a: &AbilityRef, i: usize, reserved: i32, wanted: i32) -> i32 {
        let c = b.behaviour::<Count>(a, i);
        (c.max_count() - c.used - reserved).min(wanted).max(0)
    }
}
impl BehaviourClass for ChargeCounter {
    fn state(&self) -> Box<dyn PartState> {
        self.0.state()
    }
    /// 31228E8 leaves m_nextConsumedCount as it is.
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let consumed = b.behaviour::<Count>(a, i).consumed;
        self.0.set_data(b, a, i);
        b.behaviour_mut::<Count>(a, i).consumed = consumed;
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        self.0.cast_start(b, a, i);
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, dt: Fp) {
        self.0.tick(b, a, i, dt);
    }
    /// 3122724
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        // 3122508: only a MultiChargeRangedAttack has a reserve, and nothing counts without one.
        let reserve = charge::reserve(b, a);
        self.0.handle(b, a, i, event, |b| match reserve {
            // 3122970
            Some((true, _)) => {
                let c = b.behaviour::<Count>(a, i);
                let (emit, skip) = (c.emit, c.skip_next);
                let n = Self::room(b, a, i, emit, self.0.cost);
                let c = b.behaviour_mut::<Count>(a, i);
                c.emit += if skip { 0 } else { n };
                c.consumed += n;
            }
            Some((false, _)) => {
                let c = b.behaviour::<Count>(a, i);
                EventCounter::deal(b, a, i, c.emit, c.consumed);
                b.behaviour_mut::<Count>(a, i).emit = 0;
            }
            None => {}
        });
        // 31227C0
        if let (AbilityEvent::Attached, Some((_, times))) = (event, reserve) {
            let n = Self::room(b, a, i, 0, self.0.cost * times);
            let c = b.behaviour_mut::<Count>(a, i);
            (c.emit, c.consumed) = (n, n);
        }
    }
}

impl BehaviourClass for EventCounter {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Count {
            event: Some(self.event),
            ..Count::default()
        })
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let board = b.board(Some(&b.ability(a).board));
        let key = if self.alternate {
            "another_trigger_time"
        } else {
            "trigger_time"
        };
        let maximum = board.int(key).unwrap_or(self.maximum);
        let recover_limit = self
            .recover_limit
            .map(|n| board.int("ammo_recover_limit_count").unwrap_or(n));
        *b.behaviour_mut(a, i) = Count {
            event: Some(self.event),
            maximum,
            recover_limit,
            ..Count::default()
        };
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Count>(a, i).ignore_until_cast = false;
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        self.handle(b, a, i, event, |b| {
            let skip = b.behaviour::<Count>(a, i).skip_next;
            Self::deal(b, a, i, if skip { 0 } else { self.cost }, self.cost);
        });
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        let c = b.behaviour_mut::<Count>(a, i);
        if self.immediate && c.exhausted(self.cost) {
            c.ready_to_reset = true;
        }
    }
}
