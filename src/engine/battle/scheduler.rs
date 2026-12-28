//! SchedulerDriver and its independently hosted schedulers (2A41C18, 2A39AB8).
pub(crate) mod branch;
mod ledger;
mod preview;
mod queue;
mod spawn;
pub(crate) mod summon;
#[cfg(test)]
mod tests;
use super::{BattleController as B, Game, GameResult, PlayerSide, SchedulerCounts, finish::Tail};
use crate::engine::{
    Arg, BattleEvent, CoroutineHost, CoroutineId, Fp, InstanceId as I, Listener, Routine, Step,
    heap::{Handle, Heap},
    wait_while_fixed, wait_while_for_fixed_seconds,
};
use crate::stage::enemy::EnemyEntry;
use crate::stage::schedule::{Action, Fragment, Wave};
use crate::trace::Event;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) use branch::Pick;
pub(crate) use preview::Preview;
pub(crate) use queue::{Done, Execute, execute_queue};
pub(crate) use spawn::Options;
pub(crate) type Sid = i32;
pub(crate) const MAIN: Sid = -1;
pub(crate) type ActionRef = Handle<Action>;
pub(crate) type WaveRef = Handle<Wave<ActionRef>>;
pub(crate) type Preprocess = fn(&mut B, &mut Vec<Wave>, Option<Sid>);
pub(crate) type Completed = Arc<dyn Fn(&mut B, Sid) + Send + Sync + UnwindSafe + RefUnwindSafe>;

pub(crate) trait WaveHandler: Send + Sync + UnwindSafe + RefUnwindSafe {
    fn skipping(&self, b: &B, s: Sid) -> bool;
    fn skipping_branch(&self, b: &B, s: Sid) -> bool {
        b.scheduler(s).skip_branch
    }
    fn before(&self, b: &mut B, s: Sid, w: &WaveRef) -> Routine;
    fn after(&self, b: &mut B, s: Sid, w: &WaveRef) -> Routine;
    fn execute(&self, b: &mut B, s: Sid) -> Routine;
}
pub(crate) trait WavePlugin: Send + Sync + UnwindSafe + RefUnwindSafe {
    fn has_before(&self, b: &mut B, s: Sid) -> bool;
    fn has_after(&self, b: &mut B, s: Sid) -> bool;
    fn before(&self, b: &mut B, s: Sid) -> Routine;
    fn after(&self, b: &mut B, s: Sid) -> Routine;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Snapshot {
    pub wave_start: Fp,
    pub fragment_start: Fp,
    pub layer: PlayerSide,
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    NotStarted,
    Running,
    Finished,
}
#[derive(Clone, Default)]
pub(crate) struct Input {
    pub index: Sid,
    pub layer: PlayerSide,
    pub necessary: bool,
    pub waves: Vec<Wave>,
    pub branches: crate::stage::schedule::Branches,
    pub enable: BTreeSet<Arc<str>>,
    pub disable: BTreeSet<Arc<str>>,
    pub immediate_skip: bool,
}
#[derive(Clone, Default)]
pub(super) struct Driver {
    slots: Vec<Scheduler>,
    waves: Heap<Wave<ActionRef>>,
    actions: Heap<Action>,
    completed: Option<Completed>,
    pub(super) critical: Option<Arc<str>>,
}
#[derive(Clone)]
pub(crate) struct Scheduler {
    index: Sid,
    necessary: bool,
    state: State,
    host: CoroutineHost,
    handle: Option<CoroutineId>,
    handler: &'static dyn WaveHandler,
    bound: bool,
    plugins: Vec<Arc<dyn WavePlugin>>,
    pub waves: Vec<WaveRef>,
    pub enabled: BTreeSet<Arc<str>>,
    pub enemies: Vec<EnemyItem>,
    pub wave_enemies: Vec<I>,
    pub final_enemies: Vec<I>,
    pub total: i32,
    pub completed_waves: i32,
    pub serial: u32,
    pub counts: ledger::Counts,
    reservations: ledger::Reservations,
    pub snapshot: Snapshot,
    pub queue: Vec<queue::Item>,
    pub wave: usize,
    pub fragment: usize,
    pub blocking: i32,
    pub skipping: bool,
    pub skip_branch: bool,
    branches: BTreeMap<Arc<str>, branch::Branch>,
    pub post_delay: bool,
    pub allow_summon: bool,
    immediate_skip: bool,
    pub blockers: BTreeMap<Arc<str>, i32>,
}
#[derive(Clone)]
pub(crate) struct EnemyItem {
    pub entry: EnemyEntry,
    pub template: usize,
    pub spec: Arc<crate::stage::squad::EnemySpec>,
    pub delay: f32,
    pub valid_count: Option<i32>,
}
impl Scheduler {
    fn new(input: &Input, host: CoroutineHost, handler: &'static dyn WaveHandler) -> Self {
        Self {
            index: input.index,
            necessary: input.necessary,
            host,
            handler,
            bound: false,
            handle: None,
            state: State::NotStarted,
            plugins: vec![],
            waves: vec![],
            enabled: Default::default(),
            enemies: vec![],
            wave_enemies: vec![],
            final_enemies: vec![],
            total: 0,
            completed_waves: 0,
            serial: 0,
            counts: Default::default(),
            reservations: Default::default(),
            snapshot: Snapshot {
                layer: input.layer,
                ..Default::default()
            },
            queue: vec![],
            wave: 0,
            fragment: 0,
            blocking: 0,
            skipping: false,
            skip_branch: false,
            branches: BTreeMap::new(),
            post_delay: false,
            allow_summon: true,
            immediate_skip: input.immediate_skip,
            blockers: Default::default(),
        }
    }
    pub fn enabled(&self, a: &Action) -> bool {
        a.hidden_group
            .as_ref()
            .is_none_or(|k| self.enabled.contains(k))
    }
    pub fn enemy(&self, key: &str) -> Option<&EnemyItem> {
        self.enemies
            .iter()
            .find(|e| e.entry.level_key.as_ref() == key)
    }
    pub fn excluded(&self, a: &Action) -> bool {
        a.key.as_deref().filter(|k| !k.is_empty()).is_some_and(|k| {
            a.not_count_in_total
                || self
                    .enemy(k)
                    .is_some_and(|e| e.entry.data.not_count_in_total)
        })
    }
    pub fn remaining(&self) -> i32 {
        self.total.wrapping_sub(self.counts.finished)
    }
    pub fn progress(&self) -> f32 {
        if self.total == 0 {
            1.
        } else {
            (self.counts.killed as f32 / self.total as f32).clamp(0., 1.)
        }
    }
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "2814F14: the vase manager belongs to P6")
    )]
    pub fn add_total(&mut self, by: i32) {
        if by > 0 {
            self.total = self.total.wrapping_add(by);
        }
    }
    pub fn update_waves(&mut self, waves: Vec<WaveRef>) {
        if !waves.is_empty() {
            self.waves = waves;
        }
    }
}
impl Game {
    pub fn counts(&self) -> SchedulerCounts {
        let s = &self.driver.slots[0];
        SchedulerCounts {
            wave_enemies: s.wave_enemies.len(),
            final_enemies: s.final_enemies.len(),
            blocking: s.blocking,
            spawned_enemies_cnt: s.serial,
            spawned_waves_cnt: s.completed_waves as u32,
            finished_enemies_cnt: s.counts.finished as u32,
            killed: s.counts.killed,
            valid_missed: s.counts.missed,
        }
    }
}
impl B {
    fn record_wave(&mut self, s: Sid, state: u8) {
        let completed = self.scheduler(s).completed_waves as i32;
        self.record(Event::Wave3 { completed, state });
    }
    pub(crate) fn critical_pause(&self) -> bool {
        self.game().is_some_and(|g| g.driver.critical.is_some())
    }
    pub(crate) fn current_sid(&self) -> Sid {
        if !self.mode.multi_layer() {
            return MAIN;
        }
        let game = self.game().unwrap();
        let layer = self
            .context
            .0
            .top
            .source
            .and_then(|p| p.lock(self))
            .map_or(game.inputs.camera_layer, |id| self.unit(id).map_layer);
        // 2A42920 searches sub-schedulers only, even when the main snapshot has this layer.
        game.driver
            .slots
            .iter()
            .find(|s| s.index != MAIN && s.snapshot.layer == layer)
            .map_or(MAIN, |s| s.index)
    }
    pub(crate) fn scheduler(&self, s: Sid) -> &Scheduler {
        self.game()
            .unwrap()
            .driver
            .slots
            .iter()
            .find(|a| a.index == s)
            .expect("registered scheduler")
    }
    pub(crate) fn scheduler_mut(&mut self, s: Sid) -> &mut Scheduler {
        self.running_game()
            .driver
            .slots
            .iter_mut()
            .find(|a| a.index == s)
            .expect("registered scheduler")
    }
    pub(crate) fn action_data(&self, a: &ActionRef) -> &Action {
        self.game().unwrap().driver.actions.get(a)
    }
    pub(crate) fn action_mut(&mut self, a: &ActionRef) -> &mut Action {
        self.running_game().driver.actions.get_mut(a)
    }
    pub(crate) fn wave_data(&self, w: &WaveRef) -> &Wave<ActionRef> {
        self.game().unwrap().driver.waves.get(w)
    }
    pub(crate) fn wave_mut(&mut self, w: &WaveRef) -> &mut Wave<ActionRef> {
        self.running_game().driver.waves.get_mut(w)
    }
    pub(crate) fn new_action(&mut self, a: Action) -> ActionRef {
        self.running_game().driver.actions.insert(a)
    }
    fn make_wave(&mut self, w: Wave) -> WaveRef {
        let fragments = w
            .fragments
            .into_iter()
            .map(|f| Fragment {
                pre_delay: f.pre_delay,
                actions: f.actions.into_iter().map(|a| self.new_action(a)).collect(),
            })
            .collect();
        self.running_game().driver.waves.insert(Wave {
            pre_delay: w.pre_delay,
            post_delay: w.post_delay,
            max_time_waiting_for_next_wave: w.max_time_waiting_for_next_wave,
            advanced_wave_tag: w.advanced_wave_tag,
            fragments,
        })
    }
    pub(crate) fn is_replay(&self) -> bool {
        matches!(
            self.game().unwrap().operations,
            super::operation::Operations::Replay { .. }
        )
    }
    pub(crate) fn predefined_character(&self, alias: &str) -> Option<I> {
        self.tables().of_type(false).iter().copied().find(|&id| {
            let d = self.character_data(id);
            d.placed.as_ref().is_some_and(|p| {
                if p.alias.is_empty() {
                    d.member.character == alias
                } else {
                    p.alias == alias
                }
            })
        })
    }
    pub(crate) fn activate_predefined(&mut self, alias: &str, reason: &str) -> bool {
        let hidden = self.reveal_cards(Some(alias), reason);
        let preset = self.predefined(Some(alias), true);
        if hidden != preset || (!hidden && self.mode.sandbox_presets()) {
            return true;
        }
        eprintln!("Expected exactly one hidden card or preset for {alias}");
        false
    }
    pub(super) fn init_schedulers(&mut self) {
        let mode = self.mode.clone();
        let main = Input {
            index: MAIN,
            necessary: true,
            waves: self.stage().waves.clone(),
            branches: self.stage().branches.clone(),
            enable: self.stage().rules.enabled.clone(),
            disable: self.stage().rules.disabled.clone(),
            ..Input::default()
        };
        let subs = mode.sub_schedulers(self);
        for input in std::iter::once(main).chain(subs) {
            let s = input.index;
            if self
                .running_game()
                .driver
                .slots
                .iter()
                .any(|a| a.index == s)
            {
                eprintln!("Duplicate scheduler {s}");
                continue;
            }
            let host = self.create_coroutine_host(true);
            let handler = self.stage().schedule.handler;
            self.running_game()
                .driver
                .slots
                .push(Scheduler::new(&input, host, handler));
            if s == MAIN {
                self.reset_scheduler(input);
            } else {
                let pre = mode.sub_preprocessor(self, s);
                self.setup_schedule(input, pre);
            }
        }
        let completed = mode.scheduler_completed(self, Self::finish_schedule);
        self.running_game().driver.completed = completed;
        for plugin in mode.wave_plugins(self) {
            self.register_wave_plugin(plugin);
        }
    }
    pub(crate) fn register_wave_plugin(&mut self, p: Arc<dyn WavePlugin>) {
        for s in &mut self.running_game().driver.slots {
            s.plugins.push(p.clone());
        }
    }
    pub(crate) fn reset_scheduler(&mut self, input: Input) {
        let pre = self.mode.clone().preprocessor(self);
        self.setup_schedule(input, pre);
    }
    fn setup_schedule(&mut self, mut input: Input, pre: Preprocess) {
        let s = input.index;
        pre(self, &mut input.waves, (s != MAIN).then_some(s));
        self.mode.clone().preprocess_level(self, &mut input);
        if !self.scheduler(s).bound {
            let handler = self.mode.clone().wave_handler(self, s);
            let sc = self.scheduler_mut(s);
            sc.handler = handler;
            sc.bound = true;
            let destroyed: Listener =
                Arc::new(move |b, (id, _)| b.on_unit_destroyed(s, id.unwrap()));
            self.events
                .listen(BattleEvent::UnitFinish, false, &destroyed);
            if self.mode.recycle_to_finish() {
                let recycled: Listener =
                    Arc::new(move |b, (id, _)| b.on_enemy_recycled(s, id.unwrap()));
                self.events
                    .listen(BattleEvent::EnemyRecycled, false, &recycled);
            }
        }
        input.enable.retain(|key| !input.disable.contains(key));
        self.scheduler_mut(s).enabled = input.enable;
        self.build_enemy_table(s);
        let mut total = 0i32;
        for a in input
            .waves
            .iter()
            .flat_map(|w| &w.fragments)
            .flat_map(|f| &f.actions)
        {
            let scheduler = self.scheduler(s);
            if a.action_type == 0 && scheduler.enabled(a) && !scheduler.excluded(a) {
                total = total.wrapping_add(a.count);
            }
        }
        let waves = input.waves.into_iter().map(|w| self.make_wave(w)).collect();
        let branches = input
            .branches
            .into_iter()
            .map(|(key, rows)| (key, self.make_branch(rows)))
            .collect();
        let sc = self.scheduler_mut(s);
        sc.branches = branches;
        sc.total = total;
        sc.waves.clear();
        sc.update_waves(waves);
        sc.completed_waves = 0;
        sc.counts = ledger::Counts {
            killed: sc.counts.killed,
            ..Default::default()
        };
        sc.serial = if s > 0 { (s as u32) << 16 } else { 0 };
        sc.skipping = false;
        sc.blockers.clear();
    }
    pub(super) fn start_schedulers(&mut self) {
        if self.mode.do_default_schedule() {
            self.start_scheduler(MAIN);
        }
    }
    pub(crate) fn start_scheduler(&mut self, s: Sid) {
        let sc = self.scheduler_mut(s);
        if sc.state != State::NotStarted {
            return;
        }
        sc.state = State::Running;
        sc.wave_enemies.clear();
        sc.final_enemies.clear();
        let host = sc.host;
        let handle = self.start_battle_coroutine(Some(host), do_schedule(s));
        self.scheduler_mut(s).handle = Some(handle);
    }
    pub(crate) fn stop_scheduler(&mut self, s: Sid) {
        let sc = self.scheduler_mut(s);
        if s == MAIN {
            sc.state = State::NotStarted;
        }
        sc.handle = None;
        let host = sc.host;
        self.stop_all_battle_coroutines(host);
    }
    pub(super) fn stop_schedulers(&mut self) {
        for i in 0..self.running_game().driver.slots.len() {
            let s = self.running_game().driver.slots[i].index;
            self.stop_scheduler(s);
        }
    }
    fn schedule_complete(&mut self, s: Sid) {
        let sc = self.scheduler_mut(s);
        sc.handle = None;
        sc.state = State::Finished;
        let d = &self.running_game().driver;
        if let Some(callback) = d.completed.clone() {
            callback(self, s);
        } else if d
            .slots
            .iter()
            .all(|sc| (!sc.necessary && sc.index != MAIN) || sc.state == State::Finished)
        {
            self.finish_game(GameResult::Win, false, None);
        }
    }
    /// Scheduler.DoFinishGame 2A31120, not BattleController.FinishGame.
    pub(crate) fn finish_schedule(&mut self, s: Sid, tail: Tail) {
        if let Some(id) = self.scheduler_mut(s).handle.take() {
            self.stop_battle_coroutine(id);
        }
        let mut i = 0;
        self.start_battle_coroutine(
            None,
            Routine::new(move |b| {
                if let Some(p) = b.scheduler(s).plugins.get(i).cloned() {
                    i += 1;
                    return Step::Child(p.after(b, s));
                }
                tail(b);
                Step::Done
            }),
        );
    }
}

fn do_schedule(s: Sid) -> Routine {
    #[derive(Clone, Copy)]
    enum Next {
        Before,
        Waves,
        Poll,
        After,
    }
    let mut next = Next::Before;
    let mut plugin = 0;
    let mut wave = 0;
    let mut hooked = false;
    Routine::new(move |b| {
        loop {
            let mode = b.mode.clone();
            match next {
                Next::Before | Next::After => {
                    while let Some(p) = b.scheduler(s).plugins.get(plugin).cloned() {
                        plugin += 1;
                        if matches!(next, Next::Before) {
                            if p.has_before(b, s) {
                                return Step::Child(p.before(b, s));
                            }
                        } else if p.has_after(b, s) {
                            return Step::Child(p.after(b, s));
                        }
                    }
                    if matches!(next, Next::After) {
                        b.schedule_complete(s);
                        return Step::Done;
                    }
                    plugin = 0;
                    hooked = mode.hook_get_next_wave(b);
                    next = Next::Waves;
                }
                Next::Waves => {
                    let index = if hooked {
                        mode.next_wave(b)
                    } else {
                        Some(wave)
                    };
                    if let Some((i, w)) =
                        index.and_then(|i| b.scheduler(s).waves.get(i).map(|w| (i, w.clone())))
                    {
                        let successor = !hooked && b.scheduler(s).waves.get(i + 1).is_some();
                        wave += 1;
                        return Step::Child(deal_wave(s, i, w, successor));
                    }
                    next = Next::Poll;
                    return Step::Child(mode.final_schedule(b, s));
                }
                Next::Poll => {
                    next = Next::After;
                    return Step::Child(wait_while_fixed(move |b| {
                        !b.scheduler(s).final_enemies.is_empty()
                            || b.mode.clone().game_not_finish_condition(b)
                            || !b.scheduler(s).blockers.is_empty()
                    }));
                }
            }
        }
    })
}

fn deal_wave(s: Sid, index: usize, w: WaveRef, successor: bool) -> Routine {
    #[derive(Clone, Copy)]
    enum Next {
        Start,
        Fragment,
        Release,
        Done,
    }
    let mut next = Next::Start;
    let mut i = 0;
    // The state 3 or 4 of the native routine 2A3AEA8: whether its last wait has a limit.
    let mut waited = 0;
    Routine::new(move |b| {
        let handler = b.scheduler(s).handler;
        match next {
            Next::Start => {
                b.record_wave(s, 0);
                let now = b.user_fixed_play_time().0;
                let sc = b.scheduler_mut(s);
                sc.wave = index;
                sc.skipping = false;
                sc.snapshot.wave_start = now;
                b.merge_reservations(s);
                b.mode.clone().on_wave_will_start(b, &w);
                let delay = b.wave_mut(&w).pre_delay;
                b.emit(BattleEvent::WaveWillStart, None, Arg::Delay(delay));
                next = Next::Fragment;
                Step::Child(handler.before(b, s, &w))
            }
            Next::Fragment => {
                if i < b.wave_data(&w).fragments.len() && !handler.skipping(b, s) {
                    let f = i;
                    i += 1;
                    b.record(Event::Fragment {
                        completed: b.scheduler(s).completed_waves as i32,
                        index: f as i32,
                    });
                    return Step::Child(queue::fragment(s, w.clone(), f));
                }
                next = Next::Release;
                let waiting = move |b: &mut B| {
                    let busy = !b.scheduler(s).wave_enemies.is_empty();
                    b.mode.clone().wave_not_finished(b, busy).unwrap_or(busy)
                };
                let limit = b.wave_data(&w).max_time_waiting_for_next_wave;
                Step::Child(if successor && limit >= -1e-5 {
                    waited = 3;
                    wait_while_for_fixed_seconds(waiting, limit)
                } else {
                    waited = 4;
                    wait_while_fixed(waiting)
                })
            }
            Next::Release => {
                b.record_wave(s, waited);
                let sc = b.scheduler_mut(s);
                sc.wave_enemies.clear();
                sc.post_delay = true;
                b.mode.clone().on_wave_will_finish(b, &w);
                b.emit(
                    BattleEvent::WaveWillFinish,
                    None,
                    Arg::Delay(b.wave_data(&w).post_delay),
                );
                next = Next::Done;
                Step::Child(handler.after(b, s, &w))
            }
            Next::Done => {
                let sc = b.scheduler_mut(s);
                sc.post_delay = false;
                sc.completed_waves += 1;
                Step::Done
            }
        }
    })
}
