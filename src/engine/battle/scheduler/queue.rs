use super::{Action, ActionRef, Arg, B, BattleEvent, Event, Routine, Sid, Step, WaveRef};
use crate::engine::{wait_for_fixed_seconds, wait_while_fixed, wait_while_for_fixed_seconds};
use crate::sort::legacy_sort;
use std::sync::Arc;

pub(crate) type Done = crate::engine::tween::Callback<ActionRef>;
pub(crate) type Execute = fn(Sid, ActionRef, Option<Done>) -> Routine;
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub time: f32,
    pub action: ActionRef,
}

/// The two expansions share action objects but not queues or blocking counts (2A31558).
impl B {
    pub(super) fn expand(
        &mut self,
        s: Sid,
        actions: Vec<ActionRef>,
        delay: f32,
        branch: bool,
    ) -> Vec<Item> {
        let mut queue = Vec::new();
        for a in actions {
            if self.scheduler(s).enabled(self.action_data(&a)) {
                self.expand_one(s, a, delay, branch, &mut queue);
            }
        }
        legacy_sort(&mut queue, |a, b| {
            a.time.partial_cmp(&b.time).expect("finite level times")
        });
        queue
    }
    fn expand_one(
        &mut self,
        s: Sid,
        a: ActionRef,
        delay: f32,
        branch: bool,
        queue: &mut Vec<Item>,
    ) {
        let row = self.action_mut(&a);
        let kind = row.action_type;
        let repeated = matches!(kind, 0 | 1);
        if repeated {
            row.use_extra_route = branch;
        }
        if kind == 1 {
            row.count = 2;
            row.interval = 0.3;
        }
        let count = if repeated { row.count } else { 1 };
        let mut base = row.pre_delay + delay;
        let row = self.action_data(&a);
        if kind == 0 {
            if let Some(item) = row.key.as_deref().and_then(|k| self.scheduler(s).enemy(k)) {
                base = (base - item.delay).max(0.);
            }
        }
        for i in 0..count {
            let time = if repeated {
                base + row.interval * i as f32
            } else {
                base
            };
            queue.push(Item {
                time,
                action: a.clone(),
            });
        }
        let (block, preview, info, route_index, key) = (
            row.block_fragment,
            row.auto_preview_route,
            row.auto_display_enemy_info,
            row.route_index,
            row.key.clone(),
        );
        if !branch && block {
            let sc = self.scheduler_mut(s);
            sc.blocking = sc.blocking.wrapping_add(count);
        }
        if kind == 0 && preview {
            let p = self.new_action(Action {
                action_type: 1,
                route_index,
                pre_delay: base - 3.,
                ..Action::default()
            });
            self.expand_one(s, p, 0., branch, queue);
        }
        if kind == 0 && info {
            let p = self.new_action(Action {
                action_type: 5,
                key,
                pre_delay: base,
                ..Action::default()
            });
            self.expand_one(s, p, 0., branch, queue);
        }
    }
    pub(crate) fn action_done(&mut self, s: Sid, a: &ActionRef) {
        if self.action_data(a).block_fragment {
            let sc = self.scheduler_mut(s);
            sc.blocking = sc.blocking.wrapping_sub(1);
        }
    }
    pub(super) fn dispatch_action(&self, s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
        let kind = self.action_data(&a).action_type;
        let execute = self.stage().schedule.executors[kind as usize];
        execute(s, a, done)
    }
}

pub(super) fn fragment(s: Sid, w: WaveRef, index: usize) -> Routine {
    let mut phase = 0;
    Routine::new(move |b| {
        if phase == 0 {
            let f = b.wave_data(&w).fragments[index].clone();
            let time = b.user_fixed_play_time().0 + crate::engine::Fp::from_float(f.pre_delay);
            let sc = b.scheduler_mut(s);
            sc.blocking = 0;
            sc.fragment = index;
            sc.snapshot.fragment_start = time;
            sc.queue.clear();
            let queue = b.expand(s, f.actions, f.pre_delay, false);
            phase = 1;
            if !queue.is_empty() {
                let sc = b.scheduler_mut(s);
                sc.queue = queue;
                let handler = sc.handler;
                return Step::Child(handler.execute(b, s));
            }
        }
        if phase == 1 {
            phase = 2;
            return Step::Child(wait_while_fixed(move |b| b.scheduler(s).blocking > 0));
        }
        Step::Done
    })
}

/// 2A39768. Re-read the live queue; an invalidated row advances the clock without consuming a frame.
pub(crate) fn execute_queue(s: Sid) -> Routine {
    let mut index = 0;
    let mut previous = 0.;
    let mut pending = None;
    let done: Done = Arc::new(move |b, a| b.action_done(s, &a));
    Routine::new(move |b| {
        loop {
            let sc = b.scheduler(s);
            let item = if let Some(row) = pending.take() {
                row
            } else {
                let Some(row) = sc.queue.get(index).cloned() else {
                    return Step::Done;
                };
                let diff = row.time - previous;
                if diff > 0. {
                    pending = Some(row);
                    return Step::Child(if sc.immediate_skip {
                        wait_while_for_fixed_seconds(
                            move |b| !b.scheduler(s).handler.skipping(b, s),
                            diff,
                        )
                    } else {
                        wait_for_fixed_seconds(diff)
                    });
                }
                row
            };
            if sc.handler.skipping(b, s) {
                return Step::Done;
            }
            previous = item.time;
            let a = item.action;
            let row = index as i32;
            index += 1;
            b.emit(BattleEvent::BeforeAction, None, Arg::Action(a.clone()));
            if b.action_data(&a).valid {
                let action = b.dispatch_action(s, a.clone(), Some(done.clone()));
                b.record(Event::Action3 {
                    completed: b.scheduler(s).completed_waves as i32,
                    index: row,
                    action_type: b.action_data(&a).action_type as u32,
                });
                return Step::Child(action);
            }
        }
    })
}
