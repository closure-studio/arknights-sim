use super::BattleController as B;
use crate::engine::{InstanceId, ObjectPtr};
use crate::stage::GridPosition as Grid;
impl B {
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
            // 27EABE8: the first route owns the crossing.
            while self.on_map(g) && next.insert((g.row, g.col)) {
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
        if self.is_enemy(id) {
            self.terrain_crossing(g, id, on);
        } else {
            let old = self.bottom(g);
            self.crossing_listeners(g, id, on);
            self.tile_changed(g, id, on);
            // BuffTile.OnCharacterEnter 2987140 clears the old slot before testing the new one.
            if let Some(old) = old.filter(|_| on) {
                self.grant_tile(g, old, false, false);
            }
            self.grant_tile(g, id, on, false);
        }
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
