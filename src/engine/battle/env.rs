//! GlobalEnvSystemController. Dictionary slots determine traversal, not key order (2811598).
mod bindings;
#[cfg(test)]
mod tests;
use super::{BattleController as B, scheduler::Pick};
use crate::engine::PlayerSide;
use crate::engine::{
    BattleEvent, Blackboard, BoardRef, Fp, GameResult, InstanceId, Listener, ObjectPtr,
};
use crate::entity::AbilityRef;
use crate::stage::{
    GridPosition as Grid,
    effects::{Effects, Env, FIRE_RAIN, Manager},
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default, Clone)]
pub(super) struct Environments {
    slots: Vec<Option<System>>,
    free: Vec<usize>,
    next: u32,
    marks: BTreeMap<(i32, i32), i32>,
    circuits: [Vec<(ObjectPtr, i32)>; 2],
    links: BTreeMap<u32, ObjectPtr>,
    rain: Vec<Registration>,
    roots: Vec<(Grid, u8)>,
    live: std::collections::BTreeSet<(i32, i32)>,
}
#[derive(Clone)]
struct Registration {
    owner: ObjectPtr,
    skill: AbilityRef,
    group: (PlayerSide, PlayerSide),
}
impl Registration {
    fn valid(&self, b: &B) -> bool {
        self.owner.lock(b).is_some_and(|id| {
            let u = b.unit(id);
            b.alive(id)
                && b.has_skill(id)
                && b.main_skill(id) == self.skill
                && (u.map_layer, u.player_side) == self.group
                && !b.inactive_players.contains(&u.player_side)
                && (b.ability(&self.skill).cast.active || b.skill_affecting(id))
        })
    }
}
#[derive(Clone)]
struct System {
    collected: Fp,
    fever: Option<Fp>,
    uid: u32,
    def: Arc<Env>,
    board: BoardRef,
    bindings: bindings::Bindings,
    listeners: Vec<(BattleEvent, Listener)>,
}
impl B {
    pub(crate) fn global_board(&mut self, channel: usize) -> BoardRef {
        self.global_boards[channel]
            .get_or_insert_with(|| self.boards.insert(Blackboard::default()))
            .clone()
    }
    pub(crate) fn set_map_tag(&mut self, key: &str, set: bool) {
        let board = self.global_board(2);
        let n = self
            .board(Some(&board))
            .int(key)
            .unwrap_or_default()
            .wrapping_add(if set { 1 } else { -1 });
        self.write(
            Some(&board),
            key,
            crate::engine::BlackboardValue::Number(n as f32),
        );
    }
    pub(crate) fn contains_map_tag(&self, keys: &[String]) -> bool {
        keys.iter().any(|key| {
            self.global_boards[2]
                .as_ref()
                .is_some_and(|h| self.boards.get(h).int(key).unwrap_or(0) > 0)
                || self
                    .game()
                    .is_some_and(|g| g.stage.rules.tags.contains(key))
        })
    }
    pub(super) fn vase_command(&mut self, click: Option<bool>, count: Option<bool>) {
        for system in self.environments.slots.iter().flatten() {
            if !system
                .def
                .managers
                .iter()
                .any(|m| matches!(m, Manager::Vase))
            {
                continue;
            }
            let b = self.boards.get_mut(&system.board);
            for (key, value) in [("lockVaseClick", click), ("lockCountDown", count)] {
                if let Some(v) = value {
                    b.put(
                        key,
                        crate::engine::BlackboardValue::Number(i32::from(v) as f32),
                    );
                }
            }
        }
    }
    // 28F71C8, 28F7D30: first valid registration for this layer and player wins.
    fn prune_rain(&mut self) {
        let mut rain = std::mem::take(&mut self.environments.rain);
        rain.retain(|r| r.valid(self));
        self.environments.rain = rain;
    }
    pub(crate) fn fire_rain_slot(&mut self, id: InstanceId, start: bool) {
        let owner = ObjectPtr::new(self, id);
        self.environments.rain.retain(|r| r.owner != owner);
        if !start {
            return;
        }
        self.ensure_environment(FIRE_RAIN);
        if !self.env(FIRE_RAIN).is_some_and(|e| {
            e.def
                .managers
                .iter()
                .any(|m| matches!(m, Manager::FireRain))
        }) {
            return;
        }
        let u = self.unit(id);
        let row = Registration {
            owner,
            skill: self.main_skill(id),
            group: (u.map_layer, u.player_side),
        };
        if row.valid(self) {
            self.prune_rain();
            self.environments.rain.push(row);
        }
    }
    pub(crate) fn has_fire_rain_slot(&mut self, id: InstanceId) -> bool {
        if !self.is_character(id) {
            return false;
        }
        self.prune_rain();
        let u = self.unit(id);
        self.environments
            .rain
            .iter()
            .find(|r| r.group == (u.map_layer, u.player_side))
            .is_some_and(|r| r.owner.lock(self) == Some(id))
    }
    pub(super) fn load_environment(&mut self, effects: &Effects) {
        for def in &effects.env {
            self.create_env(def.clone(), None);
        }
    }
    fn env(&self, key: &str) -> Option<&System> {
        self.environments
            .slots
            .iter()
            .flatten()
            .find(|e| e.def.key == key)
    }
    pub(crate) fn ensure_environment(&mut self, key: &str) {
        self.ensure_environment_with(key, None);
    }
    pub(crate) fn ensure_environment_with(&mut self, key: &str, input: Option<&BoardRef>) {
        if self.env(key).is_none() {
            if let Some(def) = self.stage().effects.on_demand.get(key).cloned() {
                let board = input.map(|v| self.boards.get(v).clone());
                self.create_env(def, board.as_ref());
            }
        }
    }
    pub(crate) fn fever(&self, key: &str) -> Option<(bool, bool)> {
        let s = self.env(key)?;
        Some((s.collected >= s.def.fever?.0, s.fever.is_some()))
    }
    pub(crate) fn change_fever(&mut self, key: &str, owner: InstanceId, add: Option<Fp>) -> bool {
        let starts = add.is_none() && self.is_character(owner) && self.has_skill(owner);
        let Some(s) = self
            .environments
            .slots
            .iter_mut()
            .flatten()
            .find(|s| s.def.key == key)
        else {
            return false;
        };
        let Some((need, duration)) = s.def.fever else {
            return false;
        };
        if s.fever.is_some() {
            return true;
        }
        if let Some(by) = add {
            s.collected = Fp::from_float((s.collected + by).as_float().clamp(0., need.as_float()));
        } else if starts && !s.collected.below(need) {
            s.collected = Fp::from(0);
            s.fever = Some(duration);
            let def = s.def.clone();
            for m in &def.managers {
                if let Manager::Fever(signal) = m {
                    self.trigger_env(key, signal, None);
                }
            }
        }
        true
    }
    pub(crate) fn env_board(&self, key: &str) -> Option<&BoardRef> {
        self.env(key).map(|s| &s.board)
    }
    pub(super) fn create_env(&mut self, def: Arc<Env>, input: Option<&Blackboard>) -> u32 {
        let mut values = def.defaults.clone();
        values.assign(input.unwrap_or(&def.input));
        let board = self.boards.insert(values);
        self.environments.next = self.environments.next.wrapping_add(1);
        let uid = self.environments.next;
        let mut listeners = vec![];
        for manager in &def.managers {
            if matches!(manager, Manager::Stones { .. }) {
                for event in [BattleEvent::UnitBorn, BattleEvent::UnitFinish] {
                    let cb: Listener = Arc::new(move |b, (unit, _)| {
                        if let Some(id) = unit {
                            b.stone_changed(uid, id, event == BattleEvent::UnitBorn);
                        }
                    });
                    self.events.listen(event, false, &cb);
                    listeners.push((event, cb));
                }
            }
            for (event, signal) in manager.events() {
                let signal = signal.clone();
                let cb: Listener =
                    Arc::new(move |b, (unit, _)| b.broadcast_env(uid, &signal, unit));
                self.events.listen(event, false, &cb);
                listeners.push((event, cb));
            }
        }
        assert!(
            self.env(&def.key).is_none(),
            "duplicate environment key after Init: {}",
            def.key
        );
        let s = Some(System {
            bindings: Default::default(),
            collected: Fp::from(0),
            fever: None,
            uid,
            def,
            board,
            listeners,
        });
        let all = &mut self.environments;
        if let Some(i) = all.free.pop() {
            all.slots[i] = s;
        } else {
            all.slots.push(s);
        }
        uid
    }
    // 28E6FA4–703C / 28E9DC4. A callback from a replaced link cannot remove its successor.
    pub(super) fn track_chain_shot(&mut self, shot: InstanceId) {
        use crate::entity::ProjectileEvent::{Eliminate, Stop};
        let p = self.shot(shot);
        if !self
            .environments
            .slots
            .iter()
            .flatten()
            .flat_map(|e| &e.def.managers)
            .any(|m| matches!(m,Manager::Chain(k) if k==p.data.key.as_ref()))
        {
            return;
        }
        let Some(source) = p.source.lock(self) else {
            return;
        };
        let uid = self.instance_uid(source);
        let ptr = ObjectPtr::new(self, shot);
        if let Some(old) = self
            .environments
            .links
            .insert(uid, ptr)
            .and_then(|p| p.lock(self))
        {
            self.stop_shot(old);
        }
        let cb: super::projectile::ShotCallback = Arc::new(move |b, _| {
            if b.environments.links.get(&uid) == Some(&ptr) {
                b.environments.links.remove(&uid);
            }
        });
        self.register_shot_callback(shot, Stop, cb.clone());
        self.register_shot_callback(shot, Eliminate, cb);
    }
    /// 291F4D8, 2920358. Breadth first over connected port and river devices; ties keep the earlier port.
    pub(crate) fn port_ship(&mut self, key: &str, port: InstanceId, spawn: bool) -> bool {
        use super::scheduler::summon::RouteSpawn;
        use crate::stage::{map::MotionMode, route::RouteData};
        let Some((enemy, buffs, board)) = self.env(key).and_then(|e| {
            e.def.managers.iter().find_map(|m| {
                if let Manager::Ships(k, buffs) = m {
                    Some((k.clone(), buffs.clone(), e.board.clone()))
                } else {
                    None
                }
            })
        }) else {
            return false;
        };
        let start = self.grid(port);
        let mut queue = std::collections::VecDeque::from([start]);
        let mut seen = std::collections::HashSet::from([start]);
        let mut parents = std::collections::HashMap::new();
        let mut farthest = None;
        let mut distance = 0;
        while let Some(g) = queue.pop_front() {
            for (dx, dy) in [(1, 0), (0, -1), (-1, 0), (0, 1)] {
                let other = Grid {
                    row: g.row + dy,
                    col: g.col + dx,
                };
                if !self.on_map(other) || !seen.insert(other) {
                    continue;
                }
                let mut tags = self
                    .units_on(other)
                    .into_iter()
                    .filter(|&id| !self.is_enemy(id))
                    .flat_map(|id| &self.character_data(id).tags);
                let port = tags.clone().any(|k| k == "LHPORT");
                if !port && !tags.any(|k| k == "LHHE") {
                    continue;
                }
                parents.insert(other, g);
                queue.push_back(other);
                let n = (other.row - start.row).abs() + (other.col - start.col).abs();
                if port && n > distance {
                    distance = n;
                    farthest = Some(other);
                }
            }
        }
        let Some(end) = farthest else { return false };
        if !spawn {
            return true;
        }
        let mut data = RouteData::new(MotionMode::Fly, start, end);
        let mut at = parents[&end];
        while at != start {
            data.move_and_wait(0.);
            data.checkpoints.last_mut().unwrap().position = at;
            at = parents[&at];
        }
        data.checkpoints.reverse();
        let route = self.generate_route(data);
        let Some(ship) = self.spawn_with_host_route(
            self.current_sid(),
            &enemy,
            route,
            Some(port),
            &RouteSpawn {
                harmless: true,
                ..Default::default()
            },
            None,
        ) else {
            return false;
        };
        // 29207A0..A00: host at departure, buff source at the destination.
        let source = self
            .units_on(end)
            .into_iter()
            .filter(|&id| {
                !self.is_enemy(id) && self.character_data(id).tags.iter().any(|t| t == "LHPORT")
            })
            .last();
        for buff in buffs {
            self.new_buff_from_boards(ship, source, &buff, &board, None, None);
        }
        true
    }
    pub(crate) fn trigger_env(&mut self, key: &str, signal: &str, unit: Option<InstanceId>) {
        if let Some(uid) = self.env(key).map(|e| e.uid) {
            self.broadcast_env(uid, signal, unit);
        }
    }
    fn broadcast_env(&mut self, uid: u32, signal: &str, target: Option<InstanceId>) {
        let Some(s) = self
            .environments
            .slots
            .iter()
            .flatten()
            .find(|s| s.uid == uid)
        else {
            return;
        };
        let (def, board) = (s.def.clone(), s.board.clone());
        if target.is_some_and(|id| self.any_unit(id).is_none()) {
            return;
        }
        for e in &def.executors {
            if target.is_some_and(|id| !self.alive(id)) && !e.allow_dead {
                continue;
            }
            for branch in &e.branches {
                if branch.event != signal {
                    continue;
                }
                let key = self
                    .boards
                    .get(&board)
                    .text(&branch.key)
                    .unwrap_or(&branch.default)
                    .to_owned();
                self.start_branch(self.current_sid(), &key, Pick::Next(branch.loops), false);
            }
        }
    }
    pub(crate) fn remove_env(&mut self, key: &str) {
        let env = &mut self.environments;
        if let Some(i) = env
            .slots
            .iter()
            .position(|e| e.as_ref().is_some_and(|s| s.def.key == key))
        {
            if key == FIRE_RAIN {
                env.rain.clear();
            }
            let s = env.slots[i].take().unwrap();
            env.free.push(i);
            for (event, cb) in s.listeners {
                self.events.forget(event, &cb);
            }
        }
    }
    pub(in crate::engine) fn tick_environment(&mut self, dt: Fp) {
        if self.environments.slots.is_empty() {
            return;
        }
        let snapshot: Vec<_> = self
            .environments
            .slots
            .iter()
            .flatten()
            .map(|s| (s.uid, s.def.clone(), s.board.clone()))
            .collect();
        for (uid, def, board) in &snapshot {
            for manager in &def.managers {
                let bb = self.boards.get(board);
                let elapsed = match manager {
                    Manager::Main16 if bb.int("is_record_time").unwrap_or(0) != 0 => {
                        self.user_fixed_play_time().0
                    }
                    Manager::Act44
                        if bb.int("level").unwrap_or(0) != 0
                            && bb.int("times").unwrap_or(10) > 0 =>
                    {
                        self.fixed_play_time()
                    }
                    Manager::Fever(_) => {
                        if let Some(s) = self
                            .environments
                            .slots
                            .iter_mut()
                            .flatten()
                            .find(|s| s.def.key == def.key)
                        {
                            s.fever = s.fever.and_then(|t| t.above(Fp::from(0)).then(|| t - dt));
                        }
                        continue;
                    }
                    Manager::FireRain => {
                        self.prune_rain();
                        continue;
                    }
                    Manager::TileMark(settings) => {
                        self.tick_marks(*uid, settings, dt);
                        continue;
                    }
                    Manager::Stones { trigger, .. } => {
                        self.tick_stones(*uid, trigger);
                        continue;
                    }
                    _ => continue,
                };
                let limit = self.stage().rules.max_time;
                if self.is_playing()
                    && limit > 0.
                    && (Fp::from_float(limit) - elapsed).at_most(Fp::from(0))
                {
                    self.finish_game(GameResult::Win, false, None);
                }
            }
        }
        for (_, def, board) in snapshot.iter().rev() {
            if def.release.is_some_and(|release| release(self, board)) {
                self.remove_env(&def.key);
            }
        }
    }
    pub(crate) fn unmark_grid(&mut self, grid: Grid, mask: i32) {
        if let Some(value) = self.environments.marks.get_mut(&(grid.row, grid.col)) {
            *value &= !mask;
        }
    }
    pub(crate) fn mark_grid(&mut self, grid: Grid, value: i32) {
        *self
            .environments
            .marks
            .entry((grid.row, grid.col))
            .or_default() |= value;
    }
    pub(crate) fn tile_marked(&self, grid: Grid, mask: i32) -> bool {
        self.environments
            .marks
            .get(&(grid.row, grid.col))
            .is_some_and(|v| v & mask != 0)
    }
    // 27E7BF4 / 27E83C4: the identity of a route is its source tile and facing.
    pub(crate) fn set_circuit(&mut self, id: InstanceId, on: bool) {
        let origin = (self.grid(id), self.unit(id).direction);
        if on {
            if self.environments.roots.contains(&origin) {
                return;
            }
            self.environments.roots.push(origin);
        } else {
            self.environments.roots.retain(|p| *p != origin);
        }
        self.refresh_circuits();
    }
    pub(crate) fn refresh_circuits(&mut self) {
        let mut next = std::collections::BTreeSet::new();
        for &(mut g, mut dir) in &self.environments.roots {
            let mut visited = std::collections::BTreeSet::new();
            while self.on_map(g) && visited.insert((g.row, g.col)) {
                next.insert((g.row, g.col));
                // 27EAE24–CC: a living operator redirects the path.
                if let Some(id) = self.bottom(g).filter(|&id| {
                    self.alive(id)
                        && self.character(id).category == crate::engine::OptionsData::DEFAULT
                        && self.character_data(id).profession & 639 != 0
                }) {
                    dir = self.unit(id).direction;
                }
                let (row, col) = crate::stage::map::FOUR[dir as usize];
                g.row += row;
                g.col += col;
            }
        }
        let prior = std::mem::replace(&mut self.environments.live, next);
        let edges = prior
            .symmetric_difference(&self.environments.live)
            .copied()
            .collect::<Vec<_>>();
        for (row, col) in edges {
            for id in self.units_on(Grid { row, col }) {
                if self.is_enemy(id)
                    || self.character(id).category == crate::engine::OptionsData::DEFAULT
                {
                    self.magic_edge(id, !prior.contains(&(row, col)));
                }
            }
        }
    }
    pub(super) fn route_crossing(&mut self, g: Grid, id: InstanceId, on: bool) {
        self.terrain_crossing(g, id, on);
        if self.environments.live.contains(&(g.row, g.col))
            && (self.is_enemy(id)
                || self.character(id).category == crate::engine::OptionsData::DEFAULT)
        {
            self.magic_edge(id, on);
            if !self.is_enemy(id) {
                self.refresh_circuits();
            }
        }
    }
    /// A net crossing per allocation, not one event per cell (27E4EB0, 27EBE08).
    pub(crate) fn magic_edge(&mut self, id: InstanceId, entered: bool) {
        let p = ObjectPtr::new(self, id);
        let side = usize::from(self.is_enemy(id));
        let pending = &mut self.environments.circuits[side];
        let first = pending.is_empty();
        let by = if entered { 1 } else { -1 };
        if let Some((_, n)) = pending.iter_mut().find(|(k, _)| *k == p) {
            *n += by;
        } else {
            pending.push((p, by));
        }
        if first {
            self.invoke_next_fixed_frame(None, move |b| {
                use crate::engine::{BuffEvent, context::Layer};
                for (p, n) in std::mem::take(&mut b.environments.circuits[side]) {
                    if let Some(id) = p.lock(b).filter(|_| n != 0) {
                        b.raise(
                            if n > 0 {
                                BuffEvent::EnterMagiccircuit
                            } else {
                                BuffEvent::LeaveMagiccircuit
                            },
                            id,
                            Layer::default(),
                        );
                    }
                }
            });
        }
    }
}
