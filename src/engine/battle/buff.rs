use super::{BattleController, Reason};
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{Arg, BattleEvent, BoardRef, Buff, Flag, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::entity::{
    AbilityBuff, AbilityPtr, BuffData, BuffState, BuffTemplate, Buffs, Given, Joined, Limits,
};
use crate::parts::effect::{Effect, Index};
use crate::stage::map::MotionMode;
use crate::trace::{Event, log_string, token};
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
    /// Nothing changes if the key is not one word.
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
        if token(&buff.key).is_none() {
            return Err(BuffError {
                key: buff.key,
                field: "key",
                rule: "require one word without control characters",
            });
        }
        let given = AbilityBuff {
            data: Arc::new(buff.into()),
            board: Arc::default(),
        };
        Ok(self.new_buff(target, source, &given, None))
    }

    /// The next buff of these data for `target` in this `group`, with a board of its own and the nodes of its
    /// template (273FAF4).
    fn reset_buff(
        &mut self,
        (target, source): (InstanceId, Option<InstanceId>),
        group: Option<String>,
        data: &Arc<BuffData>,
        board: crate::engine::Blackboard,
        (ability, projectile): (Option<&AbilityPtr>, Option<ObjectPtr>),
    ) -> BuffState {
        let run = Arc::clone(&self.running_game().run);
        let given = Given {
            source: source.map(|id| ObjectPtr::new(self, id)),
            ability: ability.cloned(),
            projectile,
            group,
            heavy: self.is_enemy(target) && self.unit(target).mass_level() >= 4,
            slows: data.is_resistable() && data.template.as_ref() != Some(&run.stage.slowing),
            breaks: {
                let mut buffs = run.stage.breaks.values().flat_map(|row| &row.buffs);
                buffs.any(|own| *own == data.key)
            },
        };
        let none = BuffTemplate::default();
        let template = data.template.as_ref();
        let template = template.map_or(&none, |key| &run.templates[key]);
        let uid = self.next_buff();
        let copy = self.boards.insert(board);
        let board = (self.boards.get(&copy), copy.clone());
        let source = source.and_then(|id| self.any_unit(id));
        let has = |attribute| Some(source?.get(attribute));
        let mut new = BuffState::reset(uid, given, data, board, has, template);
        // 274070C, before it is among the buffs of its unit.
        if let Some(source) = source {
            new.saved = source.attributes.take_snapshot(&source.buffs);
        }
        new
    }

    /// The next UID. Buff.OnAllocate 27440F4 counts the buffs of all units together.
    fn next_buff(&mut self) -> u32 {
        self.buff_counter += 1;
        self.buff_counter
    }

    pub(super) fn attach_mode_talents(&mut self, id: InstanceId) {
        self.visit_talents(id, true, true, self.unit(id).dummy);
    }
    pub(super) fn detach_talents(&mut self, id: InstanceId, modal: bool) {
        self.visit_talents(id, modal, false, self.unit(id).dummy);
    }
    fn visit_talents(&mut self, id: InstanceId, modal: bool, attach: bool, dummy: bool) {
        for i in 0..self.unit(id).talents.len() {
            let talent = &self.unit(id).talents[i];
            if !talent.valid
                || dummy && !talent.spec.dummy
                || modal != talent.spec.mode.is_some()
                // UnitMode.OnInactivate 2BCC004 checks the ability again after ClearAbilities.
                || modal && !attach && !dummy && !talent.spec.class.attached(self, id, i)
                || talent
                    .spec
                    .mode
                    .is_some_and(|m| m != self.unit(id).mode_index())
            {
                continue;
            }
            self.mount_talent(id, i, attach);
        }
    }
    /// Character.traitAbility 302D98C is the component, even before attachment.
    pub(crate) fn own_trait_ability(&self, id: InstanceId) -> Option<crate::entity::AbilityRef> {
        if !self.is_character(id) {
            return None;
        }
        let op = &self.game()?.run.squad[self.character(id).data];
        let key = op.own_trait.first()?;
        Some(self.unit(id).parts[key.0].clone())
    }
    pub(crate) fn attach_trait(&mut self, id: InstanceId) {
        let run = Arc::clone(&self.running_game().run);
        for key in &run.squad[self.character(id).data].own_trait {
            let a = self.unit(id).parts[key.0].clone();
            self.attach_ability(&a, id, false);
        }
    }

    /// Its state machine starts, then Entity.OnBorn (27BFE2C-48), what its common abilities give (2BCFA84),
    /// BattleController.OnUnitBorn 26E6870 and the buffs again (2BCFAC4).
    pub(crate) fn common_born(&mut self, id: InstanceId) {
        // Entity.OnBorn 27BFD78 samples again after tile entry, before the state machine starts.
        if self.trace().is_some() {
            self.record(Event::Panel {
                uid: self.instance_uid(id),
                hp: self.unit(id).hp.raw_value(),
                slots: Box::new(self.unit(id).attributes.raw),
            });
        }
        self.start_state(id, self.first_state(id));
        self.emit(UnitEvent::Born, id, Arg::Nothing);
        self.raise(BuffEvent::OwnerBorn, id, Layer::default());
        self.register_unit(id);
        self.birth_commons(id);
        self.emit(BattleEvent::UnitBorn, id, Arg::Nothing);
        self.emit(BattleEvent::UnitPostBorn, id, Arg::Nothing);
        self.raise(BuffEvent::OwnerPostBorn, id, Layer::default());
    }

    /// Once for each allocation. Its abilities hear of it first (T8).
    pub(crate) fn common_locate(&mut self, id: InstanceId) {
        if !std::mem::replace(&mut self.unit_mut(id).located, true) {
            self.owner_located(id);
        }
    }

    pub(crate) fn new_buff_from_boards(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        data: &Arc<BuffData>,
        board: &BoardRef,
        extra: Option<&BoardRef>,
        ability: Option<&AbilityPtr>,
    ) -> Option<BuffId> {
        let board = data.join_boards(self.boards.get(board), extra.map(|b| self.boards.get(b)));
        self.create_buff((target, source), data, board, ability, None)
    }

    pub(crate) fn buff_projectile(&self, BuffId { target, uid }: BuffId) -> Option<ObjectPtr> {
        self.any_unit(target)?
            .buffs
            .state(uid)?
            .projectile
            .filter(|p| p.lock(self).is_some())
    }

    /// The ability of a buff, which can be gone by now.
    pub(crate) fn buff_ability(&self, BuffId { target, uid }: BuffId) -> Option<AbilityPtr> {
        self.any_unit(target)?.buffs.ability(uid).cloned()
    }

    pub(crate) fn new_buff(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        given: &AbilityBuff,
        ability: Option<&AbilityPtr>,
    ) -> Option<BuffId> {
        let board = given.data.join(&given.board);
        self.create_buff((target, source), &given.data, board, ability, None)
    }
    /// BuffContainer.NewBuff 274D45C.
    pub(crate) fn create_buff(
        &mut self,
        (target, source): (InstanceId, Option<InstanceId>),
        data: &Arc<BuffData>,
        board: crate::engine::Blackboard,
        ability: Option<&AbilityPtr>,
        projectile: Option<ObjectPtr>,
    ) -> Option<BuffId> {
        self.create_buff_with_effect((target, source), data, board, ability, projectile, None)
    }
    /// 31B224C / 2BEE450: resolve the override or template key before the buff can start.
    pub(crate) fn create_buff_with_effect(
        &mut self,
        (target, source): (InstanceId, Option<InstanceId>),
        data: &Arc<BuffData>,
        board: crate::engine::Blackboard,
        ability: Option<&AbilityPtr>,
        projectile: Option<ObjectPtr>,
        effect: Option<(Effect, Arc<Index>)>,
    ) -> Option<BuffId> {
        let uid = self.instance_uid(target);
        let new = self.make_buff((target, source), data, board, ability, projectile, effect);
        let buff = new.map_or(0, |own| own.uid);
        self.record(Event::BuffOn { uid, buff });
        new
    }
    fn make_buff(
        &mut self,
        (target, source): (InstanceId, Option<InstanceId>),
        data: &Arc<BuffData>,
        board: crate::engine::Blackboard,
        ability: Option<&AbilityPtr>,
        projectile: Option<ObjectPtr>,
        effect: Option<(Effect, Arc<Index>)>,
    ) -> Option<BuffId> {
        self.finish_buffs(target);
        let unit = self.unit(target);
        // 274DFA0 and 274E1B0 ask how it goes by itself, without the flags.
        let walks = self.is_enemy(target);
        let walks = walks.then(|| self.enemy(target).motion == MotionMode::Walk);
        let giver = source.and_then(|id| self.any_unit(id));
        let masks = data.masks;
        if !unit.takes(&masks, walks, giver) {
            return None;
        }
        // 273FB20-FCE8: only a Character has a card.
        let operator = source.filter(|&id| !self.is_enemy(id));
        let card = operator.map(|id| self.character(id).card_uid);
        let group = self.unit_mut(target).buffs.group_key(data, card);
        let mut next = self.reset_buff((target, source), group, data, board, (ability, projectile));
        // 273F370 → 2BEE46C: an explicit node override takes precedence over BuffData.
        next.effect = effect
            .or_else(|| {
                let key = data.override_effect.as_ref()?;
                let index = self.game()?.run.buff_effects.as_ref()?;
                index.knows(key).then(|| (key.clone(), index.clone()))
            })
            .filter(|(key, _)| !key.is_empty());
        self.record(Event::BuffNew {
            uid: self.instance_uid(target),
            buff: next.uid,
            source: source.map_or(0, |id| self.instance_uid(id)),
            key: data.key.clone(),
        });
        if data.is_resistable() && self.unit(target).has(Flag::AntiStatusResistable) {
            return None;
        }
        let uid = next.uid;
        self.unit_mut(target).buffs.add(next);
        let own = BuffId { target, uid };
        // 274D6F8. One that its unit gets before that starts in [`Self::tick_buff`].
        let starts = self.unit(target).inited;
        if starts {
            self.start_buff(own);
        }
        self.ward_off(target, masks.antis);
        let finished = self.unit(target).buffs.is_finished(uid);
        // 274D738: without a start it is left to the next check. A start that recycles the unit takes the buff
        // from here, but it has started all the same.
        if finished && !starts {
            return Some(own);
        }
        if finished || !self.join_group(own) {
            self.remove_finished(own);
            return None;
        }
        match self.unit(target).buffs.group(uid).map(str::to_owned) {
            Some(group) => self.update_group(target, &group),
            None => self.enable_buff(own, true),
        }
        Some(own)
    }

    /// Buff.OnStart 274440C.
    fn start_buff(&mut self, own: BuffId) {
        self.run_buff(BuffEvent::BuffStart, own);
        self.unit_mut(own.target).buffs.start(own.uid);
        self.raise_other_start(own);
        self.emit_buff(UnitEvent::BuffStart, own);
        self.add_buff_effect(own);
    }

    /// 27BE6E4: the first holder alone calls the entity overload (26E235C).
    fn add_buff_effect(&mut self, BuffId { target, uid }: BuffId) {
        let buffs = &self.unit(target).buffs;
        let Some((key, index)) = buffs.state(uid).and_then(|b| b.effect.clone()) else {
            return;
        };
        if buffs.is_finished(uid) {
            return;
        }
        let source = buffs.source(uid).and_then(|s| s.lock(self));
        if let Some((_, n)) = self.unit_mut(target).buffs.effects.get_mut(&key) {
            *n += 1;
        } else if !index.knows(&key) {
            self.refuse_effect(key.to_string());
        } else if let Some(effect) = index.create(self, &key, source, Some(target), false) {
            self.unit_mut(target).buffs.effects.insert(key, (effect, 1));
        }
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
                let mut buffs = std::mem::take(&mut self.unit_mut(target).buffs);
                self.take_snapshot(&mut buffs, first, (target, &self.unit(target).attributes));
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

    /// Buff.MarkFinish 274199C: its nodes for that come first, once, and an end that they or anything until the
    /// mark brings goes through at once (2741A34-AB0). Then it stops acting, which updates the attributes, and
    /// is marked only after that. So whatever the update of the HP brings about finds a buff that neither acts
    /// nor has ended. Those derived from it are marked with it (2741ABC), and then the next one of its group
    /// acts, unless `updates` is false (2741AC0-D8). Its finish waits for [`Self::finish_buffs`]. Returns
    /// whether it was not marked yet.
    ///
    /// One that its unit still had at its recycle ends too, and those derived from it. In native it also stops
    /// acting only now, for whoever has its container by then, which is left out.
    pub(crate) fn mark_finish(&mut self, own: BuffId, updates: bool) -> bool {
        let BuffId { target, uid } = own;
        if !self.has_buff(own) {
            let Some((unit, derived)) = self.stranded_buffs.remove(&uid) else {
                return false;
            };
            self.record(Event::BuffOff {
                uid: unit,
                buff: uid,
            });
            for next in derived {
                self.mark_finish(next, updates);
            }
            return true;
        }
        if self.unit(target).buffs.is_marked(uid) {
            return false;
        }
        if !self.unit(target).buffs.is_finishing(uid) {
            // Until the frame is over, a unit that was recycled in it has the buff but no UID.
            let stranded = self.stranded_buffs.get(&uid).map(|(unit, _)| *unit);
            self.record(Event::BuffOff {
                uid: stranded.unwrap_or_else(|| self.instance_uid(target)),
                buff: uid,
            });
            self.unit_mut(target).buffs.begin_finish(uid);
            self.run_buff(BuffEvent::BuffBeforeFinish, own);
        }
        self.enable_buff(own, false);
        self.unit_mut(target).buffs.mark(uid);
        self.stranded_buffs.remove(&uid);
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

    /// Buff.OnTick 2744640. One that has come before its unit was initialized starts here (27446E0). It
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
    pub(crate) fn trigger_buff(&mut self, buff: BuffId) {
        if !self.unit_mut(buff.target).buffs.begin_trigger(buff.uid) {
            return;
        }
        self.run_buff(BuffEvent::BuffTrigger, buff);
        self.emit_buff(UnitEvent::BuffTrigger, buff);
        self.unit_mut(buff.target).buffs.triggered(buff.uid);
    }

    /// BuffContainer._CheckFinishedBuffs 274D7E4: those that have ended finish, the last one of the list
    /// first (8C9C8FC), and leave their groups after that. The finish of one can bring a buff, before
    /// which the others finish.
    pub(crate) fn finish_buffs(&mut self, id: InstanceId) {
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
        // 27C2EC4 / 27BEC78: the last release follows the finish listeners.
        let buffs = &mut self.unit_mut(own.target).buffs;
        if let Some((key, _)) = buffs.state(own.uid).and_then(|b| b.effect.clone()) {
            if let Some((_, count)) = buffs.effects.get_mut(&key) {
                *count -= 1;
                if *count == 0 {
                    buffs.effects.remove(&key);
                }
            }
        }
        self.finished_buffs.push((self.fixed_frame_cnt, own));
    }

    /// Entity.OnBuffStart 27C2B18, OnBuffTrigger 27C2F78 or OnBuffFinish 27C2DF0, after the nodes of
    /// `buff` for it (27444F8, 27418C0, 2744620).
    fn emit_buff(&mut self, event: UnitEvent, buff: BuffId) {
        self.emit(event, buff.target, Arg::Buff(buff));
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

    /// SetSpShowedBuff 2BC60A0/2BC6150: the advanced overload leaves the countdown untouched.
    pub(crate) fn set_sp_showed_buff(
        &mut self,
        id: InstanceId,
        buff: Option<BuffId>,
        countdown: Option<bool>,
    ) {
        let unit = self.unit_mut(id);
        unit.sp_showed_buff = buff;
        if let Some(value) = countdown {
            unit.sp_countdown = value;
        }
    }
    /// 2BC67B8 checks the buff object, even after it has left the enabled list.
    pub(crate) fn has_sp_showed_buff(&self, id: InstanceId) -> bool {
        self.unit(id)
            .sp_showed_buff
            .is_some_and(|buff| self.has_buff(buff))
    }

    /// Whether `buff` is still an object.
    pub(crate) fn has_buff(&self, buff: BuffId) -> bool {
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
            self.mark_finish(next, updates);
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
    /// switches back, which puts the talents of the default mode on the unit until it is through.
    /// ClearAbilities removes all abilities in reverse attachment order, before ON_FINISH.
    pub(crate) fn leave(&mut self, id: InstanceId, reason: Reason) {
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
            self.emit(UnitEvent::Death, id, Arg::Nothing);
        }
        self.raise_finish(id, reason, killer);
        self.clear_buffs(id);
        // 27C03E4-41C.
        self.drop_casts(id);
        self.stop_recovery(id);
        self.emit(UnitEvent::Finish, id, Arg::Nothing);
        self.unit_mut(id).set_fly_hit(false); // 2BCECF8 → 26A5D70.
        // 2BCED08: finish callbacks can reattach abilities after ClearAbilities.
        self.detach_mode(id, false);
        // 27DC83C-908, the first of those who hear of it.
        self.record(Event::Log {
            log_type: 3,
            source: self.unit_ref(Some(id)),
            target: self.unit_ref(None),
            delta: 0,
            after: 0,
            extra: (reason as i32).to_string(),
            extra2: log_string(None),
        });
        self.emit(BattleEvent::UnitFinish, id, Arg::Nothing);
    }
}
