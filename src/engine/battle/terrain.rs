//! BuffTile occupancy and the map's ordered list of ticking tiles.
use super::BattleController as B;
use crate::engine::{BuffId, Fp, InstanceId as Id, ObjectPtr, PeriodicTicker, TargetOptions};
use crate::entity::AbilityBuff;
use crate::stage::GridPosition as Grid;
use std::{collections::HashMap, sync::Arc};

#[derive(Default, Clone)]
pub(super) struct Tiles {
    cells: HashMap<Grid, Cell>,
    active: Vec<Grid>,
}
#[derive(Clone)]
struct Cell {
    current: usize,
    clocks: [Fp; 3],
    period: PeriodicTicker,
    grants: Vec<(ObjectPtr, Vec<BuffId>)>,
}
impl B {
    pub(super) fn init_cells(&mut self) {
        for g in self.all_tiles() {
            let t = self.tile(g);
            let Some(def) = &t.terrain else { continue };
            let current = if def.reed.is_some() {
                t.board.int("mode").unwrap_or(0) as usize
            } else {
                def.mode
            };
            if def.reed.is_some() || def.update {
                self.terrain.active.push(g);
            }
            self.terrain.cells.insert(
                g,
                Cell {
                    current,
                    clocks: Default::default(),
                    period: PeriodicTicker::waiting(10),
                    grants: vec![],
                },
            );
        }
    }
    pub(in crate::engine) fn terrain_crossing(&mut self, g: Grid, id: Id, entered: bool) {
        let Some(cell) = self.terrain.cells.get(&g) else {
            return;
        };
        let def = self.tile(g).terrain.clone().unwrap();
        let p = ObjectPtr::new(self, id);
        let index = cell.grants.iter().position(|(key, _)| *key == p);
        // BuffTile.CheckTargetInBlackList (298838C) asks the token, not its current stack position.
        let blocked = self.is_character(id)
            && self
                .character_data(id)
                .token
                .as_ref()
                .is_some_and(|t| t.no_tile_buff);
        let accepts = entered
            && !blocked
            && TargetOptions::bind_from(def.options.clone(), self, def.side, ObjectPtr::NULL)
                .verify(self, id);
        if !accepts {
            if let Some(i) = index {
                let (_, buffs) = self.terrain.cells.get_mut(&g).unwrap().grants.remove(i);
                if def.clear || def.groups.len() > 1 {
                    for buff in buffs {
                        self.remove_buff(buff);
                    }
                }
            }
            return;
        }
        if index.is_some() {
            return;
        }
        let mode = cell.current;
        let board = Arc::new(self.tile(g).board.clone());
        self.terrain
            .cells
            .get_mut(&g)
            .unwrap()
            .grants
            .push((p, vec![]));
        for data in def.groups[0]
            .iter()
            .chain(def.groups.get(mode.saturating_add(1)).into_iter().flatten())
        {
            if p.lock(self).is_none() {
                break;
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
            if let Some((_, uids)) = self
                .terrain
                .cells
                .get_mut(&g)
                .unwrap()
                .grants
                .iter_mut()
                .find(|(own, _)| *own == p)
            {
                uids.push(uid);
            }
        }
    }
    fn switch_reed(&mut self, g: Grid, mode: usize) {
        let Some(cell) = self.terrain.cells.get_mut(&g) else {
            return;
        };
        if cell.current == mode {
            return;
        }
        cell.current = mode;
        cell.clocks = Default::default();
        let enemies = self.tile(g).terrain.as_ref().unwrap().enemy_switch;
        for id in self.units_on(g) {
            if enemies || !self.is_enemy(id) {
                self.terrain_crossing(g, id, false);
                self.terrain_crossing(g, id, true);
            }
        }
    }
    /// 25BF624 / 29CA630. PeriodicTicker.due executes Next before the refresh.
    pub(in crate::engine) fn tick_tiles(&mut self, dt: Fp) {
        let mut i = 0;
        while let Some(&g) = self.terrain.active.get(i) {
            i += 1;
            let Some(def) = self.tile(g).terrain.clone() else {
                continue;
            };
            if def.update && self.terrain.cells.get_mut(&g).unwrap().period.due() {
                let occupants = self.enemies_on(g).to_vec();
                for id in occupants {
                    self.terrain_crossing(g, id, true);
                }
            }
            let Some(keys) = &def.reed else { continue };
            let occupied = self.bottom(g).is_some();
            let cell = self.terrain.cells.get_mut(&g).unwrap();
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
                            self.switch_reed(to, 1);
                        }
                    }
                }
                1 => self.switch_reed(g, 2),
                _ => self.switch_reed(g, 0),
            }
        }
    }
}
