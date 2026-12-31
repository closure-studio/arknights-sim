//! What anyone can ask of the buffs of a unit, or do to them. Each service has the filters of the original,
//! which differ: one that has ended or does not act counts for some of them.
use super::BattleController;
use crate::engine::{BlackboardValue, BoardRef, BuffId, Fp, InstanceId};
use crate::entity::Flag;

/// From whom the buffs are that a service means.
#[derive(Clone, Copy, Debug)]
pub(crate) enum By {
    Anyone,
    /// This source alone. `None` stands for those whose source is gone.
    Only(Option<InstanceId>),
}

impl BattleController {
    /// Whether the buffs of `own` still have this one, with this key.
    fn has_key(&self, BuffId { target, uid }: BuffId, key: &str) -> bool {
        let data = self.unit(target).buffs.data(uid);
        data.is_some_and(|data| data.key == key)
    }

    /// Whoever has given this one, unless it is gone (Buff.source 273D1F4).
    fn giver(&self, BuffId { target, uid }: BuffId) -> Option<InstanceId> {
        self.unit(target).buffs.source(uid)?.lock(self)
    }

    /// The buffs of `id` with this key in the order of its list, of which every service takes some.
    fn keyed_buffs(&self, id: InstanceId, key: &str, by: By) -> impl Iterator<Item = BuffId> {
        let own = self.unit(id).buffs.listed();
        let own = own.map(move |uid| BuffId { target: id, uid });
        let from = move |own| match by {
            By::Anyone => true,
            By::Only(source) => self.giver(own) == source,
        };
        own.filter(move |&own| self.has_key(own, key) && from(own))
    }

    /// Those that are enabled, as GetFirstBuffByKey 2750FD4, GetAllBuffsByKey 27520AC, ContainsBuff 2754794,
    /// TryGetBuffCountByKeyFromAllBuffs 27576C4 and those of them for a source ask.
    pub(crate) fn enabled_buffs(
        &self,
        id: InstanceId,
        key: &str,
        by: By,
    ) -> impl Iterator<Item = BuffId> {
        let buffs = &self.unit(id).buffs;
        let keyed = self.keyed_buffs(id, key, by);
        keyed.filter(|own| buffs.is_enabled(own.uid))
    }

    /// Those that have not ended, enabled or not, as GetAllUnfinishedBuffsByKey 2751768 and
    /// GetAllUnfinishedBuffsByKeyAndSource 2751BD8 ask.
    pub(crate) fn unfinished_buffs(
        &self,
        id: InstanceId,
        key: &str,
        by: By,
    ) -> impl Iterator<Item = BuffId> {
        let buffs = &self.unit(id).buffs;
        let goes = |uid| buffs.is_finished(uid) || buffs.is_unwanted(uid);
        let keyed = self.keyed_buffs(id, key, by);
        keyed.filter(move |own| !goes(own.uid))
    }

    /// Entity.GetBuffStackCount 27B8B94, GetBuffValidStackCount 27B90D0 and those of them for a source: the
    /// stack of the first enabled one, or only what of it is `valid`. Without any it is zero.
    pub(crate) fn stack_of(&self, id: InstanceId, key: &str, by: By, valid: bool) -> i32 {
        let first = self.enabled_buffs(id, key, by).next();
        let stack = first.and_then(|own| self.unit(id).buffs.stack(own.uid, valid));
        stack.unwrap_or(0)
    }

    /// Ends each buff of `id` for which `goes` holds as the walk comes to it. Those that come meanwhile
    /// stay. Returns whether there was one that had not ended yet.
    fn end_each(&mut self, id: InstanceId, goes: impl Fn(&Self, BuffId) -> bool) -> bool {
        let mut found = false;
        self.walk(id, false, |battle, uid| {
            let own = BuffId { target: id, uid };
            if battle.has_buff(own) && goes(battle, own) {
                found |= battle.mark_finish(own, true);
            }
        });
        found
    }

    /// BuffContainer.RemoveBuffs 274EAF8: those with this key end, but for `except`.
    pub(crate) fn remove_buffs(
        &mut self,
        id: InstanceId,
        key: &str,
        except: Option<BuffId>,
    ) -> bool {
        self.end_each(id, |battle, own| {
            Some(own) != except && battle.has_key(own, key)
        })
    }

    /// BuffContainer.DecStackCntBuffsOrMarkFinish 2750AC4: the same ones lose `count` of their stack each,
    /// and end without any. The next one of a group acts at once, if this `updates` it.
    pub(crate) fn unstack_buffs(
        &mut self,
        id: InstanceId,
        key: &str,
        except: Option<BuffId>,
        (count, updates): (i32, bool),
    ) {
        self.walk(id, false, |battle, uid| {
            let own = BuffId { target: id, uid };
            if Some(own) != except && battle.has_key(own, key) {
                battle.unstack_buff(own, count, false, updates);
            }
        });
    }

    /// BuffContainer.RemoveOneBuffByKey 274EEBC: the first one with this key ends. It can have ended
    /// already, and then nothing does, unless this `skips` such a one.
    pub(crate) fn remove_one_buff(&mut self, id: InstanceId, key: &str, skips: bool) {
        let mut found = false;
        self.walk(id, false, |battle, uid| {
            let own = BuffId { target: id, uid };
            let ended = || battle.unit(id).buffs.is_finished(uid);
            if !found && battle.has_key(own, key) && !(skips && ended()) {
                found = true;
                battle.mark_finish(own, true);
            }
        });
    }

    /// BuffContainer.RemoveBuffsByBuffSource 274F294: those from `source` end, or without one those whose
    /// source is gone, which also go with `orphans`. A `key` narrows it down.
    pub(crate) fn remove_buffs_of(
        &mut self,
        id: InstanceId,
        source: Option<InstanceId>,
        key: Option<&str>,
        orphans: bool,
    ) {
        self.end_each(id, |battle, own| {
            let giver = battle.giver(own);
            let from = giver == source || orphans && giver.is_none();
            from && key.is_none_or(|key| battle.has_key(own, key))
        });
    }

    /// BuffContainer.RemoveAllStatusResistableBuffs 274FBE8.
    pub(crate) fn remove_resistable_buffs(&mut self, id: InstanceId) {
        self.end_each(id, |battle, own| battle.unit(id).buffs.resistable(own.uid));
    }

    /// BuffContainer.RemoveAllBuffsWithCertainAbnormalFlag 274FF5C: those that give this flag end, whether
    /// or not they act.
    pub(crate) fn remove_flagged_buffs(&mut self, id: InstanceId, flag: Flag) {
        self.ward_off(id, flag.bit());
    }

    /// BuffContainer.RemoveAllBuffsWithCertainAbnormalCombo 275032C: the same by the bit of a combination
    /// (275055C), which the immunity of the unit does not hide.
    pub(crate) fn remove_combo_buffs(&mut self, id: InstanceId, combo: u64) {
        self.end_each(id, |battle, own| {
            battle.unit(id).buffs.masks(own.uid).combos & combo != 0
        });
    }

    /// BuffContainer._FilterBuffAbnormalAnti 274E29C: every buff that gives any of these flags ends, whether or
    /// not it acts, and the new one too that brings the antis.
    pub(super) fn ward_off(&mut self, id: InstanceId, flags: u64) {
        if flags != 0 {
            self.end_each(id, |battle, own| {
                battle.unit(id).buffs.masks(own.uid).flags & flags != 0
            });
        }
    }

    /// Buff.FinishDerivedBuff 274AC20: those derived from `parent` that have this key end, or with a
    /// `stacks` lose one of their stack. They stay derived from it.
    pub(crate) fn finish_derived(
        &mut self,
        parent: BuffId,
        key: &str,
        stacks: bool,
        updates: bool,
    ) {
        let mut at = 0;
        while let Some(next) = self.unit(parent.target).buffs.derived(parent.uid, at) {
            if self.has_buff(next) && self.has_key(next, key) {
                if stacks {
                    self.unstack_buff(next, 1, false, updates);
                } else {
                    self.mark_finish(next, updates);
                }
            }
            at += 1;
        }
    }

    /// BuffContainer.TriggerBuffByKeys 2753B24: the first of the buffs with one of these keys that can
    /// trigger does so, or with `all` each of them (TriggerAllBuffsByKeys 2753F40). `force` also takes one
    /// that has triggered often enough. Returns whether any has.
    pub(crate) fn trigger_buffs(
        &mut self,
        id: InstanceId,
        keys: &[String],
        except: Option<BuffId>,
        (all, force): (bool, bool),
    ) -> bool {
        let mut found = false;
        self.walk(id, false, |battle, uid| {
            let own = BuffId { target: id, uid };
            let buffs = &battle.unit(id).buffs;
            let named = buffs.data(uid).is_some_and(|data| keys.contains(&data.key));
            let goes = named && Some(own) != except && buffs.can_trigger(uid, force);
            if goes && (all || !found) {
                found = true;
                battle.trigger_buff(own);
            }
        });
        found
    }

    /// BuffContainer.ResetAllBuffsTriggerTimer 275075C.
    pub(crate) fn reset_trigger_timers(&mut self, id: InstanceId) {
        self.walk(id, false, |battle, uid| {
            battle.unit_mut(id).buffs.reset_timer(uid);
        });
    }

    /// Buff.TryUpdateAbnormalResistance 274145C: what each of the stack of `own` gives its unit against buffs with
    /// this flag, as long as it acts.
    pub(crate) fn set_resistance(&mut self, own: BuffId, flag: Flag, value: Fp) {
        let buffs = &mut self.unit_mut(own.target).buffs;
        buffs.set_resistance(own.uid, flag, value);
    }

    /// Buff.ForceSetLifeTimeAndRemainingTime_Unsafe 2743E60, only of one with a limited time.
    pub(crate) fn set_buff_time(&mut self, BuffId { target, uid }: BuffId, time: Fp) {
        self.unit_mut(target).buffs.set_time(uid, time);
    }

    /// 2754334, 274CD80: mark the live queue in order without promoting the next entry.
    pub(crate) fn clear_override_group(&mut self, target: InstanceId, key: &str) {
        let mut at = 0;
        while let Some(uid) = self.unit(target).buffs.queued(key, at) {
            self.mark_finish(BuffId { target, uid }, false);
            at += 1;
        }
    }

    /// The group of `own`, but among the buffs of `id`, takes `most` into its stack from now on
    /// (31B1070-10AC). Returns whether there is one.
    pub(crate) fn set_max_stack(&mut self, id: InstanceId, own: BuffId, most: i32) -> bool {
        let group = self.unit(own.target).buffs.group(own.uid);
        let Some(group) = group.map(str::to_owned) else {
            return false;
        };
        self.unit_mut(id).buffs.set_most(&group, most, false)
    }

    /// Buff.TryUpdatePriorityBlackboardValue 2742B24: takes these entries over from the board `from`, if that
    /// has a number for each, and works its priority out again. The first of its group acts then.
    pub(crate) fn set_priority_entries(&mut self, own: BuffId, keys: &[String], from: &BoardRef) {
        let BuffId { target, uid } = own;
        let buffs = &self.unit(target).buffs;
        let Some(to) = buffs.board(uid).filter(|_| !buffs.is_marked(uid)).cloned() else {
            return;
        };
        let given = self.boards.get(from);
        let entry = |key: &String| Some((key.clone(), given.number(key)?));
        let Some(entries) = keys.iter().map(entry).collect::<Option<Vec<_>>>() else {
            return;
        };
        for (key, value) in entries {
            self.boards
                .get_mut(&to)
                .put(&key, BlackboardValue::Number(value));
        }
        // _RefreshPriorityAfterBlackboardChange 2742A48.
        let priority = self.unit(target).buffs.priority(uid, self.boards.get(&to));
        let priority = priority.expect("it has a board");
        let group = self.unit_mut(target).buffs.set_priority(uid, priority);
        if let Some(group) = group {
            self.update_group(target, &group);
        }
    }
}
