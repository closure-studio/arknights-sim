//! AbilityEventCounter (31204D0). A skill queries progress; the counter never ends the skill.
use crate::engine::ability::{BehaviourClass, BuffList};
use crate::engine::{Arg, BattleController, BattleEvent, BuffId, Fp};
use crate::entity::{AbilityEvent, AbilityRef, PartState};

/// BehaviourLink 313F828 and TriggerExtraBehaviours 314DDE0 forward only OnEvent.
#[derive(Debug)]
pub(crate) struct Link(pub Vec<i64>);

impl BehaviourClass for Link {
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        for &path in &self.0 {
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
        let c = b.behaviour_mut::<Count>(a, i);
        if event == self.event && !c.ignore_until_cast && (!c.triggered || self.repeat) {
            c.triggered = true;
            if !c.skip_next {
                c.used += self.cost;
            }
            // 3120B18: the event carries GetConsumedCount even when GetExpendCount returned zero.
            b.emit(
                BattleEvent::AmmoConsume,
                b.ability_owner(a),
                Arg::Ammo(self.cost),
            );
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
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        let c = b.behaviour_mut::<Count>(a, i);
        if self.immediate && c.exhausted(self.cost) {
            c.ready_to_reset = true;
        }
    }
}
