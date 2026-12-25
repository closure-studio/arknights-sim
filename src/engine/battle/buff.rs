use super::{BattleController, Reason};
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{
    BattleEvent, Buff, Flag, Fp, InstanceId, Listener, ObjectPtr, Panel, UnitEvent,
};
use crate::entity::{AbilityBuff, BuffState, Character, Lists, Reach, Started, Touched, Unit};
use crate::stage::{ActiveTalent, Among, Aura, Run};
use crate::trace::{Event, token};
use std::fmt;
use std::sync::Arc;

/// One buff on one unit. No other buff of the same controller ever has the same ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BuffId {
    pub(crate) target: InstanceId,
    pub(crate) uid: u32,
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
    /// - the key is not one word without `^`, or `target` has a buff with that key, or the squad can
    ///   give it to such a unit: how native buffs of one key stack depends on their type and priority;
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
        } else if buff.key.contains('^') {
            Some((
                "key",
                "require no ^, behind which native puts the card of a source",
            ))
        } else if unit.buffs.iter().any(|b| b.data.key == buff.key) {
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
        let given = AbilityBuff {
            data: Arc::new(buff.into()),
            board: Arc::default(),
        };
        let uid = self.new_buff(target, source, &given);
        Ok(BuffId { target, uid })
    }

    /// The next buff of these data, with a board of its own and the nodes of its template (273FAF4).
    pub(super) fn reset_buff(
        &mut self,
        uid: u32,
        source: Option<ObjectPtr>,
        given: &AbilityBuff,
    ) -> BuffState {
        let AbilityBuff { data, board } = given;
        let run = &self.game().expect("a unit is in a game").run;
        let template = data.template.as_ref();
        let lists = template.map_or_else(Lists::default, |key| Lists::clone(&run.templates[key]));
        let own = self.boards.insert(data.join(board));
        let board = (self.boards.get(&own), own.clone());
        BuffState::reset(uid, source, data, board, lists)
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
                    let uid = self.new_buff(target, Some(id), passive);
                    granted.push((index, entered, BuffId { target, uid }));
                }
            }
        }
        granted
    }

    /// GlobalAuraAbility.DoAttach 307D964-DACC: each global aura of the operator `id` listens until it
    /// leaves (307DE98-E010), its own birth included. None asks again later: `_forceTick` is off, and the
    /// ticker runs only online (3080350).
    pub(super) fn listen_auras(&mut self, id: InstanceId) {
        let run = Arc::clone(&self.running_game().run);
        let talents = run.squad[self.character(id).card].talents.iter();
        for (index, _) in talents
            .enumerate()
            .filter(|(_, t)| t.global_aura().is_some())
        {
            // _OnUnitBornOrRallyPointReborn 307F804.
            let born: Listener =
                Arc::new(move |battle, (unit, _)| battle.deal_global_aura(id, index, unit));
            // _OnRallyPointLikeSwitch 307FCF0.
            let switched: Listener = Arc::new(move |battle, (unit, _)| {
                battle.leave_auras(id, unit, |by| by == index);
                battle.deal_global_aura(id, index, unit);
            });
            for (event, listener) in [
                (BattleEvent::UnitBorn, &born),
                (BattleEvent::RallypointReborn, &born),
                (BattleEvent::RallypointlikeSwitch, &switched),
            ] {
                self.events.listen(event, false, listener);
                let listener = Arc::clone(listener);
                self.character_mut(id).listeners.push((event, listener));
            }
        }
    }

    /// GlobalAuraAbility.DealTarget 307F2A8: the aura gives its buffs to the unit `id`, unless it has
    /// already.
    fn deal_global_aura(&mut self, owner: InstanceId, talent: usize, id: InstanceId) {
        let run = Arc::clone(&self.running_game().run);
        let operator = self.character(owner);
        let aura = run.squad[operator.card].talents[talent].global_aura();
        let (aura, tags) = aura.expect("only a global aura listens");
        let mut granted = operator.granted.iter();
        let has = granted.any(|&(by, unit, _)| by == talent && unit.lock(self) == Some(id));
        if !has && self.tagged(&run, id, tags) {
            self.grant(owner, talent, aura, id);
        }
    }

    /// Unit.OnBorn 2BCF9F0: Entity.OnBorn (27BFE2C-48), the `commons` that its common abilities give
    /// (2BCFA84), then BattleController.OnUnitBorn 26E6870 and the buffs again (2BCFAC4).
    pub(super) fn raise_born(&mut self, id: InstanceId, commons: &[AbilityBuff]) {
        self.emit(UnitEvent::Born, id, Layer::default());
        self.raise(BuffEvent::OwnerBorn, id, Layer::default());
        for passive in commons {
            self.new_buff(id, Some(id), passive);
        }
        self.emit(BattleEvent::UnitBorn, id, Layer::default());
        self.emit(BattleEvent::UnitPostBorn, id, Layer::default());
        self.raise(BuffEvent::OwnerPostBorn, id, Layer::default());
    }

    /// GlobalAuraAbility.VerityTarget 307F5E4 with a FilterGroupTagTargetValidator 2B4E5F0. For a
    /// target of its own side that skips isTargetFree (2B25650), but not isAllyTargetFree (2B2573C).
    fn tagged(&self, run: &Run, id: InstanceId, tags: &[String]) -> bool {
        if self.is_enemy(id) || !self.valid_target(id) || self.unit(id).has(Flag::AllyTargetFree) {
            return false;
        }
        let operator = &run.squad[self.character(id).card];
        operator.tags.iter().any(|tag| tags.contains(tag))
    }

    /// Puts `passive` on `unit`, which is not on the field yet, with the unit as the source.
    pub(super) fn attach(&mut self, id: InstanceId, unit: &mut Unit, passive: &AbilityBuff) -> u32 {
        let uid = self.next_buff();
        self.record(self.buff_on(id, uid, Some(id), passive.data.key.clone()));
        let own = ObjectPtr::new(self, id);
        unit.mount(uid, self.reset_buff(uid, Some(own), passive));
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
                let uid = self.new_buff(id, Some(id), passive);
                let granted = (index, ObjectPtr::new(self, id), BuffId { target: id, uid });
                self.character_mut(id).granted.push(granted);
            }
        }
    }

    /// The talents of the current mode (`modal`) leave with it, once its casts have ended, and a
    /// global aura with its operator. Each takes its buffs off its operator (Ability.DoDetach
    /// 268A3E8), unless that is leaving (268A4E4; 93-p56b battle 4, F1650), then off those that its aura
    /// has reached, in the order in which it has (3070944-9E0, 307E690-758).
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
        if !modal {
            for (event, listener) in std::mem::take(&mut self.character_mut(id).listeners) {
                self.events.forget(event, &listener);
            }
        }
    }

    /// The ToggleablePassiveBuffAbility of a trait: BlockedToggleChecker.OnTick 309C694 asks only here,
    /// after the SP of the update (100-p57-c #30513-30514), and only a change does anything (30A6100).
    pub(super) fn toggle(&mut self, id: InstanceId) {
        let run = Arc::clone(&self.running_game().run);
        let operator = self.character_mut(id);
        let buffs = &run.squad[operator.card].blocking;
        let on = !buffs.is_empty() && !operator.blocked.is_empty();
        if on != operator.toggled.is_empty() {
            return;
        }
        for uid in std::mem::take(&mut operator.toggled) {
            self.remove_buff(BuffId { target: id, uid });
        }
        for passive in buffs.iter().filter(|_| on) {
            let uid = self.new_buff(id, Some(id), passive);
            self.character_mut(id).toggled.push(uid);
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
                    if battle.unit(target).has(Flag::AllyTargetFree) {
                        // The contact begins only once, so nothing asks again.
                        let met = (
                            talent,
                            ObjectPtr::new(battle, target),
                            BuffId { target, uid: 0 },
                        );
                        battle.character_mut(owner).granted.push(met);
                    } else {
                        battle.grant(owner, talent, aura, target);
                    }
                });
            }
        }
    }

    /// Character.OnRallyPointLikeReborn 2B6E798 switches the collider of the operator `id` off and on
    /// (2B6E8C0), once the battle has heard of it (2B6E89C). The auras of others lose it at once, with the
    /// buffs that they have given it, and enter it again with the next physics step. No block hears of the
    /// collider (100-p57-k, seq 87661-78).
    pub(crate) fn rejoin_auras(&mut self, id: InstanceId) {
        self.emit(BattleEvent::RallypointReborn, id, Layer::default());
        let run = Arc::clone(&self.running_game().run);
        let others = self.units().map(|(id, _)| id);
        let others = others.filter(|&other| other != id && !self.is_enemy(other));
        for owner in others.collect::<Vec<_>>() {
            let talents = &run.squad[self.character(owner).card].talents;
            self.leave_auras(owner, id, |by| {
                let aura = talents[by].aura.as_ref();
                aura.is_some_and(|aura| matches!(aura.among, Among::Others(_)))
            });
        }
    }

    /// The auras of the talents `which` of the operator `owner` take their buffs off `id`.
    fn leave_auras(&mut self, owner: InstanceId, id: InstanceId, which: impl Fn(usize) -> bool) {
        let granted = std::mem::take(&mut self.character_mut(owner).granted).into_iter();
        let gone = |&(talent, unit, _): &(usize, ObjectPtr, BuffId)| {
            which(talent) && unit.lock(self) == Some(id)
        };
        let (left, kept): (Vec<_>, _) = granted.partition(gone);
        self.character_mut(owner).granted = kept;
        for (.., buff) in left {
            self.remove_buff(buff);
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
            let uid = self.new_buff(target, Some(owner), passive);
            let granted = &mut self.character_mut(owner).granted;
            granted.push((talent, entered, BuffId { target, uid }));
        }
    }

    /// What NewBuff does before it lists a buff: others finish (274D540), which can bring the talents
    /// of a mode, and only then it is allocated (274D5F4-608). Returns its UID.
    fn make_buff(&mut self, target: InstanceId) -> u32 {
        self.finish_buffs(target);
        self.next_buff()
    }

    /// BuffContainer.NewBuff 274D45C: the start of the buff runs (274D708) before its modifiers count
    /// (274D7A4). Like any `target` that is still an object, an enemy that has died takes it, start and
    /// all, for the shots it has left: 274D6F8 asks whether it is initialized, not whether it is alive
    /// (95-p56d battle 1, UID 50: dead #412389, OnStart #412737, OnEnable #412738).
    ///
    /// One that is gone after its start, as a push always is, has a UID and no row (274D730, 2744184;
    /// 92-p56a battle 0, seq 125368-125384). If it is over, its finish follows at once.
    pub(crate) fn new_buff(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        given: &AbilityBuff,
    ) -> u32 {
        let uid = self.make_buff(target);
        let on = self.buff_on(target, uid, source, given.data.key.clone());
        let from = source.map(|id| ObjectPtr::new(self, id));
        let next = self.reset_buff(uid, from, given);
        self.unit_mut(target).buffs.list(next);
        let own = BuffId { target, uid };
        self.run_buff(BuffEvent::BuffStart, own);
        self.raise_other_start(own);
        self.emit_buff(UnitEvent::BuffStart, own);
        match self.unit_mut(target).buffs.started(uid) {
            Started::Lasts(change) => {
                self.retouch(target, change, Some(on));
                while let Some(change) = self.unit_mut(target).buffs.displace() {
                    self.retouch(target, change, None);
                }
            }
            Started::Over => {
                self.run_finish(own);
                self.emit_buff(UnitEvent::BuffFinish, own);
            }
            Started::Gone => {}
        }
        uid
    }

    fn buff_on(&self, id: InstanceId, buff: u32, source: Option<InstanceId>, key: String) -> Event {
        Event::BuffOn {
            uid: self.instance_uid(id),
            buff,
            source: source.map_or(0, |id| self.instance_uid(id)),
            key,
        }
    }

    /// Updates the slots of a `change` of the buffs of `id`, once their sets are complete.
    /// Attributes.AddModifier 26FD770-A0 and RemoveModifier 26FF128-58 mark one and call
    /// Entity.OnAttributeDirty 27C383C before they mark the next, so all that a change of the maximum
    /// HP brings about, a death or a buff that averts it, sees the old value of every later slot.
    /// SetHpInternal lets the ended buffs finish before it writes no HP (276BC5C, 27BD9DC), and the
    /// flags let them finish last (OnOwnerAbnormalFlagDirty 276CFB8).
    ///
    /// `on` is the row of a buff that starts so, which comes as NewBuff returns. Before a death it comes
    /// earlier, as the row of its end needs it.
    fn retouch(&mut self, id: InstanceId, change: Touched, mut on: Option<Event>) {
        let mut before = self.unit(id).hp;
        for slot in change.slots {
            let hp = self.unit_mut(id).update(slot);
            if slot == Panel::TAUNT && !self.is_enemy(id) {
                // Whatever the new level is (2B6A628, 2B6A6BC).
                let count = self.build_count;
                let character = self.character_mut(id);
                character.built_hatred = Character::built_hatred(count, character.built_at);
            }
            if slot == Panel::BLOCK {
                if !self.is_enemy(id) {
                    self.release_excess(id);
                }
                // 2B6A6F4, 2B88770.
                self.raise(BuffEvent::BlockCntChange, id, Layer::default());
            }
            // SetHpInternal 27BD47C writes none of a unit whose state machine has stopped.
            let Some(hp) = hp.filter(|_| self.on_field(id)) else {
                continue;
            };
            let lethal = self.unit(id).has_hp() && hp.at_most(Fp::from(0));
            let (left, consumer) = self.write_hp(id, hp);
            if lethal {
                self.record_recovery(id, left);
                if self.unit(id).hp == Fp::from(0) {
                    on.take().into_iter().for_each(|on| self.record(on));
                }
                self.settle_zero(id, None, consumer);
                if !self.on_field(id) {
                    return;
                }
                before = self.unit(id).hp;
            }
            self.unit_mut(id).retime_recovery();
        }
        self.record_recovery(id, before);
        if change.flagged {
            self.raise_flags(id);
        }
        on.into_iter().for_each(|on| self.record(on));
    }

    /// Entity._OnAbnormalFlagDirty 27C3D4C.
    pub(super) fn raise_flags(&mut self, id: InstanceId) {
        self.emit(UnitEvent::AbnormalFlagDirty, id, Layer::default());
        self.raise(BuffEvent::AbnormalFlagDirty, id, Layer::default());
    }

    /// Takes one buff off its unit. Returns whether it was still there. As the end of any buff, this
    /// can kill the unit, see [`Self::add_buff`].
    pub fn remove_buff(&mut self, BuffId { target, uid }: BuffId) -> bool {
        self.on_field(target) && self.end_buff(target, uid)
    }

    /// Takes every buff with this key off `target`, as [`Self::remove_buff`] does, in the order of
    /// addition. The next one of the key acts in between, and changes the attributes, until it goes
    /// too. Returns whether there was one.
    ///
    /// # Panics
    ///
    /// Panics if `target` does not name a unit, or names one that has died, withdrawn or left
    /// through the exit.
    pub fn remove_buff_by_key(&mut self, target: InstanceId, key: &str) -> bool {
        self.require_on_field("remove_buff_by_key", target);
        // RemoveBuffs 274EAF8 marks each one of its walk (274EBCC, 274ED24-28). So one that comes
        // meanwhile stays, and none is left if the unit dies.
        let mut found = false;
        self.walk(target, false, |battle, uid| {
            if battle.unit(target).buffs.keyed(uid, key) {
                found = true;
                battle.end_buff(target, uid);
            }
        });
        found
    }

    /// Buff.MarkFinish 274199C of this buff. Returns whether it had not ended.
    pub(super) fn end_buff(&mut self, id: InstanceId, buff: u32) -> bool {
        self.mark_finish(id, buff, true)
    }

    /// Those derived from it end with it (2741ABC), and only then the next one of its group acts, unless
    /// `updates` is false (2741AC0-D8).
    pub(crate) fn mark_finish(&mut self, id: InstanceId, buff: u32, updates: bool) -> bool {
        let Some(ending) = self.unit_mut(id).buffs.end(buff) else {
            return false;
        };
        if ending.lasted {
            self.record(Event::BuffOff {
                uid: self.instance_uid(id),
                buff,
            });
        }
        self.retouch(id, ending.change, None);
        self.unit_mut(id).buffs.ended(buff);
        self.end_derived(id, buff, updates);
        // Buff._UpdateOverrideMap 2742010.
        if let Some(group) = ending.group.filter(|_| updates) {
            let change = self.unit_mut(id).buffs.enable_next(&group);
            self.retouch(id, change, None);
        }
        true
    }

    /// The first pass of BuffContainer.Tick 2759B6C, in order of addition. One that is over ends at
    /// once (274199C), before the next one counts down. The pass walks a copy of the list
    /// (8C9C588-61C), because the end of one can take others off it, all of them if the unit dies.
    pub(super) fn tick_buffs(&mut self, id: InstanceId, dt: Fp) {
        self.walk(id, false, |battle, uid| {
            battle.tick_buff(BuffId { target: id, uid }, dt)
        });
    }

    /// Buff.OnTick 2744640. It triggers before its time is over, at most once in an update.
    fn tick_buff(&mut self, buff: BuffId, mut dt: Fp) {
        let BuffId { target, uid } = buff;
        let unit = self.unit(target);
        if unit.buffs.is_finished(uid) {
            return;
        }
        if unit.buffs.resistable(uid) {
            // 27448A0. No unit has another resistance than this one, which its range keeps from zero
            // (2744980).
            dt = dt / Fp::from_raw(unit.panel.0[Panel::ONE_MINUS_STATUS_RESISTANCE]);
        }
        if self.unit_mut(target).buffs.triggers(uid, dt) {
            self.trigger_buff(buff);
        }
        if self.unit_mut(target).buffs.count_down(uid, dt) {
            self.end_buff(target, uid);
        }
    }

    /// Buff.OnTrigger 2741800.
    fn trigger_buff(&mut self, buff: BuffId) {
        self.run_buff(BuffEvent::BuffTrigger, buff);
        self.emit_buff(UnitEvent::BuffTrigger, buff);
        self.unit_mut(buff.target).buffs.triggered(buff.uid);
    }

    /// BuffContainer._CheckFinishedBuffs 274D7E4: those that have ended finish, the last one first
    /// (8C9C8FC). The finish of one can bring a buff, before whose allocation the others finish.
    pub(super) fn finish_buffs(&mut self, id: InstanceId) {
        if self.unit(id).buffs.has_ended() {
            self.walk(id, true, |battle, buff| battle.finish_buff(id, buff));
        }
    }

    /// BuffContainer._FinishBuff 275AA18 of this one, if it has ended: its attributes are updated once
    /// more after its nodes.
    fn finish_buff(&mut self, id: InstanceId, buff: u32) {
        if let Some(change) = self.unit_mut(id).buffs.finish(buff) {
            let buff = BuffId {
                target: id,
                uid: buff,
            };
            self.run_finish(buff);
            self.retouch(id, change, None);
            self.emit_buff(UnitEvent::BuffFinish, buff);
        }
    }

    /// Entity.OnBuffStart 27C2B18, OnBuffTrigger 27C2F78 or OnBuffFinish 27C2DF0, after the nodes of
    /// `buff` for it (27444F8, 27418C0, 2744620).
    fn emit_buff(&mut self, event: UnitEvent, buff: BuffId) {
        let given = Layer {
            buff: Some(buff),
            ..Layer::default()
        };
        self.emit(event, buff.target, given);
    }

    /// Buff.OnFinish 2744500 of one that has left the list: those derived from it since its end go, and
    /// its nodes run. It stays an object until [`Self::recycle_buffs`] of the next frame (275AB44).
    fn run_finish(&mut self, buff: BuffId) {
        self.end_derived(buff.target, buff.uid, true);
        self.run_buff(BuffEvent::BuffFinish, buff);
        self.finished_buffs.push((self.fixed_frame_cnt, buff));
    }

    /// _UpdateDelayToRecycleBuffContainer 26D9620.
    pub(in crate::engine) fn recycle_buffs(&mut self) {
        let now = self.fixed_frame_cnt;
        let due = self
            .finished_buffs
            .iter()
            .take_while(|(frame, _)| *frame != now);
        let due = due.count();
        for (_, BuffId { target, uid }) in self.finished_buffs.drain(..due).collect::<Vec<_>>() {
            if self.any_unit(target).is_some() {
                self.unit_mut(target).buffs.recycle(uid);
            }
        }
    }

    /// Whether `buff` is still an object.
    pub(in crate::engine) fn has_buff(&self, buff: BuffId) -> bool {
        let unit = self.any_unit(buff.target);
        unit.is_some_and(|unit| unit.buffs.has(buff.uid))
    }

    /// Buff.AddDerivedBuffSafe 2743B60. One that comes after the end of `parent` is not derived from it,
    /// and ends at once if it `ends` with it (2743BFC-C24).
    pub(crate) fn derive(&mut self, new: BuffId, parent: BuffId, ends: bool) {
        if !self.unit(parent.target).buffs.is_finished(parent.uid) {
            self.unit_mut(new.target).buffs.derive(new.uid, parent.uid);
        } else if ends {
            self.end_buff(new.target, new.uid);
        }
    }

    /// Buff.ClearDerivedBuffsIfNot 2741E60: each one that is derived from `buff` ends.
    pub(crate) fn end_derived(&mut self, id: InstanceId, buff: u32, updates: bool) {
        for derived in self.unit(id).buffs.derived(buff) {
            self.mark_finish(id, derived, updates);
        }
    }

    /// BuffContainer.ClearWithWhiteList 275AB90: every buff with another key than these ends and finishes
    /// before the next one does (275AA18). None of a group acts in between (275B1DC). What comes meanwhile
    /// with another key goes without an end of its own (275B480-574, 275B6E0).
    pub(crate) fn clear_but(&mut self, id: InstanceId, kept: &[String]) {
        self.walk(id, false, |battle, buff| {
            if battle.unit(id).buffs.other(buff, kept) {
                battle.mark_finish(id, buff, false);
                battle.finish_buff(id, buff);
            }
        });
        while let Some(change) = self.unit_mut(id).buffs.drop_other(kept) {
            self.retouch(id, change, None);
        }
    }

    /// Unit.OnFinish 2BCEC0C, once the state machine has stopped and before the block of a unit that does
    /// not die ends. Entity.OnFinish 27C0148 comes first: the killer and the pool hear of a death, then
    /// the buffs of the end. Clear 275A30C does to all of them what [`Self::clear_but`] does. So the
    /// finish of one finds what the later ones still give, and the end of one that held a mode still
    /// switches back, which puts the talents of the default mode on the unit until it is through. The
    /// abilities leave last, those of the operator before those of its mode (94-p56c #1442027-38), and
    /// the auras with them. Then the battle hears of it (26E6AAC).
    pub(super) fn leave(&mut self, id: InstanceId, reason: Reason, killer: Option<InstanceId>) {
        if let Reason::Death = reason {
            if let Some(killer) = killer {
                let given = Layer {
                    target: Some(ObjectPtr::new(self, id)),
                    ..Layer::default()
                };
                self.raise(BuffEvent::TargetKilled, killer, given);
            }
            self.emit(UnitEvent::Death, id, Layer::default());
        }
        self.raise_finish(id, reason, killer);
        self.clear_but(id, &[]);
        self.detach_talents(id, false);
        self.emit(UnitEvent::Finish, id, Layer::default());
        self.detach_talents(id, true);
        self.drop_casts(id);
        self.emit(BattleEvent::UnitFinish, id, Layer::default());
    }
}
