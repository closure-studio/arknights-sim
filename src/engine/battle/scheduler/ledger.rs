//! Ordered reservations, both live lists and the five independent exit counters.
use super::{B, I, Scheduler, Sid};
use crate::trace::Event;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Counts {
    pub finished: i32,
    pub killed: i32,
    pub valid_finished: i32,
    pub valid_killed: i32,
    pub missed: i32,
}
#[derive(Clone, Default)]
pub(super) struct Reservations {
    due: i32,
    shared: Vec<I>,
    specific: BTreeMap<i32, Vec<I>>,
}
fn remove(list: &mut Vec<I>, id: I) -> bool {
    let Some(i) = list.iter().position(|v| *v == id) else {
        return false;
    };
    list.remove(i);
    true
}
impl Scheduler {
    pub(crate) fn finish_current_wave(&mut self, also_final: bool) {
        self.wave_enemies.clear();
        if also_final {
            self.final_enemies.clear();
        }
    }
    pub(crate) fn skip_current_wave(&mut self) {
        self.skipping = true;
        self.wave_enemies.clear();
        self.queue.clear();
        self.blocking = 0;
    }
    pub(crate) fn block_finish(&mut self, key: &Arc<str>, add: bool) {
        if key.is_empty() {
            return;
        }
        if add {
            *self.blockers.entry(key.clone()).or_default() += 1;
        } else if let Some(cnt) = self.blockers.get_mut(key) {
            *cnt -= 1;
            if *cnt == 0 {
                self.blockers.remove(key);
            }
        }
    }
    pub(crate) fn track_next(&mut self, id: I, delta: i32) {
        let r = &mut self.reservations;
        if !r.shared.contains(&id) {
            r.shared.push(id);
        }
        r.due = self.completed_waves.wrapping_add(delta);
    }
    pub(crate) fn track_all(&mut self, delta: i32) {
        let r = &mut self.reservations;
        r.shared.extend_from_slice(&self.wave_enemies);
        r.due = self.completed_waves.wrapping_add(delta);
    }
    pub(crate) fn track_specific(&mut self, id: I, delta: i32) {
        let r = &mut self.reservations;
        r.specific.values_mut().any(|ids| remove(ids, id));
        r.specific
            .entry(self.completed_waves.wrapping_add(delta))
            .or_default()
            .push(id);
    }
    pub(crate) fn release(&mut self, id: I, cancel: bool) {
        remove(&mut self.wave_enemies, id);
        let r = &mut self.reservations;
        if cancel && !remove(&mut r.shared, id) {
            r.specific.values_mut().any(|ids| remove(ids, id));
        }
    }
    fn forget(&mut self, id: I, final_list: bool) {
        self.release(id, false);
        remove(&mut self.reservations.shared, id);
        self.reservations
            .specific
            .values_mut()
            .any(|ids| remove(ids, id));
        if final_list {
            remove(&mut self.final_enemies, id);
        }
    }
}
impl B {
    pub(super) fn merge_reservations(&mut self, s: Sid) {
        let sc = self.scheduler_mut(s);
        let r = &mut sc.reservations;
        let shared = if r.due == sc.completed_waves {
            std::mem::take(&mut r.shared)
        } else {
            Vec::new()
        };
        let specific = r.specific.remove(&sc.completed_waves).unwrap_or_default();
        for id in shared.into_iter().chain(specific) {
            if self.instance_uid(id) != 0
                && self.any_unit(id).is_some_and(|u| u.machine.is_running())
            {
                self.scheduler_mut(s).wave_enemies.push(id);
            }
        }
    }
    /// _VerifyEnemy 2A368A0: on which layer it is now, not where it was made.
    fn verifies(&self, s: Sid, id: I) -> bool {
        self.is_enemy(id)
            && (!self.mode.multi_layer()
                || self.scheduler(s).snapshot.layer == self.unit(id).map_layer)
    }
    /// 2A36A9C: the cleanup is not conditional on this being the first mark.
    pub(crate) fn mark_enemy_killed(&mut self, s: Sid, id: I, not_managed: bool) {
        if !self.verifies(s, id) {
            return;
        }
        let first = !self.enemy(id).options.dont_count;
        self.enemy_mut(id).options.dont_count = true;
        let final_list = not_managed || !self.mode.recycle_to_finish();
        let sc = self.scheduler_mut(s);
        if first {
            sc.counts.killed += 1;
            sc.counts.finished += 1;
        }
        sc.forget(id, final_list);
    }
    /// 2A36038. The signal is global; list membership and the source scheduler are not filters.
    pub(super) fn on_unit_destroyed(&mut self, s: Sid, id: I) {
        if !self.verifies(s, id) {
            return;
        }
        let remove_final = !self.mode.recycle_to_finish();
        self.scheduler_mut(s).forget(id, remove_final);
        let e = self.enemy(id);
        let o = &e.options;
        let death = e
            .unit
            .finish_reason
            .expect("unit finish has a reason")
            .is_death();
        if o.summon {
            let (serial, miss) = (o.serial, !e.unharmful && !death);
            self.routes_mut().runtime.remove(&serial);
            if miss {
                self.scheduler_mut(s).counts.missed += 1;
            }
            return;
        }
        if o.dont_count {
            return;
        }
        let (valid, killed) = (o.valid_count, o.always_killed || death);
        let c = &mut self.scheduler_mut(s).counts;
        c.finished += 1;
        c.killed += i32::from(killed);
        if let Some(n) = valid {
            c.valid_finished += i32::from(n > 0);
            if death {
                c.valid_killed = (c.valid_killed + n).max(0);
            } else if n > 0 {
                c.missed += 1;
            }
        }
    }
    /// 2A36DDC. The switch was sampled when installing this listener.
    pub(super) fn on_enemy_recycled(&mut self, s: Sid, id: I) {
        if self.verifies(s, id) {
            remove(&mut self.scheduler_mut(s).final_enemies, id);
        }
        let counts = self.game().unwrap().counts();
        self.record(Event::Ledger { counts });
    }
}
