use super::BattleController as B;
use crate::engine::{
    Arg, BattleEvent, BuffId, Fp, InstanceId as Id, ObjectPtr, PeriodicTicker, TargetOptions,
};
use crate::entity::{AbilityBuff, AbilityRef, States};
use crate::parts::{
    effect::Effect,
    tile::{Handler, TileClass},
};
use crate::stage::GridPosition as Grid;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

#[derive(Default, Clone)]
pub(super) struct Tiles {
    cells: HashMap<Grid, Cell>,
    active: Vec<Grid>,
}
#[derive(Clone, Default)]
struct Shared {
    holders: Vec<AbilityRef>,
    effect: Option<Effect>,
}
#[derive(Clone, Default)]
struct Grants {
    base: Vec<BuffId>,
    dynamic: Vec<BuffId>,
}
#[derive(Clone)]
struct Cell {
    own: States,
    listeners: Vec<Handler>,
    checks: Vec<Handler>,
    holds: Vec<(String, Effect)>,
    shared: BTreeMap<String, Shared>,
    triggers: i32,
    current: usize,
    clocks: [Fp; 3],
    period: PeriodicTicker,
    grants: Vec<(ObjectPtr, Grants)>,
}
fn change(list: &mut Vec<Handler>, h: &Handler, add: bool) {
    if add {
        list.push(h.clone())
    } else if let Some(i) = list.iter().position(|v| Arc::ptr_eq(h, v)) {
        list.remove(i);
    }
}
impl B {
    pub(super) fn init_cells(&mut self) {
        self.terrain = Tiles::default();
        for g in self.all_tiles() {
            let t = self.tile(g);
            let current = t.terrain.as_ref().map_or(0, |def| {
                if def.reed.is_some() {
                    t.board.int("mode").unwrap_or(0) as usize
                } else {
                    def.mode
                }
            });
            if t.class.ticking()
                || t.behaviours.iter().any(|v| v.ticking())
                || t.terrain
                    .as_ref()
                    .is_some_and(|d| d.reed.is_some() || d.update)
            {
                self.terrain.active.push(g);
            }
            self.terrain.cells.insert(
                g,
                Cell {
                    own: States::default(),
                    listeners: vec![],
                    checks: vec![],
                    holds: vec![],
                    shared: Default::default(),
                    triggers: 0,
                    current,
                    clocks: Default::default(),
                    period: PeriodicTicker::waiting(10),
                    grants: vec![],
                },
            );
        }
        for g in self.all_tiles() {
            self.tile_parts(g, |part, b| part.init(b, g));
        }
    }
    fn live(&mut self, g: Grid) -> &mut Cell {
        self.terrain.cells.get_mut(&g).unwrap()
    }
    pub(crate) fn cell(&self, g: Grid) -> &States {
        &self.terrain.cells[&g].own
    }
    pub(crate) fn cell_state(&mut self, g: Grid) -> &mut States {
        &mut self.live(g).own
    }
    pub(super) fn tile_parts(&mut self, g: Grid, mut call: impl FnMut(&dyn TileClass, &mut Self)) {
        let t = self.tile(g);
        let (base, parts) = (t.class.clone(), t.behaviours.clone());
        call(base.as_ref(), self);
        for p in parts.iter() {
            call(p.as_ref(), self);
        }
    }
    pub(crate) fn trigger_tile(&mut self, g: Grid) -> bool {
        let t = self.tile(g);
        let n = self.terrain.cells[&g].triggers;
        if t.conditions == 16 || !t.class.triggerable(self, g, n) {
            return false;
        }
        self.live(g).triggers = n + 1;
        self.tile_parts(g, |p, b| p.trigger(b, g, n + 1));
        true
    }
    pub(crate) fn tile_listeners(&self, g: Grid) -> &[Handler] {
        self.terrain.cells.get(&g).map_or(&[], |c| &c.listeners)
    }
    pub(crate) fn listens(&self, g: Grid, h: &Handler) -> bool {
        self.tile_listeners(g).iter().any(|v| Arc::ptr_eq(h, v))
    }
    pub(crate) fn tile_handler(&mut self, g: Grid, h: &Handler, add: bool) {
        change(&mut self.live(g).listeners, h, add);
        if !add {
            self.emit(BattleEvent::TileListenerRemoved, None, Arg::Grid(g));
        }
    }
    pub(crate) fn build_checker(&mut self, g: Grid, h: &Handler, add: bool) {
        change(&mut self.live(g).checks, h, add);
    }
    pub(super) fn checkers(&self, g: Grid) -> &[Handler] {
        self.terrain.cells.get(&g).map_or(&[], |c| &c.checks)
    }
    fn notify_tile(&mut self, g: Grid, mut call: impl FnMut(&Handler, &mut Self)) {
        for h in self.tile_listeners(g).to_vec().iter().rev() {
            if self.listens(g, h) {
                call(h, self);
            }
        }
    }
    pub(super) fn tile_changed(&mut self, g: Grid, id: Id, entered: bool) {
        self.notify_tile(g, |h, b| h.changed(b, g, id, entered));
    }
    pub(super) fn tile_reborn(&mut self, g: Grid, id: Id) {
        self.notify_tile(g, |h, b| h.reborn(b, g, id));
    }
    pub(crate) fn hold_tile_effect(&mut self, g: Grid, key: String, effect: Effect) {
        self.live(g).holds.push((key, effect));
    }
    pub(crate) fn has_tile_effect(&self, g: Grid, key: &str) -> bool {
        self.terrain.cells[&g].holds.iter().any(|(k, _)| k == key)
    }
    pub(crate) fn finish_tile_effect(&mut self, g: Grid, key: &str, first: bool) {
        let holds = &mut self.live(g).holds;
        if first {
            if let Some(i) = holds.iter().rposition(|(k, _)| k == key) {
                holds.remove(i);
            }
        } else {
            holds.retain(|(k, _)| k != key);
        }
    }
    pub(crate) fn share_tile_effect(
        &mut self,
        g: Grid,
        key: &str,
        holder: &AbilityRef,
        restart: bool,
    ) {
        let shared = self.live(g).shared.entry(key.to_owned()).or_default();
        if !shared.holders.contains(holder) {
            shared.holders.push(holder.clone());
        }
        if restart {
            shared.effect = None;
        }
        if shared.effect.is_none() && self.tile(g).conditions != 16 {
            let index = self.game().unwrap().run.effects.clone().unwrap();
            self.live(g).shared.get_mut(key).unwrap().effect =
                index.create(self, key, None, None, true);
        }
    }
    pub(crate) fn release_tile_effect(&mut self, g: Grid, key: &str, holder: &AbilityRef) {
        let map = &mut self.live(g).shared;
        if let Some(s) = map.get_mut(key) {
            s.holders.retain(|h| h != holder);
            if s.holders.is_empty() {
                map.remove(key);
            }
        }
    }
    pub(super) fn refresh_shared(&mut self, g: Grid) {
        if self.tile(g).conditions == 16 {
            for s in self.live(g).shared.values_mut() {
                s.effect = None;
            }
        } else {
            let pending: Vec<_> = self
                .live(g)
                .shared
                .iter()
                .map(|(k, s)| (k.clone(), s.holders[0].clone()))
                .collect();
            for (key, holder) in pending {
                self.share_tile_effect(g, &key, &holder, false);
            }
        }
    }
    pub(in crate::engine) fn terrain_crossing(&mut self, g: Grid, id: Id, entered: bool) {
        self.grant_tile(g, id, entered, false);
        self.tile_parts(g, |p, b| p.crossing(b, g, id, entered));
        self.notify_tile(g, |h, b| h.crossing(b, g, id, entered));
    }
    fn grant_tile(&mut self, g: Grid, id: Id, entered: bool, switch: bool) {
        let Some(def) = self.tile(g).terrain.clone() else {
            return;
        };
        let p = ObjectPtr::new(self, id);
        let cell = &self.terrain.cells[&g];
        let index = cell.grants.iter().position(|(key, _)| *key == p);
        let blocked = self.is_character(id)
            && self
                .character_data(id)
                .token
                .as_ref()
                .is_some_and(|t| t.no_tile_buff);
        if switch && (blocked || !self.tile(g).class.accepts_switch(self, g, id)) {
            return;
        }
        if !switch
            && (!entered
                || blocked
                || !TargetOptions::bind_from(def.options.clone(), self, def.side, ObjectPtr::NULL)
                    .verify(self, id))
        {
            if let Some(i) = index {
                let (_, mut grants) = self.live(g).grants.remove(i);
                if def.clear {
                    grants.dynamic.extend(grants.base);
                }
                for buff in grants.dynamic {
                    self.remove_buff(buff);
                }
            }
            return;
        }
        let mode = cell.current;
        if let Some(i) = index {
            if !switch {
                return;
            }
            // 298CD7C: a mode switch clears only the dynamic IDs.
            for buff in std::mem::take(&mut self.live(g).grants[i].1.dynamic) {
                self.remove_buff(buff);
            }
        } else {
            self.live(g).grants.push((p, Grants::default()));
        }
        let board = Arc::new(self.tile(g).board.clone());
        for i in [0, mode.saturating_add(1)] {
            if switch && i == 0 {
                continue;
            }
            for data in def.groups.get(i).into_iter().flatten() {
                if p.lock(self).is_none() {
                    return;
                }
                let Some(uid) = self.new_buff(
                    id,
                    None,
                    &AbilityBuff {
                        data: data.clone(),
                        board: board.clone(),
                    },
                    None,
                ) else {
                    continue;
                };
                if let Some((_, grants)) = self.live(g).grants.iter_mut().find(|(own, _)| *own == p)
                {
                    if i == 0 {
                        grants.base.push(uid)
                    } else {
                        grants.dynamic.push(uid)
                    }
                }
            }
        }
    }
    pub(crate) fn tile_mode(&self, g: Grid) -> Option<usize> {
        self.tile(g)
            .terrain
            .as_ref()
            .filter(|d| d.groups.len() > 1)
            .map(|_| self.terrain.cells[&g].current)
    }
    pub(crate) fn switch_tile(&mut self, g: Grid, mode: usize) -> bool {
        let Some(def) = self.tile(g).terrain.clone() else {
            return false;
        };
        if self.tile_mode(g) == Some(mode) || mode >= def.groups.len() - 1 {
            return false;
        }
        let cell = self.live(g);
        cell.current = mode;
        cell.clocks = Default::default();
        if let Some(id) = self.bottom(g) {
            self.grant_tile(g, id, true, true);
        }
        if def.enemy_switch {
            let enemies = self.enemies_on(g).to_vec();
            for id in enemies {
                self.grant_tile(g, id, true, true);
            }
        }
        self.tile_parts(g, |p, b| p.switched(b, g, mode));
        true
    }
    pub(in crate::engine) fn tick_tiles(&mut self, dt: Fp) {
        let mut i = 0;
        while let Some(&g) = self.terrain.active.get(i) {
            i += 1;
            self.tile_parts(g, |p, b| p.tick(b, g, dt));
            let Some(def) = self.tile(g).terrain.clone() else {
                continue;
            };
            if def.update && self.live(g).period.due() {
                let enemies = self.enemies_on(g).to_vec();
                for id in enemies {
                    self.grant_tile(g, id, true, false);
                }
            }
            let Some(keys) = &def.reed else { continue };
            let occupied = self.bottom(g).is_some();
            let cell = self.live(g);
            let k = match cell.current {
                1 => usize::from(occupied),
                2 => 2,
                _ => continue,
            };
            cell.clocks[k] = cell.clocks[k] + dt;
            let elapsed = cell.clocks[k];
            if elapsed.below(Fp::from_float(
                self.tile(g).board.number(&keys[k]).unwrap_or_default(),
            )) {
                continue;
            }
            match k {
                0 => {
                    for (row, col) in [(0, 1), (1, 0), (0, -1), (-1, 0)] {
                        let to = Grid {
                            row: g.row + row,
                            col: g.col + col,
                        };
                        if self.terrain.cells.get(&to).is_some_and(|c| c.current == 0)
                            && self
                                .tile(to)
                                .terrain
                                .as_ref()
                                .is_some_and(|d| d.reed.is_some())
                            && self.bottom(to).is_none()
                        {
                            self.switch_tile(to, 1);
                        }
                    }
                }
                1 => {
                    self.switch_tile(g, 2);
                }
                _ => {
                    self.switch_tile(g, 0);
                }
            }
        }
    }
}
