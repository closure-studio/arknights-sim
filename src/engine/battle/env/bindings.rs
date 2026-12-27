//! Manager state belongs to the environment instance, not to the map or the prefab.
use super::*;
use crate::engine::BlackboardValue::Number;
use crate::parts::target::tile::compare;

#[derive(Clone, Default)]
pub(super) struct Bindings {
    pub(super) marks: BTreeMap<(i32, i32), Mark>,
    pub(super) stones: Vec<Stone>,
}
#[derive(Clone, Default)]
pub(super) struct Mark {
    pub(super) previous: i32,
    timed: Vec<(i32, Fp)>,
}
#[derive(Clone)]
pub(super) struct Stone {
    ptr: ObjectPtr,
    grid: Grid,
    skill: i32,
    axes: [i32; 2],
    due: Option<u32>,
}
impl B {
    fn env_mut(&mut self, uid: u32) -> Option<&mut System> {
        self.environments
            .slots
            .iter_mut()
            .flatten()
            .find(|s| s.uid == uid)
    }
    pub(crate) fn mark_environment_tile(&mut self, key: &str, g: Grid, value: i32, time: Fp) {
        let Some(s) = self.environments.slots.iter_mut().flatten().find(|s| {
            s.def.key == key
                && s.def
                    .managers
                    .iter()
                    .any(|m| matches!(m, Manager::TileMark(_)))
        }) else {
            return;
        };
        s.bindings
            .marks
            .entry((g.row, g.col))
            .or_default()
            .timed
            .push((value, time));
    }
    // 2959740 expires strictly below zero. 2959AF4 emits on a false -> true edge of the sum.
    pub(super) fn tick_marks(&mut self, uid: u32, settings: &[(i32, i32, String)], dt: Fp) {
        let Some(s) = self.env_mut(uid) else { return };
        let mut events = vec![];
        s.bindings.marks.retain(|&(row, col), mark| {
            let mut value = 0i32;
            mark.timed.retain_mut(|(n, time)| {
                *time = *time - dt;
                if time.below(Fp::from(0)) {
                    return false;
                }
                value = value.wrapping_add(*n);
                true
            });
            if mark.previous != value {
                for (n, op, key) in settings {
                    let test = |v: i32| compare(Fp::from(v), *op, Fp::from(*n));
                    if !test(mark.previous) && test(value) {
                        events.push((Grid { row, col }, key));
                    }
                }
                mark.previous = value;
            }
            !mark.timed.is_empty()
        });
        for (g, key) in events {
            if self.on_map(g) {
                self.broadcast_env(uid, key, None);
            }
        }
    }
    pub(super) fn stone_changed(&mut self, uid: u32, id: InstanceId, born: bool) {
        if !self.is_character(id) {
            return;
        }
        let ptr = ObjectPtr::new(self, id);
        if !born {
            if let Some(s) = self.env_mut(uid) {
                s.bindings.stones.retain(|v| v.ptr != ptr);
            }
            return;
        }
        let data = self.character_data(id);
        let skill = data.member.skill;
        let key = data.member.character.clone();
        let grid = self.grid(id);
        let frame = self.fixed_frame_cnt();
        let Some(s) = self.env_mut(uid) else { return };
        let Some((delay, show)) = s.def.managers.iter().find_map(|m| match m {
            Manager::Stones {
                key: k,
                delay,
                show,
                ..
            } if k == &key => Some((*delay, show.clone())),
            _ => None,
        }) else {
            return;
        };
        let stones = &mut s.bindings.stones;
        stones.push(Stone {
            ptr,
            grid,
            skill,
            axes: [0; 2],
            due: None,
        });
        // 28FD140: occupied cells bridge gaps; 28FC1F4 takes the maximum, not the sum.
        let mut changed = vec![];
        for (axis, (dr, dc)) in [(0, 1), (1, 0)].into_iter().enumerate() {
            let mut line = vec![ptr];
            for dir in [-1, 1] {
                let mut g = grid;
                loop {
                    g.row += dr * dir;
                    g.col += dc * dir;
                    if !self.on_map(g) {
                        break;
                    }
                    let cells = self.units_on(g);
                    if !cells.iter().any(|&u| self.is_character(u)) {
                        break;
                    }
                    let s = self.env_mut(uid).unwrap();
                    if let Some(other) = s
                        .bindings
                        .stones
                        .iter()
                        .find(|v| v.grid == g && v.skill == skill)
                    {
                        line.push(other.ptr);
                    }
                }
            }
            if line.len() < 2 {
                continue;
            }
            for v in &mut self.env_mut(uid).unwrap().bindings.stones {
                if line.contains(&v.ptr) {
                    v.axes[axis] = v.axes[axis].max(line.len() as i32);
                    if v.due.is_none() {
                        v.due = Some(frame.wrapping_add(delay));
                        changed.push(v.ptr);
                    }
                }
            }
        }
        for p in changed {
            if let Some(id) = p.lock(self) {
                self.broadcast_env(uid, &show, Some(id));
            }
        }
    }
    pub(super) fn tick_stones(&mut self, uid: u32, trigger: &str) {
        let frame = self.fixed_frame_cnt();
        let Some(s) = self.env_mut(uid) else { return };
        let mut due = vec![];
        for v in &mut s.bindings.stones {
            if v.due.is_some_and(|n| frame >= n) {
                v.due = None;
                due.push(v.ptr);
            }
        }
        for ptr in due {
            if let Some(id) = ptr.lock(self) {
                self.broadcast_env(uid, trigger, Some(id));
            }
        }
    }
    pub(crate) fn trigger_unit_env(
        &mut self,
        key: &str,
        event: Option<&str>,
        id: InstanceId,
        board: Option<&BoardRef>,
    ) {
        let Some(s) = self.env(key) else { return };
        let uid = s.uid;
        if let (Some(name), Some(board)) = (event, board) {
            let bb = self.boards.get(board);
            let skill = ["skill_1_explode", "skill_2_explode", "skill_3_explode"]
                .iter()
                .position(|k| *k == name);
            if let (Some(skill), Some(row), Some(col)) = (skill, bb.int("row"), bb.int("col")) {
                let g = Grid { row, col };
                if self.on_map(g)
                    && s.def
                        .managers
                        .iter()
                        .any(|m| matches!(m, Manager::Stones { .. }))
                {
                    let [r, c] = s
                        .bindings
                        .stones
                        .iter()
                        .find(|v| v.grid == g && v.skill == skill as i32)
                        .map_or([0, 0], |v| v.axes);
                    let bb = self.boards.get_mut(board);
                    if skill == 1 {
                        bb.put("is_row", Number(r as f32));
                        bb.put("is_col", Number(c as f32));
                    }
                    bb.put("cnt", Number(r.max(c) as f32));
                }
            }
        }
        self.broadcast_env(uid, event.unwrap_or_default(), Some(id));
    }
}
