//! BattleController's global grants. An allocation identifies the recipient of a buff; the
//! unit's data key, which can survive the allocation, identifies the recipient of a quota.
#[cfg(test)]
mod tests;
use super::BattleController as B;
use crate::engine::{BoardRef, BuffId, CardRef, Fp, InstanceId as Id, ObjectPtr, TargetOptions};
use crate::entity::{AbilityBuff, card::Grant};
use crate::stage::effects::{Global, GlobalKind};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct Globals {
    next: u32,
    list: Vec<Active>,
    disabled: std::collections::BTreeSet<usize>,
}
#[derive(Clone)]
struct Active {
    uid: u32,
    data: Arc<Global>,
    targets: TargetOptions,
    board: Option<BoardRef>,
    quota: i32,
    counts: BTreeMap<String, i32>,
    grants: Vec<(ObjectPtr, Vec<(usize, BuffId)>)>,
    scaled: Option<BoardRef>,
    elapsed: Fp,
    stacks: i32,
}
impl Active {
    // 27F3188–1D4: an empty scale list selects every number. Strings are not scaled.
    fn scale(&self, b: &B) -> crate::engine::Blackboard {
        let mut scaled = crate::engine::Blackboard::default();
        if let Some(board) = &self.board {
            for (k, v) in b.board(Some(board)).entries() {
                if !self.data.keys.is_empty() && !self.data.keys.contains(k) {
                    continue;
                }
                if let crate::engine::BlackboardValue::Number(n) = v {
                    scaled.put(
                        k,
                        crate::engine::BlackboardValue::Number(n * self.stacks as f32),
                    );
                }
            }
        }
        scaled
    }
    fn accepts(&self, b: &B, id: Id, ignore: bool) -> bool {
        (ignore
            || (self.targets.verify(b, id)
                && crate::stage::rune::belongs(b.source_side(Some(id)), self.data.players)))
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
        if data.kind == GlobalKind::Dynamic && self.mode.kind() == 4 {
            board.get_or_insert_default().assign(&data.initial);
        }
        let int = |key, absent| board.as_ref().and_then(|b| b.int(key)).unwrap_or(absent);
        let quota = if data.kind == GlobalKind::Ordinary {
            int("add_times", -1)
        } else {
            -1
        };
        let mut stacks = int("init_stack_cnt", 0);
        let mut elapsed = Fp::from(0);
        if data.kind == GlobalKind::Dynamic {
            if let Some(bb) = &board {
                let interval = bb.number("interval").unwrap_or(-1.);
                elapsed = Fp::from_float(interval)
                    - Fp::from_float(bb.number("delay").unwrap_or(interval));
                if let Some(limit) = bb
                    .text("danger_level_step_limit")
                    .and_then(|s| s.split('|').next())
                    .and_then(|s| s.parse::<i32>().ok())
                {
                    stacks = stacks.min(limit);
                }
            }
        }
        let board = board.map(|x| self.boards.insert(x));
        let targets =
            TargetOptions::bind_from(data.options.clone(), self, data.source, ObjectPtr::NULL);
        let globals = &mut self.globals;
        globals.next = globals.next.wrapping_add(1);
        let uid = globals.next;
        let mut active = Active {
            uid,
            data,
            board,
            targets,
            quota,
            counts: Default::default(),
            grants: vec![],
            scaled: None,
            elapsed,
            stacks,
        };
        if active.data.kind == GlobalKind::Dynamic {
            active.scaled = Some(self.boards.insert(active.scale(self)));
        }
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
    fn global(&self, uid: u32) -> Option<&Active> {
        self.globals.list.iter().find(|g| g.uid == uid)
    }
    fn global_mut(&mut self, uid: u32) -> Option<&mut Active> {
        self.globals.list.iter_mut().find(|g| g.uid == uid)
    }
    // 27F6108: charge one round, even when none of the AddBuff calls returns an id.
    fn grant_global(&mut self, uid: u32, id: Id) {
        let Some(g) = self.global(uid) else { return };
        if g.data.buffs.is_empty() || !g.accepts(self, id, false) {
            return;
        }
        let key = self.unit_key(id);
        if g.quota > 0 && g.counts.get(key).copied().unwrap_or_default() >= g.quota {
            return;
        }
        let key = (g.quota > 0).then(|| key.to_owned());
        let (data, board) = (g.data.clone(), g.scaled.clone().or_else(|| g.board.clone()));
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
                if let Some((_, ids)) = g.grants.iter_mut().find(|(p, _)| *p == recipient) {
                    ids.push((index, own))
                } else {
                    g.grants.push((recipient, vec![(index, own)]));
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
        let Some(g) = self.global(uid) else { return };
        let ptr = ObjectPtr::new(self, id);
        let granted = g.grants.iter().find(|(p, _)| *p == ptr);
        let mapped = g.data.kind == GlobalKind::Ordinary;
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
            for (_, own) in granted.unwrap().1.clone() {
                self.remove_buff(own);
            }
        } else {
            let def = g.data.clone();
            for buff in &def.buffs {
                self.remove_one_buff(id, &buff.key, false);
            }
        }
        if let Some(g) = self.global_mut(uid) {
            g.grants.retain(|(p, _)| *p != ptr);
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
        let n = g.data.buffs.len();
        for (ptr, ids) in g.grants.clone() {
            if ptr.lock(self).is_some_and(|id| self.alive(id)) {
                for _ in 0..n {
                    for &(_, own) in &ids {
                        self.remove_buff(own);
                    }
                }
            }
        }
        if let Some(at) = self.globals.list.iter().position(|g| g.uid == uid) {
            self.globals.list.remove(at);
        }
    }
    pub(in crate::engine) fn tick_globals(&mut self, dt: Fp) {
        let mut i = 0;
        while let Some(g) = self.globals.list.get(i) {
            i += 1;
            if g.data.kind != GlobalKind::Dynamic {
                continue;
            }
            let Some(board) = g.board.as_ref().map(|h| self.boards.get(h)) else {
                continue;
            };
            if g.stacks >= board.int("max_stack_cnt").unwrap_or(-1)
                || g.data.pause && self.scheduler(super::scheduler::MAIN).post_delay
            {
                continue;
            }
            let interval = Fp::from_float(board.number("interval").unwrap_or(-1.));
            let dt = dt * Fp::from_float(board.number("speed_scale").unwrap_or(1.));
            let g = &mut self.globals.list[i - 1];
            g.elapsed = g.elapsed + dt;
            if g.elapsed < interval {
                continue;
            }
            g.elapsed = g.elapsed - interval;
            g.stacks = g.stacks.wrapping_add(1);
            let uid = g.uid;
            let scaled = g.scaled.clone().unwrap();
            let data = g.data.clone();
            let mut grants = std::mem::take(&mut g.grants);
            let bb = self.global(uid).unwrap().scale(self);
            *self.boards.get_mut(&scaled) = bb;
            // _RefreshBuff 27F36CC: mark before reapplying; the index is that of the successful grant.
            for (p, ids) in grants.drain(..).rev() {
                for (index, buff) in ids.into_iter().rev() {
                    if !self.has_buff(buff) {
                        continue;
                    }
                    self.mark_finish(buff, true);
                    let Some(id) = p.lock(self) else { continue };
                    let Some(replacement) = self.new_buff_from_boards(
                        id,
                        None,
                        &data.buffs[index],
                        &scaled,
                        None,
                        None,
                    ) else {
                        continue;
                    };
                    if let Some(g) = self.global_mut(uid) {
                        g.grants.push((p, vec![(index, replacement)]));
                    }
                }
            }
        }
    }
}
