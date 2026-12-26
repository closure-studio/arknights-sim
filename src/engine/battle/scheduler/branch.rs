//! BranchRuntime 2A38604, PhaseData 44361CC and the independent branch clock 2A3C07C.
use super::{ActionRef, B, BTreeSet, Fragment, Routine, Scheduler, Sid, Step};
use crate::engine::wait_for_fixed_seconds;
use crate::stage::route::RouteRef;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Pick {
    Next(bool),
    Random(bool),
}
#[derive(Clone)]
pub(super) struct Branch {
    phases: Vec<Phase>,
    cursor: usize,
    left: Vec<usize>,
}
#[derive(Clone)]
pub(crate) struct Phase {
    delay: f32,
    pub actions: Vec<ActionRef>,
    groups: Vec<Vec<ActionRef>>,
}

impl Scheduler {
    pub(crate) fn branch_ready(&self, key: &str, loops: bool) -> bool {
        self.branches.get(key).is_some_and(|b| {
            if loops {
                !b.phases.is_empty()
            } else {
                b.cursor < b.phases.len()
            }
        })
    }
}
impl B {
    pub(super) fn make_branch(&mut self, rows: Vec<Fragment>) -> Branch {
        Branch {
            phases: rows.into_iter().map(|p| self.make_phase(p)).collect(),
            cursor: 0,
            left: vec![],
        }
    }
    pub(crate) fn make_phase(&mut self, p: Fragment) -> Phase {
        let actions: Vec<_> = p.actions.into_iter().map(|a| self.new_action(a)).collect();
        let mut keys = Vec::new();
        let mut groups: Vec<Vec<ActionRef>> = Vec::new();
        for a in &actions {
            if let Some(key) = self
                .action_data(a)
                .random_group
                .as_deref()
                .filter(|k| !k.is_empty())
            {
                let i = keys.iter().position(|&k| k == key).unwrap_or_else(|| {
                    keys.push(key);
                    groups.push(vec![]);
                    groups.len() - 1
                });
                groups[i].push(a.clone());
            }
        }
        Phase {
            delay: p.pre_delay,
            actions,
            groups,
        }
    }
    pub(super) fn pick_phase(&mut self, s: Sid, key: &str, pick: Pick) -> Option<Phase> {
        let n = self.scheduler(s).branches.get(key)?.phases.len();
        if n == 0 {
            return None;
        }
        let i = match pick {
            Pick::Next(loops) => {
                let b = self.scheduler_mut(s).branches.get_mut(key)?;
                if loops && b.cursor >= n {
                    b.cursor = 0;
                }
                if b.cursor >= n {
                    return None;
                }
                b.cursor += 1;
                b.cursor - 1
            }
            Pick::Random(false) => self.random_imp().range_int(0, n as i32) as usize,
            Pick::Random(true) => {
                let left = &mut self.scheduler_mut(s).branches.get_mut(key)?.left;
                if left.is_empty() {
                    left.extend(0..n);
                }
                let count = left.len();
                let index = if count == 1 {
                    0
                } else {
                    self.random_imp().range_int(0, count as i32) as usize
                };
                self.scheduler_mut(s)
                    .branches
                    .get_mut(key)?
                    .left
                    .remove(index)
            }
        };
        Some(self.scheduler(s).branches[key].phases[i].clone())
    }
    pub(crate) fn start_branch(&mut self, s: Sid, key: &str, pick: Pick, block: bool) -> bool {
        if matches!(pick, Pick::Next(_)) && !self.scheduler(s).allow_summon {
            return false;
        }
        let Some(p) = self.pick_phase(s, key, pick) else {
            return false;
        };
        let blocker = (block && matches!(pick, Pick::Random(_))).then(|| Arc::from(key));
        let host = self.scheduler(s).host;
        self.start_battle_coroutine(Some(host), deal_phase(s, p, blocker, None, false));
        true
    }
    /// 2A300E0: the cursor moves even if the index or the route is bad.
    pub(crate) fn branch_route(
        &mut self,
        s: Sid,
        key: &str,
        index: i32,
    ) -> Option<(RouteRef, Arc<str>)> {
        let p = self.pick_phase(s, key, Pick::Next(true))?;
        self.extra_route(p.actions.get(index as usize)?)
    }
    pub(super) fn extra_route(&self, a: &ActionRef) -> Option<(RouteRef, Arc<str>)> {
        let row = self.action_data(a);
        if !matches!(row.action_type, 0 | 13) {
            return None;
        }
        let key = row.key.as_ref().filter(|k| !k.is_empty())?;
        Some((
            self.stage()
                .routes
                .extra
                .get(row.route_index as usize)?
                .clone()?,
            key.clone(),
        ))
    }
    pub(super) fn refresh_phase(
        &mut self,
        p: &Phase,
        mut draw: impl FnMut(f32) -> f32,
    ) -> Vec<ActionRef> {
        let mut packs = BTreeSet::new();
        for a in &p.actions {
            let row = self.action_mut(a);
            row.valid = row.random_group.as_deref().is_none_or(str::is_empty)
                && row.random_pack.as_deref().is_none_or(str::is_empty);
        }
        for group in &p.groups {
            let mut value = draw(
                group
                    .iter()
                    .map(|a| self.action_data(a).weight as f32)
                    .sum(),
            );
            for a in group {
                let row = self.action_mut(a);
                let weight = row.weight as f32;
                if value <= weight + 1e-5 {
                    row.valid = true;
                    if let Some(key) = row.random_pack.as_ref().filter(|v| !v.is_empty()) {
                        packs.insert(key.clone());
                    }
                    break;
                }
                value -= weight;
            }
        }
        p.actions
            .iter()
            .filter(|a| {
                let row = self.action_mut(a);
                row.valid |= row.random_pack.as_ref().is_some_and(|k| packs.contains(k));
                row.valid
            })
            .cloned()
            .collect()
    }
}

pub(crate) type BlockTimer =
    Arc<dyn Fn(&mut B) -> f32 + Send + Sync + std::panic::RefUnwindSafe + std::panic::UnwindSafe>;

/// 2A3C638: dynamic counts are raw, before the refresh or hidden-group filter.
pub(crate) fn deal_phase(
    s: Sid,
    p: Phase,
    block: Option<Arc<str>>,
    timer: Option<BlockTimer>,
    include_total: bool,
) -> Routine {
    let mut queue = None;
    let mut index = 0;
    let mut elapsed = 0.;
    let mut check_timer = true;
    Routine::new(move |b| {
        if queue.is_none() {
            if include_total {
                for a in &p.actions {
                    let row = b.action_data(a);
                    if row.action_type == 0 {
                        b.scheduler_mut(s).total = b.scheduler(s).total.wrapping_add(row.count);
                    }
                }
            }
            if p.actions.is_empty() {
                queue = Some(Vec::new());
                return Step::Yield;
            }
            if let Some(key) = &block {
                b.scheduler_mut(s).block_finish(key, true);
            }
            let actions = b.refresh_phase(&p, |_| {
                panic!("UnityEngine.Random branch reached after validation")
            });
            queue = Some(b.expand(s, actions, p.delay, true));
        }
        while let Some(item) = queue.as_ref().unwrap().get(index) {
            if check_timer {
                let seconds = timer.as_ref().map_or(0., |t| t(b));
                if seconds > 0. {
                    return Step::Child(wait_for_fixed_seconds(seconds));
                }
                check_timer = false;
            }
            let handler = b.scheduler(s).handler;
            if item.time > elapsed {
                let delta = if handler.skipping_branch(b, s) {
                    elapsed = item.time;
                    0.
                } else {
                    (item.time - elapsed).min(0.5)
                };
                elapsed += delta;
                return Step::Child(wait_for_fixed_seconds(delta));
            }
            elapsed = item.time;
            index += 1;
            check_timer = true;
            if handler.skipping_branch(b, s) {
                b.action_done(s, &item.action);
            } else {
                return Step::Child(b.dispatch_action(s, item.action.clone(), None));
            }
        }
        if let Some(key) = block.as_ref().filter(|_| !p.actions.is_empty()) {
            b.scheduler_mut(s).block_finish(key, false);
        }
        Step::Done
    })
}
