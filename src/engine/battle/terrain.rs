use super::BattleController as B;
use crate::engine::{Arg, BattleEvent, BuffId, Fp, InstanceId as Id, ObjectPtr, TargetOptions};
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
    pending: Vec<(Grid, String)>,
}
#[derive(Clone, Default)]
struct Shared {
    holders: Vec<AbilityRef>,
    restart: bool,
    effect: Option<Effect>,
}
#[derive(Clone, Default)]
struct Grants {
    base: Vec<u32>,
    dynamic: Vec<u32>,
}
#[derive(Clone)]
struct Cell {
    uid: u32,
    z: f32,
    own: States,
    listeners: Vec<Handler>,
    checks: Vec<Handler>,
    holds: Vec<(String, Effect)>,
    shared: BTreeMap<String, Shared>,
    triggers: i32,
    current: usize,
    // 298C914/298CA88: all character slots share one list pair; enemies have their own.
    grants: Vec<(Option<ObjectPtr>, Grants)>,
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
        for (i, g) in self.all_tiles().enumerate() {
            // Tile.Init (2986EC8–D4) copies the baked height, not the logical tile class.
            let height = self
                .game()
                .unwrap()
                .run
                .tile_height(g, self.tile(g).highland);
            let t = self.tile_mut(g);
            t.height = height;
            let z = -t.height;
            if t.class.ticking() || t.behaviours.iter().any(|v| v.ticking()) {
                self.terrain.active.push(g);
            }
            self.terrain.cells.insert(
                g,
                Cell {
                    uid: i as u32 + 1,
                    z,
                    own: States::default(),
                    listeners: vec![],
                    checks: vec![],
                    holds: vec![],
                    shared: Default::default(),
                    triggers: 0,
                    current: 0,
                    grants: vec![],
                },
            );
        }
        for g in self.all_tiles() {
            // Tile.Init 2986F20: behaviours can write the board read by derived classes (298ADD4).
            for part in self.tile(g).behaviours.clone().iter() {
                part.init(self, g);
            }
            let tile = self.tile(g);
            let class = tile.class.clone();
            if let Some(terrain) = &tile.terrain {
                self.live(g).current = class.initial_mode(tile, terrain.mode);
            }
            class.init(self, g);
            // 2999208 fixes the transform after ImportInit, before any token overwrites.
            self.live(g).z = -self.tile(g).locate_height();
        }
    }
    pub(crate) fn tile_point(&self, g: Grid) -> [f32; 3] {
        let (x, y) = g.center();
        [x, y, self.terrain.cells.get(&g).map_or(0., |cell| cell.z)]
    }
    /// Tile.Init 2986AB8 / CompareTo 2995B94: option edits do not recreate the tile.
    pub(crate) fn tile_uid(&self, g: Grid) -> u32 {
        self.terrain.cells[&g].uid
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
        // 2992D84, 29892AC → 2989744: like Init, OnTrigger runs behaviours before the body.
        let (base, parts) = (t.class.clone(), t.behaviours.clone());
        self.live(g).triggers = n + 1;
        for p in parts.iter() {
            p.trigger(self, g, n + 1);
        }
        base.trigger(self, g, n + 1);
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
    pub(super) fn tile_changed(&mut self, g: Grid, id: Id, entered: bool) {
        let listeners = self.tile_listeners(g).to_vec();
        for h in &listeners {
            if self.listens(g, h) {
                h.changed(self, g, id, entered);
            }
        }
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
    /// Tile.FinishHoldEffect 299AF3C, whatever their keys.
    pub(crate) fn finish_tile_effects(&mut self, g: Grid) {
        self.live(g).holds.clear();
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
        shared.restart |= restart && shared.holders.len() == 1;
        self.queue_shared(g, key);
    }
    fn queue_shared(&mut self, g: Grid, key: &str) {
        let pending = &mut self.terrain.pending;
        if !pending.iter().any(|(at, k)| *at == g && k == key) {
            pending.push((g, key.to_owned()));
        }
    }
    pub(crate) fn release_tile_effect(&mut self, g: Grid, key: &str, holder: &AbilityRef) {
        if let Some(s) = self.live(g).shared.get_mut(key) {
            s.holders.retain(|h| h != holder);
            self.queue_shared(g, key);
        }
    }
    pub(super) fn refresh_shared(&mut self, g: Grid, was_hidden: bool) {
        let hidden = self.tile(g).conditions == 16;
        if hidden == was_hidden {
            return;
        }
        for key in self.live(g).shared.keys().cloned().collect::<Vec<_>>() {
            if hidden {
                self.live(g).shared.get_mut(&key).unwrap().effect = None;
            } else {
                self.queue_shared(g, &key);
            }
        }
    }
    fn reconcile_shared(&mut self, g: Grid, key: &str) {
        let hidden = self.tile(g).conditions == 16;
        let map = &mut self.live(g).shared;
        let s = map.get_mut(key).unwrap();
        if s.holders.is_empty() {
            map.remove(key);
            return;
        }
        if std::mem::take(&mut s.restart) {
            s.effect = None;
        }
        if !hidden && s.effect.is_none() {
            let index = self.game().unwrap().run.effects.clone().unwrap();
            let effect = index.create(self, key, None, None, true);
            self.live(g).shared.get_mut(key).unwrap().effect = effect;
        }
    }
    pub(in crate::engine) fn terrain_crossing(&mut self, g: Grid, id: Id, entered: bool) {
        self.crossing_listeners(g, id, entered);
        self.grant_tile(g, id, entered, false);
    }
    pub(super) fn crossing_listeners(&mut self, g: Grid, id: Id, entered: bool) {
        self.tile_parts(g, |p, b| p.crossing(b, g, id, entered));
        for h in self.tile_listeners(g).to_vec().iter().rev() {
            if self.listens(g, h) {
                h.crossing(self, g, id, entered);
            }
        }
    }
    // 298D440 clears only dynamic grants. 2987CE8 reapplies the base without a crossing.
    pub(super) fn tile_rally(&mut self, id: Id, active: bool) {
        let g = self.character(id).tile;
        let Some(def) = &self.tile(g).terrain else {
            return;
        };
        if active {
            if TargetOptions::bind_from(def.options.clone(), self, def.side, ObjectPtr::NULL)
                .verify(self, id)
            {
                self.grant_tile(g, id, false, false);
                self.grant_tile(g, id, true, false);
            }
        } else if let Some(i) = self
            .live(g)
            .grants
            .iter()
            .position(|(key, _)| key.is_none())
        {
            self.clear_dynamic_grants(g, i, id);
        }
    }
    fn clear_dynamic_grants(&mut self, g: Grid, i: usize, target: Id) {
        for uid in std::mem::take(&mut self.live(g).grants[i].1.dynamic) {
            self.remove_buff(BuffId { target, uid });
        }
    }
    pub(crate) fn grant_tile(&mut self, g: Grid, id: Id, entered: bool, switch: bool) {
        let Some(def) = self.tile(g).terrain.clone() else {
            return;
        };
        let p = ObjectPtr::new(self, id);
        let owner = self.is_enemy(id).then_some(p);
        let cell = &self.terrain.cells[&g];
        let index = cell.grants.iter().position(|(key, _)| *key == owner);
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
                // 298779C/298D374: clear even on a miss in the departing unit's container.
                let (_, grants) = self.live(g).grants.remove(i);
                for uid in grants.base.into_iter().chain(grants.dynamic) {
                    self.remove_buff(BuffId { target: id, uid });
                }
            }
            return;
        }
        // 2987F9C checks alive on base enemy entry; dynamic entry (298D528) checks only the options.
        let base = !switch && (!self.is_enemy(id) || self.alive(id));
        if !base && def.groups.len() == 1 {
            return;
        }
        let mode = cell.current;
        if let Some(i) = index {
            if !switch {
                return;
            }
            // 298CD7C: a mode switch clears only the dynamic IDs.
            self.clear_dynamic_grants(g, i, id);
        } else {
            self.live(g).grants.push((owner, Grants::default()));
        }
        let board = Arc::new(self.tile(g).board.clone());
        for i in [0, mode.saturating_add(1)] {
            if !base && i == 0 {
                continue;
            }
            for data in def.groups.get(i).into_iter().flatten() {
                if p.lock(self).is_none() {
                    return;
                }
                let Some(buff) = self.new_buff(
                    id,
                    Some(id),
                    &AbilityBuff {
                        data: data.clone(),
                        board: board.clone(),
                    },
                    None,
                ) else {
                    continue;
                };
                if let Some((_, grants)) = self
                    .live(g)
                    .grants
                    .iter_mut()
                    .find(|(own, _)| *own == owner)
                {
                    if i != 0 {
                        grants.dynamic.push(buff.uid);
                    } else if def.clear {
                        grants.base.push(buff.uid);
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
        if self.tile_mode(g).is_none_or(|current| current == mode) {
            return false;
        }
        let cell = self.live(g);
        cell.current = mode;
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
        }
        // 296D0A8: only requests still held after the tile ticks can consume random draws.
        for (g, key) in std::mem::take(&mut self.terrain.pending) {
            self.reconcile_shared(g, &key);
        }
    }
}
