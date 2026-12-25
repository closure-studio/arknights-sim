//! What anyone can ask of the buffs of a unit, or do to them. Each service has the filters of the original,
//! which differ: one that has ended or does not act counts for some of them.
use super::BattleController;
use crate::engine::{BuffId, InstanceId};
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
        self.end_each(id, |battle, own| {
            let data = battle.unit(id).buffs.data(own.uid);
            data.is_some_and(|data| data.flags.contains(&flag))
        });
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
}
