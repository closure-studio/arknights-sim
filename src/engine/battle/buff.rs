use super::{BattleController, Reason};
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{BattleEvent, Buff, Flag, Fp, InstanceId, Listener, ObjectPtr, UnitEvent};
use crate::entity::{
    AbilityBuff, BuffState, BuffTemplate, Buffs, FLAGS, Given, Joined, Limits, Reach, Unit,
};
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

/// The source of a buff, if it has one, and its card, if it is an operator.
type Giver = (Option<InstanceId>, Option<u32>);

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
    /// on return, unless another buff with its key acts, for which it then waits. A cast that is running
    /// keeps its clip, its event and its end. A change of [`Attribute::MaxHp`] that leaves no HP kills
    /// `target` in this call, and the ID then names no buff. Returns `None` if `target` does not take
    /// the buff, as the buffs that it has with this key decide, or if its lifetime is zero within the
    /// tolerance of 42950 raw (273E870), so that it is over once it has started. One below zero has no
    /// end.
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
    /// - the key is not one word;
    /// - it changes an attribute or has a flag that nothing in a battle reads yet;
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
    ) -> Result<Option<BuffId>, BuffError> {
        self.require_on_field("add_buff", target);
        let unit = self.unit(target);
        let mut unread = buff.modifiers.iter();
        let unread = unread.find_map(|own| own.attribute.row().missing);
        let mut flags = buff.flags.iter();
        let unheard = flags.find_map(|&flag| FLAGS[flag as usize].missing);
        let refusal = if token(&buff.key).is_none() {
            Some(("key", "require one word without control characters"))
        } else if let Some(rule) = unread {
            Some(("modifiers", rule))
        } else if let Some(rule) = unheard {
            Some(("flags", rule))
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
        Ok(self.new_buff(target, source, &given))
    }

    /// The next buff of these data for `target` in this `group`, with a board of its own and the nodes of its
    /// template (273FAF4). `own` is its `target` and its `source`, if that is not on the field yet.
    fn reset_buff(
        &mut self,
        (target, source): (InstanceId, Option<InstanceId>),
        group: Option<String>,
        AbilityBuff { data, board }: &AbilityBuff,
        own: Option<&Unit>,
    ) -> BuffState {
        let run = Arc::clone(&self.running_game().run);
        let given = Given {
            source: source.map(|id| ObjectPtr::new(self, id)),
            group,
            heavy: self.is_enemy(target) && self.unit(target).mass_level() >= 4,
            slows: data.is_resistable() && data.template.as_ref() != Some(&run.stage.slowing),
            breaks: {
                let mut buffs = run.stage.breaks.values().flat_map(|row| &row.buffs);
                buffs.any(|own| own.key == data.key)
            },
        };
        let none = BuffTemplate::default();
        let template = data.template.as_ref();
        let template = template.map_or(&none, |key| &run.templates[key]);
        let uid = self.next_buff();
        let copy = self.boards.insert(data.join(board));
        let board = (self.boards.get(&copy), copy.clone());
        let source = own.or(source.and_then(|id| self.any_unit(id)));
        let has = |attribute| Some(source?.get(attribute));
        let new = BuffState::reset(uid, given, data, board, has, template);
        // 274070C, before it is among the buffs of its unit.
        if let Some(source) = source {
            source.attributes.take_snapshot(&source.buffs);
        }
        new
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
        (talents, card): (&[ActiveTalent], u32),
    ) -> Vec<(usize, ObjectPtr, Option<BuffId>)> {
        let mut granted = Vec::new();
        let own = ObjectPtr::new(self, id);
        let by = (Some(id), Some(card));
        for (index, talent) in talents.iter().enumerate() {
            if talent.mode.is_some_and(|mode| mode != unit.mode) {
                continue;
            }
            for passive in &talent.passives {
                let buff = self.attach(id, unit, by, passive);
                if talent.mode.is_some() {
                    granted.push((index, own, buff));
                }
            }
            let Some((aura, tags)) = talent.global_aura() else {
                continue;
            };
            let run = Arc::clone(&self.running_game().run);
            // 307D898-8F8 reads the length again each time.
            let mut next = 0;
            while let Some(&target) = self.tables().all().get(next) {
                next += 1;
                if !self.tagged(&run, target, tags) {
                    continue;
                }
                let entered = ObjectPtr::new(self, target);
                for passive in &aura.buffs {
                    let buff = self.bring_buff(target, by, passive);
                    granted.push((index, entered, buff));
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
            let born: Listener = Arc::new(move |battle, (unit, _)| {
                battle.deal_global_aura(id, index, unit.expect("it has a unit"));
            });
            // _OnRallyPointLikeSwitch 307FCF0.
            let switched: Listener = Arc::new(move |battle, (unit, _)| {
                let unit = unit.expect("it has a unit");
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
        self.register_unit(id);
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
        if self.is_enemy(id) || !self.alive(id) || self.unit(id).has(Flag::AllyTargetFree) {
            return false;
        }
        let operator = &run.squad[self.character(id).card];
        operator.tags.iter().any(|tag| tags.contains(tag))
    }

    /// [`Self::bring_buff`] for a `unit` that is not on the field yet, with the unit itself as the source
    /// `by`. The buff acts at once, but its start waits for [`Self::tick_buff`] (274D6F8). No event finds the
    /// unit so far.
    fn attach(
        &mut self,
        id: InstanceId,
        unit: &mut Unit,
        by: Giver,
        passive: &AbilityBuff,
    ) -> Option<BuffId> {
        if !unit.takes(&passive.data.masks, None, Some(unit)) {
            return None;
        }
        let group = unit.buffs.group_key(&passive.data, by.1);
        let next = self.reset_buff((id, by.0), group, passive, Some(unit));
        if passive.data.is_resistable() && unit.has(Flag::AntiStatusResistable) {
            return None;
        }
        let uid = next.uid;
        unit.buffs.add(next, None);
        if unit.buffs.group(uid).is_some() {
            let limits = self.limits(&unit.buffs, uid);
            match unit.buffs.join(uid, limits) {
                Joined::Stays => {}
                joined => {
                    if let Joined::Stacks(first) = joined {
                        if self.reload(&mut unit.buffs, first, (id, &unit.attributes)) {
                            unit.restacked(first);
                        }
                    }
                    if let Joined::Assigns(first) = joined {
                        self.take_snapshot(&unit.buffs, first, (id, &unit.attributes));
                        self.assign_board(&unit.buffs, uid, first);
                    }
                    unit.buffs.remove(uid);
                    unit.buffs.recycle(uid);
                    return None;
                }
            }
        }
        unit.buffs.stay(uid);
        self.record(self.buff_on(id, uid, Some(id), passive.data.key.clone()));
        unit.mount(uid);
        Some(BuffId { target: id, uid })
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
                let buff = self.new_buff(id, Some(id), passive);
                let granted = (index, ObjectPtr::new(self, id), buff);
                self.character_mut(id).granted.push(granted);
            }
        }
    }

    /// The talents of the current mode (`modal`) leave with it, once its casts have ended, and a
    /// global aura with its operator. Each takes its buffs off its operator (Ability.DoDetach
    /// 268A3E8), then off those that its aura has reached, in the order in which it has (3070944-9E0,
    /// 307E690-758). One that is leaving keeps them for its own end (268A4E4, 30709B8; 93-p56b battle 4,
    /// F1650).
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
        for buff in granted.into_iter().filter_map(|(.., buff)| buff) {
            if self.alive_or_dying(buff.target) {
                self.remove_buff(buff);
            }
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
        if on == operator.toggled.is_some() {
            return;
        }
        for buff in operator.toggled.take().into_iter().flatten() {
            self.remove_buff(buff);
        }
        if on {
            let put = |passive| self.new_buff(id, Some(id), passive);
            let toggled = buffs.iter().filter_map(put).collect();
            self.character_mut(id).toggled = Some(toggled);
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
                        let met = (talent, ObjectPtr::new(battle, target), None);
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
        let gone = |&(talent, unit, _): &(usize, ObjectPtr, Option<BuffId>)| {
            which(talent) && unit.lock(self) == Some(id)
        };
        let (left, kept): (Vec<_>, _) = granted.partition(gone);
        self.character_mut(owner).granted = kept;
        for buff in left.into_iter().filter_map(|(.., buff)| buff) {
            self.remove_buff(buff);
        }
    }

    /// The validator 3071588 lets a free ally pass, as in [`Self::tagged`]. What has entered is known
    /// to the ability alone, and by its allocation (30715B4-162C).
    fn enters(&self, owner: InstanceId, talent: usize, reach: &Reach, target: InstanceId) -> bool {
        let mut granted = self.character(owner).granted.iter();
        let entered = |&(by, unit, _): &(usize, ObjectPtr, Option<BuffId>)| {
            by == talent && unit.lock(self) == Some(target)
        };
        target != owner
            && !self.is_enemy(target)
            && self.alive(owner)
            && self.alive(target)
            && !granted.any(entered)
            && self.reaches(owner, reach, target)
    }

    /// AuraAbility.DealTargetTouched 3070E9C, GlobalAuraAbility.DealTarget 307F2A8.
    fn grant(&mut self, owner: InstanceId, talent: usize, aura: &Aura, target: InstanceId) {
        let entered = ObjectPtr::new(self, target);
        for passive in &aura.buffs {
            let buff = self.new_buff(target, Some(owner), passive);
            let granted = &mut self.character_mut(owner).granted;
            granted.push((talent, entered, buff));
        }
    }

    /// [`Self::bring_buff`] from a `source` that is on the field, or was.
    pub(crate) fn new_buff(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        given: &AbilityBuff,
    ) -> Option<BuffId> {
        // 273FB20-FCE8: only a Character has a card.
        let operator = source.filter(|&id| !self.is_enemy(id));
        let place = operator.map(|id| self.character(id).card);
        let card = place.map(|place| self.running_game().run.squad[place].member.card);
        self.bring_buff(target, (source, card), given)
    }

    /// BuffContainer.NewBuff 274D45C. Others finish first (274D540), which can bring the talents of a
    /// mode. Then the unit can refuse it, but one that is resistable only once it has a UID (274D658). The
    /// start of the buff runs (274D708) before its modifiers count (274D788, 274D7A4). Like any
    /// `target` that is still an object, an enemy that has died takes it, start and all, for the shots it
    /// has left: 274D6F8 asks whether it is initialized, not whether it is alive (95-p56d battle 1, UID
    /// 50: dead #412389, OnStart #412737, OnEnable #412738).
    ///
    /// One that is over after its start, as a push always is, or that its group does not take finishes at
    /// once, and there is none (274D7AC-B8; 92-p56a battle 0, seq 125368-125384). Only one that stays has
    /// a row.
    fn bring_buff(&mut self, target: InstanceId, by: Giver, given: &AbilityBuff) -> Option<BuffId> {
        self.finish_buffs(target);
        let unit = self.unit(target);
        let walks = self.is_enemy(target).then(|| self.enemy(target).ground);
        let source = by.0.and_then(|id| self.any_unit(id));
        let masks = given.data.masks;
        if !unit.takes(&masks, walks, source) {
            return None;
        }
        let group = self.unit_mut(target).buffs.group_key(&given.data, by.1);
        let next = self.reset_buff((target, by.0), group, given, None);
        if given.data.is_resistable() && self.unit(target).has(Flag::AntiStatusResistable) {
            return None;
        }
        let uid = next.uid;
        let row = self.buff_on(target, uid, by.0, given.data.key.clone());
        self.unit_mut(target).buffs.add(next, Some(row));
        let own = BuffId { target, uid };
        self.start_buff(own);
        self.ward_off(target, masks.antis);
        if self.unit(target).buffs.is_finished(uid) || !self.join_group(own) {
            self.remove_finished(own);
            return None;
        }
        self.unit_mut(target).buffs.stay(uid);
        match self.unit(target).buffs.group(uid).map(str::to_owned) {
            Some(group) => self.update_group(target, &group),
            None => self.enable_buff(own, true),
        }
        self.show_buff(own);
        Some(own)
    }

    /// Buff.OnStart 274440C.
    fn start_buff(&mut self, own: BuffId) {
        self.run_buff(BuffEvent::BuffStart, own);
        self.unit_mut(own.target).buffs.start(own.uid);
        self.raise_other_start(own);
        self.emit_buff(UnitEvent::BuffStart, own);
    }

    /// Whether its group takes the new buff `own`, or it has none.
    fn join_group(&mut self, BuffId { target, uid }: BuffId) -> bool {
        let buffs = &self.unit(target).buffs;
        if buffs.group(uid).is_none() {
            return true;
        }
        let limits = self.limits(buffs, uid);
        let joined = self.unit_mut(target).buffs.join(uid, limits);
        match joined {
            Joined::Stacks(uid) => self.restack_buff(BuffId { target, uid }),
            Joined::Assigns(first) => {
                let unit = self.unit(target);
                self.take_snapshot(&unit.buffs, first, (target, &unit.attributes));
                let buffs = std::mem::take(&mut self.unit_mut(target).buffs);
                self.assign_board(&buffs, uid, first);
                self.unit_mut(target).buffs = buffs;
            }
            Joined::Stays | Joined::Leaves => {}
        }
        joined == Joined::Stays
    }

    /// 274CAE0-B10: the buff `first`, which the new one extends, takes the entries of its board.
    fn assign_board(&mut self, buffs: &Buffs, new: u32, first: u32) {
        let new = self.board(buffs.board(new)).clone();
        if let Some(own) = buffs.board(first) {
            self.boards.get_mut(own).assign(&new);
        }
    }

    fn limits(&self, buffs: &Buffs, uid: u32) -> Limits {
        let data = buffs.data(uid).expect("it has just come");
        data.limits(self.board(buffs.board(uid)))
    }

    /// OverrideGroup._DoUpdateInternal 274CB74: the first one of the group that has not ended acts, and
    /// each other one stops. Whatever that brings about finds those behind it as they were.
    pub(super) fn update_group(&mut self, id: InstanceId, group: &str) {
        let mut found = false;
        let mut at = 0;
        while let Some(uid) = self.unit(id).buffs.queued(group, at) {
            let acts = !found && !self.unit(id).buffs.is_finished(uid);
            found |= acts;
            self.enable_buff(BuffId { target: id, uid }, acts);
            at += 1;
        }
    }

    /// Buff.set_isEnabled 273E4EC.
    fn enable_buff(&mut self, own: BuffId, on: bool) {
        let switched = self.unit_mut(own.target).enable(own.uid, on);
        self.switch_buff(own, switched);
    }

    /// Buff.OnEnable 2744224 or OnDisable 2744318, if whether `own` acts has `switched`: its unit changes
    /// before its nodes run.
    fn switch_buff(&mut self, own: BuffId, switched: Option<bool>) {
        if let Some(on) = switched {
            self.modify(own, on);
            let event = match on {
                true => BuffEvent::BuffEnable,
                false => BuffEvent::BuffDisable,
            };
            self.run_buff(event, own);
        }
    }

    /// Buff._DoUpdateStack 2742210.
    fn restack_buff(&mut self, own: BuffId) {
        let mut buffs = std::mem::take(&mut self.unit_mut(own.target).buffs);
        let unit = (own.target, &self.unit(own.target).attributes);
        let reloaded = self.reload(&mut buffs, own.uid, unit);
        self.unit_mut(own.target).buffs = buffs;
        if reloaded {
            self.remodify(own);
        }
    }

    /// Records that `own` has come, unless it is there already or does not stay.
    pub(super) fn show_buff(&mut self, own: BuffId) {
        let row = self.unit_mut(own.target).buffs.show(own.uid);
        row.into_iter().for_each(|row| self.record(row));
    }

    fn buff_on(&self, id: InstanceId, buff: u32, source: Option<InstanceId>, key: String) -> Event {
        Event::BuffOn {
            uid: self.instance_uid(id),
            buff,
            source: source.map_or(0, |id| self.instance_uid(id)),
            key,
        }
    }

    /// Takes one buff off its unit. Returns whether it was still there. As the end of any buff, this
    /// can kill the unit, see [`Self::add_buff`].
    pub fn remove_buff(&mut self, buff: BuffId) -> bool {
        // BuffContainer.RemoveBuff 274E864.
        let unit = self.any_unit(buff.target);
        unit.is_some_and(|unit| unit.buffs.mapped(buff.uid)) && self.mark_finish(buff, true)
    }

    /// Takes every buff with this key off `target`, as [`Self::remove_buff`] does, in the order of the
    /// list. The next one of the key acts in between, and changes the attributes, until it goes
    /// too. Returns whether there was one.
    ///
    /// # Panics
    ///
    /// Panics if `target` does not name a unit, or names one that has died, withdrawn or left
    /// through the exit.
    pub fn remove_buff_by_key(&mut self, target: InstanceId, key: &str) -> bool {
        self.require_on_field("remove_buff_by_key", target);
        self.remove_buffs(target, key, None)
    }

    /// Buff.MarkFinish 274199C: its nodes for that come first, and an end that they bring goes through at
    /// once (2741A34). Then it stops acting, which updates the attributes, and is marked only after that.
    /// So whatever the update of the HP brings about finds a buff that neither acts nor has ended. Those
    /// derived from it are marked with it (2741ABC), and then the next one of its group acts, unless
    /// `updates` is false (2741AC0-D8). Its finish waits for [`Self::finish_buffs`]. Returns whether it
    /// was not marked yet.
    pub(crate) fn mark_finish(&mut self, own: BuffId, updates: bool) -> bool {
        let BuffId { target, uid } = own;
        if self.unit(target).buffs.is_marked(uid) {
            return false;
        }
        let event = BuffEvent::BuffBeforeFinish;
        if !self.unit(target).buffs.runs(uid, event) {
            self.run_buff(event, own);
        }
        self.show_buff(own);
        if self.unit_mut(target).buffs.hide(uid) {
            self.record(Event::BuffOff {
                uid: self.instance_uid(target),
                buff: uid,
            });
        }
        self.enable_buff(own, false);
        self.unit_mut(target).buffs.mark(uid);
        self.end_derived(own, updates);
        // Buff._UpdateOverrideMap 2742010, whether or not its group has it.
        let group = self.unit(target).buffs.group(uid).filter(|_| updates);
        if let Some(group) = group.map(str::to_owned) {
            self.update_group(target, &group);
        }
        true
    }

    /// Buff.DecStackCntOrMarkFinish 27420BC: it loses `count` of its stack, or all of it if its time is
    /// `over` and its data say so, and ends without any.
    pub(crate) fn unstack_buff(&mut self, own: BuffId, count: i32, over: bool, updates: bool) {
        let buffs = &mut self.unit_mut(own.target).buffs;
        if buffs.unstack(own.uid, count, over) {
            self.restack_buff(own);
        } else {
            self.mark_finish(own, updates);
        }
    }

    /// The two passes of BuffContainer.Tick 2759B6C, in the order of the list. One that is over ends at
    /// once (274199C), before the next one counts down. A pass walks a copy of the list
    /// (8C9C588-61C), because the end of one can take others off it, all of them if the unit dies. The
    /// second one finds those that have come in the first.
    pub(super) fn tick_buffs(&mut self, id: InstanceId, dt: Fp) {
        self.walk(id, false, |battle, uid| {
            let own = BuffId { target: id, uid };
            if battle.unit(id).buffs.is_unwanted(uid) {
                battle.remove_finished(own);
            } else {
                battle.tick_buff(own, dt);
            }
        });
        self.walk(id, false, |battle, uid| {
            // Buff.OnLateTick 2744B54.
            if battle.unit_mut(id).buffs.is_late(uid) {
                let own = BuffId { target: id, uid };
                battle.run_buff(BuffEvent::BuffLateEnable, own);
                battle.raise_other(own, &[BuffEvent::OtherBuffLateEnable]);
            }
        });
    }

    /// Buff.OnTick 2744640. One that has come before its unit was on the field starts here (27446E0). It
    /// triggers before its time is over, at most once in an update.
    fn tick_buff(&mut self, buff: BuffId, dt: Fp) {
        let BuffId { target, uid } = buff;
        if self.unit(target).buffs.waits(uid) {
            self.start_buff(buff);
        }
        if self.unit(target).buffs.is_finished(uid) {
            return;
        }
        let dt = self.unit(target).buff_time(uid, dt);
        let switched = self.unit_mut(target).reconsider(uid);
        self.switch_buff(buff, switched);
        if self.unit_mut(target).buffs.triggers(uid, dt) {
            self.trigger_buff(buff);
        }
        if self.unit_mut(target).buffs.count_down(uid, dt) {
            self.unstack_buff(buff, 1, true, true);
        }
        self.unit_mut(target).buffs.age(uid, dt);
    }

    /// Buff.OnTrigger 2741800.
    pub(super) fn trigger_buff(&mut self, buff: BuffId) {
        self.run_buff(BuffEvent::BuffTrigger, buff);
        self.emit_buff(UnitEvent::BuffTrigger, buff);
        self.unit_mut(buff.target).buffs.triggered(buff.uid);
    }

    /// BuffContainer._CheckFinishedBuffs 274D7E4: those that have ended finish, the last one of the list
    /// first (8C9C8FC), and leave their groups after that. The finish of one can bring a buff, before
    /// which the others finish.
    pub(super) fn finish_buffs(&mut self, id: InstanceId) {
        if !self.unit(id).buffs.has_ended() {
            return;
        }
        self.walk(id, true, |battle, uid| {
            let buffs = &battle.unit(id).buffs;
            if !buffs.has(uid) || !buffs.is_finished(uid) {
                return;
            }
            battle.remove_finished(BuffId { target: id, uid });
            if let Some(group) = battle.unit_mut(id).buffs.quit(uid) {
                battle.update_group(id, &group);
            }
        });
        self.unit_mut(id).buffs.forget_recycled();
    }

    /// BuffContainer._FinishAndRemoveBuff 274E788: neither the list nor the map has it in its finish.
    fn remove_finished(&mut self, own: BuffId) {
        self.unit_mut(own.target).buffs.remove(own.uid);
        self.finish_buff(own, true);
    }

    /// BuffContainer._FinishBuff 275AA18 with Buff.OnFinish 2744500, which comes once: those derived from
    /// it since its end go, its nodes run, and its attributes are updated once more. It stays an object
    /// until [`Self::recycle_buffs`] of the next frame (275AB44).
    fn finish_buff(&mut self, own: BuffId, updates: bool) {
        self.mark_finish(own, updates);
        if !self.unit_mut(own.target).buffs.finish(own.uid) {
            return;
        }
        self.end_derived(own, true);
        self.run_buff(BuffEvent::BuffFinish, own);
        self.modify(own, false);
        self.emit_buff(UnitEvent::BuffFinish, own);
        self.finished_buffs.push((self.fixed_frame_cnt, own));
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
        let is_finished = |battle: &Self| {
            let unit = battle.any_unit(parent.target);
            unit.is_none_or(|unit| unit.buffs.is_finished(parent.uid))
        };
        if is_finished(self) {
            self.mark_finish(parent, true);
            if ends {
                self.mark_finish(new, true);
            }
        } else if new != parent {
            self.unit_mut(parent.target).buffs.derive(new, parent.uid);
        }
    }

    /// Buff.ClearDerivedBuffsIfNot 2741E60: each one that is derived from `own` is marked as finished,
    /// also those that come meanwhile.
    pub(crate) fn end_derived(&mut self, own: BuffId, updates: bool) {
        let mut at = 0;
        while let Some(next) = self.unit(own.target).buffs.derived(own.uid, at) {
            if self.has_buff(next) {
                self.mark_finish(next, updates);
            }
            at += 1;
        }
        self.unit_mut(own.target).buffs.forget_derived(own.uid);
    }

    /// BuffContainer.Clear 275A30C: every buff finishes, each before the next one ends (275A540), while
    /// the list and the groups still have them all. Only then those go.
    pub(crate) fn clear_buffs(&mut self, id: InstanceId) {
        self.finish_others(id, &[]);
        self.unit_mut(id).buffs.clear();
    }

    /// BuffContainer.ClearWithWhiteList 275AB90: as [`Self::clear_buffs`], but the buffs with these keys
    /// stay, and those with the key of a durable one unless `durable` ones go too (275AD7C-AF74). None of
    /// a group acts for one that goes (275B1DC).
    pub(crate) fn clear_buffs_but(&mut self, id: InstanceId, kept: &[String], durable: bool) {
        let mut keys = kept.to_vec();
        if !durable {
            self.walk(id, false, |battle, uid| {
                let data = battle.unit(id).buffs.data(uid);
                keys.extend(
                    data.filter(|data| data.durable)
                        .map(|data| data.key.clone()),
                );
            });
        }
        let kept = self.finish_others(id, &keys);
        self.unit_mut(id).buffs.keep(&keys, &kept);
    }

    /// The two walks of a clearing. The second one takes what has come meanwhile, without an end or a
    /// finish (275B480-574). Returns the ones with these `keys`.
    fn finish_others(&mut self, id: InstanceId, keys: &[String]) -> Vec<u32> {
        let mut kept = Vec::new();
        let mut goes = |battle: &Self, uid| {
            let data = battle.unit(id).buffs.data(uid);
            let goes = data.is_some_and(|data| !keys.contains(&data.key));
            if data.is_some() && !goes && !kept.contains(&uid) {
                kept.push(uid);
            }
            goes
        };
        self.walk(id, false, |battle, uid| {
            if goes(battle, uid) {
                battle.finish_buff(BuffId { target: id, uid }, false);
            }
        });
        self.walk(id, false, |battle, uid| {
            if !battle.unit(id).buffs.has_left(uid) && goes(battle, uid) {
                battle.unit_mut(id).buffs.enable(uid, false, false);
                battle.modify(BuffId { target: id, uid }, false);
                battle.unit_mut(id).buffs.recycle(uid);
            }
        });
        kept
    }

    /// Unit.OnFinish 2BCEC0C, once the state machine has stopped. Entity.OnFinish 27C0148 comes first: the killer and the pool hear of a death, then
    /// the buffs of the end. In [`Self::clear_buffs`] the finish of one finds what the later ones still
    /// give, and the end of one that held a mode still
    /// switches back, which puts the talents of the default mode on the unit until it is through. The
    /// abilities leave last, those of the operator before those of its mode (94-p56c #1442027-38), and
    /// the auras with them. Then the battle hears of it (26E6AAC).
    pub(super) fn leave(&mut self, id: InstanceId, reason: Reason) {
        // Whoever is on top (27C0220), whatever the modifier says.
        let killer = self.context.0.top.source;
        let killer = killer.and_then(|killer| killer.lock(self));
        if reason.is_death() {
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
        self.clear_buffs(id);
        self.detach_talents(id, false);
        // 27C03E4-41C.
        self.stop_recovery(id);
        self.emit(UnitEvent::Finish, id, Layer::default());
        self.detach_talents(id, true);
        self.drop_casts(id);
        self.emit(BattleEvent::UnitFinish, id, Layer::default());
    }
}
