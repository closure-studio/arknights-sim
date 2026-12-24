use super::BattleController;
use crate::engine::{Buff, Fp, InstanceId, ObjectPtr, Panel};
use crate::entity::{Cancel, Effect, Endure, Finished, Reach, Unit};
use crate::stage::{ActiveTalent, Among, Aura, Passive, Run};
use crate::trace::{Event, token};
use std::fmt;
use std::sync::Arc;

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
    /// - the key is not one word, or `target` has a buff with that key, or the squad can give it to
    ///   such a unit: how native buffs of one key stack depends on their type and priority;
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
        let run = &self.game().expect("a unit is in a game").run;
        let member =
            (!self.is_enemy(target)).then(|| &run.squad[self.character(target).card].member);
        let refusal = if token(&buff.key).is_none() {
            Some(("key", "require one word without control characters"))
        } else if unit.buffs.iter().any(|b| b.key == buff.key) {
            Some(("key", "require a key that no buff of the target has"))
        } else if run.gives(member.map(|m| m.card), &buff.key) {
            Some(("key", "require a key that the squad gives to no such unit"))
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
    /// on the field yet, in their order: all but those of its other modes (2A78964). Each puts its
    /// buffs on it with the unit as the source, and a global aura then reaches those that are on the
    /// field already (GlobalAuraAbility.DoAttach 307D898-8F8). Returns what goes with the mode or the
    /// aura.
    pub(super) fn attach_talents(
        &mut self,
        id: InstanceId,
        unit: &mut Unit,
        talents: &[ActiveTalent],
    ) -> Vec<(usize, ObjectPtr, BuffId)> {
        let mut granted = Vec::new();
        let own = ObjectPtr::new(self, id);
        for (index, talent) in talents.iter().enumerate() {
            if talent.mode.is_some_and(|mode| mode != unit.mode) {
                continue;
            }
            for passive in &talent.passives {
                let uid = self.attach(id, unit, passive);
                if talent.mode.is_some() {
                    granted.push((index, own, BuffId { target: id, uid }));
                }
            }
            let Some((aura, tags)) = talent.global_aura() else {
                continue;
            };
            let run = Arc::clone(&self.running_game().run);
            let ids = self.units().map(|(id, _)| id);
            let targets: Vec<_> = ids.filter(|&id| self.tagged(&run, id, tags)).collect();
            for target in targets {
                let entered = ObjectPtr::new(self, target);
                for passive in &aura.buffs {
                    let uid = self.new_buff(target, Some(id), passive.clone());
                    granted.push((index, entered, BuffId { target, uid }));
                }
            }
        }
        granted
    }

    /// ON_UNIT_BORN for the operator `id`, for which every global aura on the field listens, its own
    /// too (307F804). That of an operator that has died no longer does (307DE98-EA8). It comes before
    /// the common abilities and the trait (94-p56c #1050670-79). None asks again later: `_forceTick`
    /// is off, and the ticker runs only online (3080350).
    pub(super) fn reach_born(&mut self, id: InstanceId) {
        let run = Arc::clone(&self.running_game().run);
        let owners: Vec<_> = self.units().map(|(id, _)| id).collect();
        for owner in owners {
            if self.is_enemy(owner) || !self.on_field(owner) {
                continue;
            }
            let talents = &run.squad[self.character(owner).card].talents;
            for (index, talent) in talents.iter().enumerate() {
                match talent.global_aura() {
                    Some((aura, tags)) if self.tagged(&run, id, tags) => {
                        self.grant(owner, index, aura, id);
                    }
                    _ => {}
                }
            }
        }
    }

    /// GlobalAuraAbility.VerityTarget 307F5E4 with a FilterGroupTagTargetValidator 2B4E5F0. For a
    /// target of its own side that skips isTargetFree (2B25650), and no flag that a run knows makes
    /// an ally free (2B2573C).
    fn tagged(&self, run: &Run, id: InstanceId, tags: &[String]) -> bool {
        if self.is_enemy(id) || !self.valid_target(id) {
            return false;
        }
        let operator = &run.squad[self.character(id).card];
        operator.tags.iter().any(|tag| tags.contains(tag))
    }

    /// Puts `passive` on `unit`, which is not on the field yet, with the unit as the source.
    pub(super) fn attach(&mut self, id: InstanceId, unit: &mut Unit, passive: &Passive) -> u32 {
        let uid = self.next_buff();
        self.record_buff_on(id, uid, Some(id), passive.buff.key.clone());
        unit.mount(uid, passive.clone());
        uid
    }

    /// The talents of the mode that a switch has just made current (2BCBDC4, 2A7838C). An aura enters
    /// others only with the next physics step.
    pub(super) fn attach_mode_talents(&mut self, id: InstanceId) {
        if self.is_enemy(id) {
            return;
        }
        let run = Arc::clone(&self.running_game().run);
        let mode = self.unit(id).mode;
        let talents = run.squad[self.character(id).card].talents.iter();
        for (index, talent) in talents.enumerate().filter(|(_, t)| t.mode == Some(mode)) {
            for passive in &talent.passives {
                let uid = self.make_buff(id);
                let own = ObjectPtr::new(self, id);
                let operator = self.character_mut(id);
                operator.unit.mount(uid, passive.clone());
                let granted = (index, own, BuffId { target: id, uid });
                operator.granted.push(granted);
                self.record_buff_on(id, uid, Some(id), passive.buff.key.clone());
            }
        }
    }

    /// The talents of the current mode (`modal`) leave with it, once its casts have ended, and a
    /// global aura with its operator. Each takes its buffs off its operator (Ability.DoDetach
    /// 268A3E8), then off those that its aura has reached, in the order in which it has (3070944-9E0,
    /// 307E690-758).
    pub(super) fn detach_talents(&mut self, id: InstanceId, modal: bool) {
        if self.is_enemy(id) {
            return;
        }
        let run = Arc::clone(&self.running_game().run);
        let operator = self.character_mut(id);
        let talents = &run.squad[operator.card].talents;
        let granted = std::mem::take(&mut operator.granted).into_iter();
        let (mut granted, kept): (Vec<_>, _) =
            granted.partition(|&(talent, ..)| talents[talent].mode.is_some() == modal);
        operator.granted = kept;
        granted.sort_by_key(|&(talent, ..)| talent);
        for (.., buff) in granted {
            self.remove_buff(buff);
        }
    }

    /// The triggers of Physics2D.Simulate, for AuraAbility.OnTriggerEnter2D 3071648: an aura enters
    /// each other living operator that it reaches and has not entered, also in BORN. None leaves it
    /// again, because none moves; the end of the aura or of the other one takes the buffs off.
    ///
    /// Box2D reports the contacts of one step by the numbers of its colliders, which it reuses. Here
    /// they come in the order of the UIDs, which only numbers the buffs of that step differently.
    pub(in crate::engine) fn enter_auras(&mut self) {
        let run = Arc::clone(&self.running_game().run);
        let aura = |(id, unit): (InstanceId, &Unit)| {
            let operator = (!self.is_enemy(id)).then(|| self.character(id))?;
            let mut talents = run.squad[operator.card].talents.iter().enumerate();
            talents.find_map(|(index, talent)| {
                let aura = talent.aura.as_ref()?;
                let Among::Others(reach) = &aura.among else {
                    return None;
                };
                (talent.mode == Some(unit.mode)).then_some((id, index, aura, reach))
            })
        };
        let owners: Vec<_> = self.units().filter_map(aura).collect();
        for (owner, talent, aura, reach) in owners {
            let ids = self.units().map(|(id, _)| id);
            let enters = |&id: &_| self.enters(owner, talent, reach, id);
            let entered: Vec<_> = ids.filter(enters).collect();
            for target in entered {
                self.trig_or_queue_fixed_entity_event(target, |battle, target| {
                    battle.grant(owner, talent, aura, target);
                });
            }
        }
    }

    /// The validator 3071588 lets a free ally pass, as in [`Self::tagged`]. What has entered is known
    /// to the ability alone, and by its allocation (30715B4-162C).
    fn enters(&self, owner: InstanceId, talent: usize, reach: &Reach, target: InstanceId) -> bool {
        let mut granted = self.character(owner).granted.iter();
        let entered = |&(by, unit, _): &(usize, ObjectPtr, BuffId)| {
            by == talent && unit.lock(self) == Some(target)
        };
        target != owner
            && !self.is_enemy(target)
            && self.valid_target(owner)
            && self.valid_target(target)
            && !granted.any(entered)
            && self.reaches(owner, reach, target)
    }

    /// AuraAbility.DealTargetTouched 3070E9C, GlobalAuraAbility.DealTarget 307F2A8.
    fn grant(&mut self, owner: InstanceId, talent: usize, aura: &Aura, target: InstanceId) {
        let entered = ObjectPtr::new(self, target);
        for passive in &aura.buffs {
            let uid = self.new_buff(target, Some(owner), passive.clone());
            let granted = &mut self.character_mut(owner).granted;
            granted.push((talent, entered, BuffId { target, uid }));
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
        let grouped = true;
        let passive = Passive {
            buff,
            effect,
            grouped,
        };
        self.new_buff(target, source, passive)
    }

    /// BuffContainer.OnPostTrySetHpZero 276BDF4 for the buff `by` of `id`, which has kept the unit
    /// alive: `next` starts with a heal by the maximum so far (3260210), then its modifiers count, and
    /// `by` ends (94-p56c #1597955-77).
    ///
    /// `_skipModifierEvent` takes the heal past every event of ApplyModifier (27AA080-90): HEAL_FREE
    /// does not cancel it, and no buff finishes for it but for its own NewBuff (274D540). The two
    /// events that remain, 275F0A8 and 275F9B0, finish some only after an action, which none has.
    pub(super) fn endure(&mut self, id: InstanceId, by: u32, next: &Endure) {
        self.finish_buffs(id);
        let unit = self.unit(id);
        let (before, heal) = (unit.hp, unit.max_hp() * next.heal);
        let cancelled = heal.near(Fp::from(0)).then_some(Cancel::None);
        self.apply(Some(id), id, before, (heal, heal), cancelled);
        let passive = Passive {
            buff: Buff::clone(&next.buff),
            effect: None,
            grouped: false,
        };
        self.new_buff(id, Some(id), passive);
        self.end_buff_if(id, |active, _| active == by);
        self.finish_buffs(id);
    }

    /// What NewBuff does before the start of any buff, also of one that does not outlast it: others
    /// finish (274D540), which can bring the talents of a mode, and only then it is allocated
    /// (274D5F4-608). Returns its UID.
    pub(super) fn make_buff(&mut self, target: InstanceId) -> u32 {
        self.finish_buffs(target);
        self.next_buff()
    }

    pub(super) fn new_buff(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        passive: Passive,
    ) -> u32 {
        let Passive {
            buff,
            effect,
            grouped,
        } = passive;
        let uid = self.make_buff(target);
        if let Some(Effect::Mode(mode)) = &effect {
            self.hold_mode(target, *mode);
        }
        let key = buff.key.clone();
        let unit = self.unit_mut(target);
        let before = unit.hp;
        let slots = unit.buffs.add(uid, buff, effect, grouped);
        unit.retouch(slots);
        self.record_recovery(target, before);
        self.record_buff_on(target, uid, source, key);
        self.settle_zero(target, None);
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
        self.settle_zero(id, None);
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
    /// Clear 275A30C ends and finishes one buff after another (275AA18), so the end of one that held
    /// a mode still switches back, which puts the talents of the default mode on the unit. They stay
    /// without an end of their own (275A5D8-754). The abilities leave last, those of the operator
    /// before those of its mode (94-p56c #1442027-38), and the auras with them.
    /// This walk leaves the groups alone (275A53C, 2741AC0): one that waits for another of its key
    /// ends in its turn and never acts.
    pub(super) fn clear_buffs(&mut self, id: InstanceId) {
        for (buff, held_mode) in self.unit_mut(id).clear_buffs() {
            self.record_buff_off(id, buff);
            if held_mode {
                self.hold_mode(id, self.unit(id).default_mode);
            }
        }
        self.unit_mut(id).clear_buffs();
        self.detach_talents(id, false);
        self.detach_talents(id, true);
    }
}
