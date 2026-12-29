//! BattleController's global grants. An allocation identifies the recipient of a buff; the
//! unit's data key, which can survive the allocation, identifies the recipient of a quota.
#[cfg(test)]
mod tests;
use super::BattleController as B;
use crate::engine::{BoardRef, BuffId, CardRef, Fp, InstanceId as Id, ObjectPtr, TargetOptions};
use crate::entity::States;
use crate::entity::{AbilityBuff, Dictionary, card::Grant};
use crate::stage::effects::Global;
use std::panic::{RefUnwindSafe, UnwindSafe};

pub(crate) trait GlobalClass: Send + Sync + RefUnwindSafe + UnwindSafe {
    fn init(&self, _: &mut B, _: &mut Active) {}
    fn verify(&self, b: &B, g: &Active, id: Id) -> bool {
        g.ordinary_target(b, id)
    }
    fn grant(&self, b: &mut B, uid: u32, id: Id) {
        b.default_grant(uid, id);
    }
    fn revoke(&self, b: &mut B, uid: u32, id: Id, category: bool) {
        b.default_revoke(uid, id, category);
    }
    fn mapped(&self) -> bool {
        true
    }
    fn tick(&self, _: &mut B, _: u32, _: Fp) {}
    fn removed(&self, b: &mut B, uid: u32) {
        b.detach_grants(uid);
    }
    fn reset(&self, _: &mut B, _: &mut Active) {}
}
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct Globals {
    next: u32,
    list: Vec<Active>,
    disabled: std::collections::BTreeSet<usize>,
}
#[derive(Clone)]
pub(crate) struct Active {
    pub uid: u32,
    pub data: Arc<Global>,
    pub targets: TargetOptions,
    pub board: Option<BoardRef>,
    pub grant_board: Option<BoardRef>,
    pub state: States,
    pub quota: i32,
    counts: BTreeMap<String, i32>,
    grants: Dictionary<ObjectPtr, Vec<BuffId>>,
    /// DynamicGlobalBuff uses parallel lists, not m_targetMap (27F3458, 27F34E0).
    pub dynamic: Vec<(usize, BuffId)>,
}
impl Active {
    pub fn ordinary_target(&self, b: &B, id: Id) -> bool {
        self.targets.verify(b, id)
            && crate::stage::rune::belongs(b.source_side(Some(id)), self.data.players)
    }
    fn accepts(&self, b: &B, id: Id, ignore: bool) -> bool {
        (ignore || self.data.class.verify(b, self, id))
            && self
                .data
                .selector
                .as_ref()
                .is_none_or(|filter| filter.unit(b, id))
    }
}
impl B {
    // 2E409E4, 2E43A7C vs 2E442A0: a verification delegate is not a source callback.
    pub(super) fn set_rune_runtime_enabled(
        &mut self,
        enabled: bool,
        matches: &dyn Fn(&crate::engine::Blackboard) -> bool,
    ) {
        use crate::stage::effects::Switch;
        let effects = self.stage().effects.clone();
        for (index, switch) in effects.switches.iter().enumerate() {
            let (board, source) = match *switch {
                Switch::Environment(i) => (&effects.env[i].input, None),
                Switch::Global(i) => {
                    let g = &effects.globals[i];
                    let source = self
                        .globals
                        .list
                        .iter()
                        .rev()
                        .find(|a| g.selector.is_none() && Arc::ptr_eq(g, &a.data));
                    if source.is_some() && !g.deck.is_empty() {
                        continue;
                    }
                    (g.board.as_ref().unwrap(), source.map(|a| a.uid))
                }
            };
            if !matches(board) || self.globals.disabled.contains(&index) != enabled {
                continue;
            }
            if enabled {
                self.globals.disabled.remove(&index);
            } else {
                self.globals.disabled.insert(index);
            }
            match (*switch, enabled) {
                (Switch::Environment(i), false) => self.remove_env(&effects.env[i].key),
                (Switch::Environment(i), true) => {
                    self.create_env(effects.env[i].clone(), None);
                }
                (Switch::Global(_), false) => {
                    if let Some(uid) = source {
                        self.remove_global(uid);
                    }
                }
                (Switch::Global(i), true) => {
                    self.add_global(effects.globals[i].clone(), true);
                }
            }
        }
    }
    pub(crate) fn unit_key(&self, id: Id) -> &str {
        if self.is_enemy(id) {
            self.enemy(id).prefab_key()
        } else {
            &self.character_data(id).member.character
        }
    }
    /// 27F48EC: the instance owns its board. Only the quota is sampled before any unit is seen.
    pub(crate) fn add_global(&mut self, data: Arc<Global>, retroactive: bool) -> u32 {
        let mut board = data.board.clone();
        if self.mode.enable_global_buff_extra_data() {
            self.mode.clone().global_buff_extra(self, &data, &mut board);
        }
        let quota = board
            .as_ref()
            .and_then(|b| b.int("add_times"))
            .unwrap_or(-1);
        let board = board.map(|x| self.boards.insert(x));
        let targets =
            TargetOptions::bind_from(data.options.clone(), self, data.source, ObjectPtr::NULL);
        let globals = &mut self.globals;
        globals.next = globals.next.wrapping_add(1);
        let uid = globals.next;
        let mut active = Active {
            uid,
            data,
            grant_board: board.clone(),
            board,
            targets,
            quota,
            counts: Default::default(),
            grants: Dictionary::default(),
            dynamic: vec![],
            state: States::default(),
        };
        active.data.class.clone().init(self, &mut active);
        self.globals.list.push(active);
        if retroactive {
            let mut n = 0;
            while let Some(&id) = self.tables().all().get(n) {
                self.grant_global(uid, id);
                n += 1;
            }
        }
        uid
    }
    pub(crate) fn first_global(&self, key: &str) -> Option<u32> {
        self.globals
            .list
            .iter()
            .find(|g| !key.is_empty() && g.data.key == key)
            .map(|g| g.uid)
    }
    pub(crate) fn global(&self, uid: u32) -> Option<&Active> {
        self.globals.list.iter().find(|g| g.uid == uid)
    }
    pub(crate) fn global_mut(&mut self, uid: u32) -> Option<&mut Active> {
        self.globals.list.iter_mut().find(|g| g.uid == uid)
    }
    fn grant_global(&mut self, uid: u32, id: Id) {
        if let Some(g) = self.global(uid) {
            g.data.class.clone().grant(self, uid, id);
        }
    }
    // 27F6108: charge one round, even when none of the AddBuff calls returns an id.
    pub(crate) fn default_grant(&mut self, uid: u32, id: Id) {
        let Some(g) = self.global(uid) else { return };
        if g.data.buffs.is_empty() || !g.accepts(self, id, false) {
            return;
        }
        let key = self.unit_key(id);
        if g.quota > 0 && g.counts.get(key).copied().unwrap_or_default() >= g.quota {
            return;
        }
        let key = (g.quota > 0).then(|| key.to_owned());
        let (data, board) = (g.data.clone(), g.grant_board.clone());
        let recipient = ObjectPtr::new(self, id);
        for (index, buff) in data.buffs.iter().enumerate() {
            if recipient.lock(self).is_none() {
                return;
            }
            let source = board
                .as_ref()
                .and_then(|h| self.boards.get(h).truth("set_owner_as_source"))
                .unwrap_or(false)
                .then_some(id);
            let given = match &board {
                Some(board) => self.new_buff_from_boards(id, source, buff, board, None, None),
                None => self.new_buff(
                    id,
                    source,
                    &AbilityBuff {
                        data: buff.clone(),
                        board: Arc::default(),
                    },
                    None,
                ),
            };
            let Some(g) = self.global_mut(uid) else {
                return;
            };
            if let Some(own) = given {
                if !g.data.class.mapped() {
                    g.dynamic.push((index, own));
                } else if let Some(ids) = g.grants.get_mut(&recipient) {
                    ids.push(own);
                } else {
                    g.grants.set(recipient, vec![own]);
                }
            }
        }
        if let (Some(key), Some(g)) = (key, self.global_mut(uid)) {
            *g.counts.entry(key).or_default() += 1;
        }
    }
    pub(crate) fn grant_globals(&mut self, id: Id) {
        let mut i = 0;
        while let Some(g) = self.globals.list.get(i) {
            self.grant_global(g.uid, id);
            i += 1;
        }
    }
    /// 27F6F00. Card grants come from the second preview, independently of add_times.
    pub(super) fn global_card_grants(&mut self, c: CardRef, preview: Id) {
        for i in 0..self.globals.list.len() {
            let g = &self.globals.list[i];
            if g.data.deck.is_empty() || !g.accepts(self, preview, false) {
                continue;
            }
            let board = Arc::new(
                g.board
                    .as_ref()
                    .map(|h| self.boards.get(h).clone())
                    .unwrap_or_default(),
            );
            let data = g.data.clone();
            for row in &data.deck {
                self.card_mut(c).grants.push(Grant {
                    key: row.data.key.clone(),
                    given: AbilityBuff {
                        data: row.data.clone(),
                        board: board.clone(),
                    },
                    in_hand: row.in_hand,
                    off_hand: row.off_hand,
                    next: row.next,
                    ignore_special: row.ignore_special,
                    on_switch: row.on_switch,
                });
            }
        }
    }
    /// 27F671C: a category change skips only the ordinary test, not the extra validator.
    fn revoke_global(&mut self, uid: u32, id: Id, category: bool) {
        if let Some(g) = self.global(uid) {
            g.data.class.clone().revoke(self, uid, id, category);
        }
    }
    pub(crate) fn default_revoke(&mut self, uid: u32, id: Id, category: bool) {
        let Some(g) = self.global(uid) else { return };
        let ptr = ObjectPtr::new(self, id);
        let granted = g.grants.get(&ptr);
        let mapped = g.data.class.mapped();
        if (if mapped {
            granted.is_none()
        } else {
            g.data.buffs.is_empty()
        }) || !g.accepts(self, id, category)
        {
            return;
        }
        let key = self.unit_key(id).to_owned();
        if g.quota > 0 && g.counts.get(&key).copied().unwrap_or_default() <= 0 {
            return;
        }
        if mapped {
            for own in granted.unwrap().clone() {
                self.remove_buff(own);
            }
        } else {
            let def = g.data.clone();
            for buff in &def.buffs {
                self.remove_one_buff(id, &buff.key, false);
            }
        }
        if let Some(g) = self.global_mut(uid) {
            g.grants.remove(&ptr);
            if let Some(n) = g.counts.get_mut(&key) {
                *n -= 1;
            }
        }
    }
    pub(crate) fn retry_globals(&mut self, id: Id, category: bool) {
        let mut i = 0;
        while let Some(g) = self.globals.list.get(i) {
            self.revoke_global(g.uid, id, category);
            i += 1;
        }
        self.grant_globals(id);
    }
    // 26E9F90, 27F6BB0. Each configured buff requests removal of the entire recorded list.
    pub(crate) fn remove_globals_by_alias(&mut self, alias: &str) {
        let ids: Vec<_> = self
            .globals
            .list
            .iter()
            .rev()
            .filter(|g| {
                g.board
                    .as_ref()
                    .and_then(|h| self.boards.get(h).text("alias"))
                    == Some(alias)
            })
            .map(|g| g.uid)
            .collect();
        for uid in ids {
            self.remove_global(uid);
        }
    }
    pub(crate) fn remove_global(&mut self, uid: u32) {
        let Some(g) = self.global(uid) else { return };
        let class = g.data.class.clone();
        class.removed(self, uid);
        if let Some(at) = self.globals.list.iter().position(|g| g.uid == uid) {
            let mut old = self.globals.list.remove(at);
            class.reset(self, &mut old);
        }
    }
    pub(crate) fn detach_grants(&mut self, uid: u32) {
        let Some(g) = self.global(uid) else { return };
        let n = g.data.buffs.len();
        let mut next = g.grants.enumerator();
        while let Some(entry) = self.global(uid).map_or(Some(Err(())), |g| next(&g.grants)) {
            let Ok((ptr, ids)) = entry else {
                return self.refuse_enumeration("GlobalBuff.OnRemoved", uid);
            };
            if ptr.lock(self).is_some_and(|id| self.alive(id)) {
                for _ in 0..n {
                    for &own in &ids {
                        self.remove_buff(own);
                    }
                }
            }
        }
    }
    pub(in crate::engine) fn tick_globals(&mut self, dt: Fp) {
        let mut i = 0;
        while let Some(g) = self.globals.list.get(i) {
            i += 1;
            g.data.class.clone().tick(self, g.uid, dt);
        }
    }
}
