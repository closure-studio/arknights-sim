use super::BattleController;
use crate::engine::{Buff, Fp, InstanceId};
use crate::trace::{Event, token};
use std::fmt;

/// One buff on one unit. No other buff of the same controller ever has the same ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BuffId {
    target: InstanceId,
    uid: u32,
}

/// Why a buff cannot be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffError {
    pub key: String,
    pub field: &'static str,
    pub rule: &'static str,
}

impl fmt::Display for BuffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "buff {:?}: {}: {}", self.key, self.field, self.rule)
    }
}

impl std::error::Error for BuffError {}

impl BattleController {
    /// Puts `buff` on `target`, a deployed operator or a living enemy. Its modifiers and flags hold
    /// on return. A cast that is running keeps its clip, its event and its end. A change of
    /// [`Attribute::MaxHp`] that leaves no HP kills `target` in this call, and the ID then names no
    /// buff.
    ///
    /// Its lifetime runs in the updates of `target` in [`Phase::ObjectFixedUpdate`], after the
    /// state and before HP recovery and cooldowns: with 1 s it is there for the state polls of 31
    /// updates. It goes with a target that dies, withdraws or leaves through the exit, but stays
    /// when `source` does. `source` is only recorded.
    ///
    /// [`Attribute::MaxHp`]: crate::engine::Attribute::MaxHp
    /// [`Phase::ObjectFixedUpdate`]: crate::engine::Phase::ObjectFixedUpdate
    ///
    /// # Errors
    ///
    /// Nothing changes if
    /// - the key is not one word, or `target` has a buff with that key: how native buffs of one key
    ///   stack depends on their type;
    /// - the lifetime is not above 0;
    /// - it changes the attack speed or the base attack time of a unit whose attack has an end
    ///   animation, which could then start before the event of the attack.
    ///
    /// # Panics
    ///
    /// Panics if `target` does not name a unit, or names one that has died, withdrawn or left
    /// through the exit.
    pub fn add_buff(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        buff: Buff,
    ) -> Result<BuffId, BuffError> {
        self.require_on_field("add_buff", target);
        let unit = self.unit(target);
        let refusal = if token(&buff.key).is_none() {
            Some(("key", "require one word without control characters"))
        } else if unit.buffs().any(|b| b.key == buff.key) {
            Some(("key", "require a key that no buff of the target has"))
        } else if buff.lifetime.is_some_and(|t| t <= Fp::from(0)) {
            Some(("lifetime", "require more than 0 seconds, or none"))
        } else if buff.changes_attack_time() && unit.has_end_animation() {
            let rule = "require no AttackSpeed or BaseAttackTime on a unit with an end animation";
            Some(("modifiers", rule))
        } else {
            None
        };
        if let Some((field, rule)) = refusal {
            let key = buff.key;
            return Err(BuffError { key, field, rule });
        }
        self.buff_counter += 1;
        let uid = self.buff_counter;
        // BuffContainer.NewBuff 274D540.
        self.finish_buffs(target);
        if !self.on_field(target) {
            return Ok(BuffId { target, uid });
        }
        let key = buff.key.clone();
        self.unit_mut(target).add_buff(uid, buff);
        self.record(Event::BuffOn {
            uid: self.instance_uid(target),
            buff: uid,
            source: source.map_or(0, |id| self.instance_uid(id)),
            key,
            hp: self.unit(target).hp.raw_value(),
        });
        self.die_at_zero(target);
        Ok(BuffId { target, uid })
    }

    /// Takes one buff off its unit. Returns whether it was still there. As the end of any buff, this
    /// can kill the unit, see [`Self::add_buff`].
    pub fn remove_buff(&mut self, BuffId { target, uid }: BuffId) -> bool {
        self.on_field(target) && self.end_buff_if(target, |active, _| active == uid)
    }

    /// Takes the buff with this key off `target`, as [`Self::remove_buff`] does. Returns whether
    /// there was one.
    ///
    /// # Panics
    ///
    /// Panics if `target` does not name a unit, or names one that has died, withdrawn or left
    /// through the exit.
    pub fn remove_buff_by_key(&mut self, target: InstanceId, key: &str) -> bool {
        self.require_on_field("remove_buff_by_key", target);
        self.end_buff_if(target, |_, buff| buff.key == key)
    }

    fn end_buff_if(&mut self, id: InstanceId, is: impl Fn(u32, &Buff) -> bool) -> bool {
        let index = self.unit(id).buff_index(is);
        if let Some(index) = index {
            self.end_buff(id, index);
        }
        index.is_some()
    }

    fn end_buff(&mut self, id: InstanceId, index: usize) {
        let buff = self.unit_mut(id).end_buff(index);
        self.record_buff_off(id, buff);
        self.die_at_zero(id);
    }

    fn record_buff_off(&mut self, id: InstanceId, buff: u32) {
        self.record(Event::BuffOff {
            uid: self.instance_uid(id),
            buff,
            hp: self.unit(id).hp.raw_value(),
        });
    }

    /// The first pass of BuffContainer.Tick 2759B6C, in order of addition. One that is over ends at
    /// once (2744640, 274199C), before the next one counts down.
    pub(super) fn tick_buffs(&mut self, id: InstanceId) {
        let dt = self.delta_play_time_fp();
        let mut index = 0;
        // The end of one can kill the unit, which takes the rest.
        while let Some(over) = self.unit_mut(id).tick_buff(index, dt) {
            if over {
                self.end_buff(id, index);
            }
            index += 1;
        }
    }

    /// BuffContainer._CheckFinishedBuffs 274D7E4, from the last buff to the first (8C9C8FC). A tick
    /// calls it once all buffs have counted down (2759FF0), also for those removed from outside,
    /// which RemoveBuff 274E864 and RemoveBuffs 274EAF8 only end.
    pub(super) fn finish_buffs(&mut self, id: InstanceId) {
        while self.unit_mut(id).finish_buff() {
            self.die_at_zero(id);
        }
    }

    /// Entity.OnFinish 27C03AC-C0, once the state machine has stopped and before the block ends.
    pub(super) fn clear_buffs(&mut self, id: InstanceId) {
        for buff in self.unit_mut(id).clear_buffs() {
            self.record_buff_off(id, buff);
        }
    }
}
