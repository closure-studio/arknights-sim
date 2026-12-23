use super::BattleController;
use crate::engine::{Buff, Fp, InstanceId, Panel};
use crate::entity::{Casting, Effect, Finished, Unit};
use crate::stage::Passive;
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
    /// - the key is not one word, or `target` has a buff with that key or a skill that gives one:
    ///   how native buffs of one key stack depends on their type;
    /// - the lifetime is below 42950 raw, which native takes for zero (273E870);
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
        let skill = (!self.is_enemy(target)).then(|| self.character(target).skill.as_ref());
        let refusal = if token(&buff.key).is_none() {
            Some(("key", "require one word without control characters"))
        } else if unit.buffs.iter().any(|b| b.key == buff.key) {
            Some(("key", "require a key that no buff of the target has"))
        } else if skill
            .flatten()
            .is_some_and(|s| matches!(&s.cast, Casting::Buff(cast) if cast.uses(&buff.key)))
        {
            Some(("key", "require another key than the skill of the target"))
        } else if buff.is_over() {
            Some(("lifetime", "require at least 42950 raw (10 us), or none"))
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
        let uid = self.start_buff(target, source, buff, None);
        Ok(BuffId { target, uid })
    }

    /// The next UID. Buff.OnAllocate 27440F4 counts the buffs of all units together.
    fn next_buff(&mut self) -> u32 {
        self.buff_counter += 1;
        self.buff_counter
    }

    /// Character.OnInit 2B6926C attaches the talents of `unit`, which is in its default mode and not
    /// on the field yet, in their order. Each puts its buffs on it with the unit as the source, and so
    /// do its common abilities.
    pub(super) fn attach_passives(
        &mut self,
        id: InstanceId,
        unit: &mut Unit,
        passives: &[Passive],
    ) {
        for passive in passives {
            let uid = self.next_buff();
            self.record_buff_on(id, uid, Some(id), passive.buff.key.clone());
            unit.mount(uid, passive.clone());
        }
    }

    /// BuffContainer.NewBuff 274D45C. The buff can hold a mode, one that a run executes: its start
    /// switches to it before its modifiers count (274D708, 274D7A4), and its finish back. Like any
    /// `target` that is still an object, an enemy that has died takes it, for the shots it has left.
    pub(super) fn start_buff(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        buff: Buff,
        effect: Option<Effect>,
    ) -> u32 {
        let uid = self.next_buff();
        self.finish_buffs(target);
        if let Some(Effect::Mode(mode)) = &effect {
            self.hold_mode(target, *mode);
        }
        let key = buff.key.clone();
        let unit = self.unit_mut(target);
        let before = unit.hp;
        let slots = unit.buffs.add(uid, buff, effect, true);
        unit.retouch(slots);
        self.record_recovery(target, before);
        self.record_buff_on(target, uid, source, key);
        self.die_at_zero(target);
        uid
    }

    fn record_buff_on(
        &mut self,
        id: InstanceId,
        buff: u32,
        source: Option<InstanceId>,
        key: String,
    ) {
        self.record(Event::BuffOn {
            uid: self.instance_uid(id),
            buff,
            source: source.map_or(0, |id| self.instance_uid(id)),
            key,
        });
    }

    /// The action SwitchMode (31D7184) of the template switch_mode.
    fn hold_mode(&mut self, id: InstanceId, mode: usize) {
        if self.unit(id).other_mode(mode).is_some() {
            self.change_mode(id, mode);
        }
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
        let unit = self.unit_mut(id);
        let before = unit.hp;
        let Some(ended) = unit.buffs.end(is) else {
            return false;
        };
        unit.retouch(ended.slots);
        self.record_buff_off(id, ended.uid);
        self.record_recovery(id, before);
        self.finish_each(id, ended.finished);
        // Buff._UpdateOverrideMap 2742010, last in MarkFinish.
        let unit = self.unit_mut(id);
        let before = unit.hp;
        let slots = unit.buffs.enable_next();
        unit.retouch(slots);
        self.record_recovery(id, before);
        self.die_at_zero(id);
        true
    }

    fn record_buff_off(&mut self, id: InstanceId, buff: u32) {
        self.record(Event::BuffOff {
            uid: self.instance_uid(id),
            buff,
        });
    }

    /// The first pass of BuffContainer.Tick 2759B6C, in order of addition. One that is over ends at
    /// once (2744640, 274199C), before the next one counts down. The pass walks a copy of the list
    /// (8C9C588-61C), because the end of one can take others off it, all of them if the unit dies.
    pub(super) fn tick_buffs(&mut self, id: InstanceId) {
        let dt = self.delta_play_time_fp();
        // No unit has another resistance than this one, which its range keeps from zero (2744980).
        let share = Fp::from_raw(self.unit(id).panel.0[Panel::ONE_MINUS_STATUS_RESISTANCE]);
        for buff in self.unit(id).buffs.uids() {
            if self.unit_mut(id).buffs.tick(buff, dt, dt / share) {
                self.end_buff_if(id, |active, _| active == buff);
            }
        }
    }

    /// Finishes the buffs of `id` that have ended. Every event for which the container of a unit
    /// calls _CheckFinishedBuffs without an action of a buff comes here; docs/STAGE.md lists them.
    pub(in crate::engine) fn finish_buffs(&mut self, id: InstanceId) {
        let finished = self.unit_mut(id).buffs.finish();
        self.finish_each(id, finished);
    }

    /// The OnFinish 2744500 of each: its action, then its attributes once more.
    fn finish_each(&mut self, id: InstanceId, finished: Vec<Finished>) {
        let before = self.unit(id).hp;
        for buff in finished {
            if buff.holds_mode {
                self.hold_mode(id, self.unit(id).default_mode);
            }
            self.unit_mut(id).retouch(buff.slots);
        }
        self.record_recovery(id, before);
    }

    /// Entity.OnFinish 27C03AC-C0, once the state machine has stopped and before the block ends.
    pub(super) fn clear_buffs(&mut self, id: InstanceId) {
        for buff in self.unit_mut(id).clear_buffs() {
            self.record_buff_off(id, buff);
        }
    }
}
