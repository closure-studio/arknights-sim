//! 2811598: a tick and its release pass use the same snapshot of live handles.
#[cfg(test)]
mod tests;
use super::BattleController as B;
use crate::engine::{BattleEvent, Blackboard, BoardRef, Fp, InstanceId, Listener, ObjectPtr};
use crate::entity::States;
use crate::parts::env::Env;
use crate::stage::{GridPosition as Grid, effects::Effects, story::Command};
use std::{
    collections::{BTreeMap, BTreeSet},
    panic::{RefUnwindSafe, UnwindSafe},
    sync::Arc,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Part {
    pub uid: u32,
    pub index: usize,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Change<'a> {
    pub name: &'a str,
    pub target: Option<InstanceId>,
    pub source: Option<InstanceId>,
    pub tile: Option<Grid>,
    pub value: Option<i32>,
    pub dummy: bool,
}
pub(crate) trait Component: Send + Sync + UnwindSafe + RefUnwindSafe {
    fn init(&self, _: &mut B, _: Part) {}
    fn post_init(&self, _: &mut B, _: Part) {}
    fn tick(&self, _: &mut B, _: Part, _: Fp) {}
    fn destroy(&self, _: &mut B, _: Part) {}
}
enum Pass {
    Init,
    Post,
    Tick(Fp),
    Destroy,
}
impl Pass {
    fn run(&self, p: &(impl Component + ?Sized), b: &mut B, me: Part) {
        match self {
            Self::Init => p.init(b, me),
            Self::Post => p.post_init(b, me),
            Self::Tick(dt) => p.tick(b, me, *dt),
            Self::Destroy => p.destroy(b, me),
        }
    }
}
pub(crate) trait Manager: Component {
    fn route(&self, _: &B, _: Part) -> Option<crate::stage::route::RouteRef> {
        None
    }
    fn firework_level(&self, _: &B, _: Part) -> Option<i32> {
        None
    }
    fn unsupported_enemy(&self) -> Option<&str> {
        None
    }
    fn trigger(
        &self,
        _: &mut B,
        _: Part,
        _: Option<&str>,
        _: Option<InstanceId>,
        _: Option<&BoardRef>,
    ) {
    }
    fn tutorial(&self, _: &mut B, _: Part, _: Option<&Command>) {}
    fn mark(&self, _: &mut B, _: Part, _: Grid, _: i32, _: Fp) {}
}
pub(crate) trait Executor: Component {
    fn changed(&self, b: &mut B, me: Part, event: Change<'_>);
}
#[derive(Default, Clone)]
pub(super) struct Environments {
    slots: Vec<Option<System>>,
    free: Vec<usize>,
    next: u32,
    pub(super) marks: BTreeMap<(i32, i32), i32>,
    pub(super) circuits: [Vec<(ObjectPtr, i32)>; 2],
    pub(super) roots: Vec<(Grid, u8)>,
    pub(super) live: BTreeSet<(i32, i32)>,
}
#[derive(Clone)]
pub(crate) struct System {
    pub uid: u32,
    pub def: Arc<Env>,
    pub board: BoardRef,
    state: Vec<States>,
    listeners: Vec<(BattleEvent, Listener)>,
}
impl System {
    pub(crate) fn query<T>(
        &self,
        mut ask: impl FnMut(&dyn Manager, Part) -> Option<T>,
    ) -> Option<T> {
        self.def.managers.iter().enumerate().find_map(|(index, m)| {
            ask(
                m.as_ref(),
                Part {
                    uid: self.uid,
                    index,
                },
            )
        })
    }
    pub fn find<T: 'static>(&self) -> Option<&T> {
        self.state.iter().find_map(States::find)
    }
}
impl B {
    #[cfg(test)]
    pub(in crate::engine::battle) fn test_manager(&mut self, key: &str, m: impl Manager + 'static) {
        self.create_env(
            Arc::new(Env {
                key: key.into(),
                side: crate::entity::BattleSide::Neutral,
                defaults: Default::default(),
                input: Default::default(),
                managers: vec![Arc::new(m)],
                executors: vec![],
                release: None,
            }),
            None,
        );
    }
    pub(crate) fn global_board(&mut self, channel: usize) -> BoardRef {
        self.global_boards[channel]
            .get_or_insert_with(|| self.boards.insert(Blackboard::default()))
            .clone()
    }
    pub(crate) fn set_map_tag(&mut self, key: &str, set: bool) {
        let h = self.global_board(2);
        let n = self
            .board(Some(&h))
            .int(key)
            .unwrap_or_default()
            .wrapping_add(if set { 1 } else { -1 });
        self.write(
            Some(&h),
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
    pub(crate) fn env(&self, key: &str) -> Option<&System> {
        self.environments
            .slots
            .iter()
            .flatten()
            .find(|e| e.def.key == key)
    }
    pub(crate) fn environment(&self, uid: u32) -> Option<&System> {
        self.environments
            .slots
            .iter()
            .flatten()
            .find(|e| e.uid == uid)
    }
    fn env_mut(&mut self, uid: u32) -> Option<&mut System> {
        self.environments
            .slots
            .iter_mut()
            .flatten()
            .find(|e| e.uid == uid)
    }
    pub(crate) fn env_state(&mut self, me: Part) -> &mut States {
        &mut self.env_mut(me.uid).unwrap().state[me.index]
    }
    pub(crate) fn manager_state<T: 'static>(&mut self, key: &str) -> Option<&mut T> {
        let uid = self.env(key)?.uid;
        self.env_mut(uid)?
            .state
            .iter_mut()
            .find_map(States::find_mut)
    }
    pub(crate) fn env_board(&self, key: &str) -> Option<&BoardRef> {
        self.env(key).map(|s| &s.board)
    }
    pub(crate) fn env_listen(&mut self, uid: u32, event: BattleEvent, cb: Listener) {
        self.events.listen(event, false, &cb);
        self.env_mut(uid).unwrap().listeners.push((event, cb));
    }
    fn snapshot_env(&self) -> Vec<(u32, Arc<Env>)> {
        self.environments
            .slots
            .iter()
            .flatten()
            .map(|s| (s.uid, s.def.clone()))
            .collect()
    }
    fn env_pass(&mut self, uid: u32, def: &Env, pass: Pass) {
        let n = def.managers.len();
        let managers_first = matches!(pass, Pass::Tick(_));
        for managers in [managers_first, !managers_first] {
            if managers {
                for (index, p) in def.managers.iter().enumerate() {
                    if self.environment(uid).is_none() {
                        return;
                    }
                    pass.run(p.as_ref(), self, Part { uid, index });
                }
            } else {
                for (i, (_, p)) in def.executors.iter().enumerate() {
                    if self.environment(uid).is_none() {
                        return;
                    }
                    pass.run(p.as_ref(), self, Part { uid, index: n + i });
                }
            }
        }
    }
    pub(super) fn load_environment(&mut self, effects: &Effects) {
        for def in &effects.env {
            self.create_env(def.clone(), None);
        }
    }
    pub(super) fn post_init_environments(&mut self) {
        for (uid, def) in self.snapshot_env() {
            self.env_pass(uid, &def, Pass::Post);
        }
    }
    pub(crate) fn ensure_environment(&mut self, key: &str) {
        self.ensure_environment_with(key, None);
    }
    pub(crate) fn ensure_environment_with(&mut self, key: &str, input: Option<&BoardRef>) {
        if self.env(key).is_some() {
            return;
        }
        if let Some(def) = self.stage().effects.on_demand.get(key).cloned() {
            let board = input.map(|v| self.boards.get(v).clone());
            let uid = self.create_env(def.clone(), board.as_ref());
            self.env_pass(uid, &def, Pass::Post);
        }
    }
    pub(crate) fn create_env(&mut self, def: Arc<Env>, input: Option<&Blackboard>) -> u32 {
        let mut values = def.defaults.clone();
        values.assign(input.unwrap_or(&def.input));
        if let Some(extra) = self.mode.fetch_env_system_meta_data(self, &def.key) {
            values.assign(&extra);
        }
        let board = self.boards.insert(values);
        let duplicate = self.env(&def.key).is_some();
        let all = &mut self.environments;
        all.next = all.next.wrapping_add(1);
        let uid = all.next;
        let system = Some(System {
            uid,
            board,
            state: vec![States::default(); def.managers.len() + def.executors.len()],
            def: def.clone(),
            listeners: vec![],
        });
        if let Some(i) = all.free.pop() {
            all.slots[i] = system;
        } else {
            all.slots.push(system);
        }
        self.env_pass(uid, &def, Pass::Init);
        assert!(
            !duplicate,
            "duplicate environment key after Init: {}",
            def.key
        );
        uid
    }
    pub(crate) fn remove_env(&mut self, key: &str) {
        let Some(s) = self.env(key) else { return };
        let (uid, def) = (s.uid, s.def.clone());
        self.env_pass(uid, &def, Pass::Destroy);
        let env = &mut self.environments;
        if let Some(i) = env
            .slots
            .iter()
            .position(|e| e.as_ref().is_some_and(|s| s.uid == uid))
        {
            let s = env.slots[i].take().unwrap();
            env.free.push(i);
            for (event, cb) in s.listeners {
                self.events.forget(event, &cb);
            }
        }
    }
    pub(crate) fn change_env(&mut self, uid: u32, event: Change<'_>) {
        let Some(s) = self.environment(uid) else {
            return;
        };
        let def = s.def.clone();
        for (i, (allow, p)) in def.executors.iter().enumerate() {
            if self.environment(uid).is_none() {
                return;
            }
            if event
                .target
                .is_some_and(|id| self.any_unit(id).is_none() || !*allow && !self.alive(id))
            {
                continue;
            }
            p.changed(
                self,
                Part {
                    uid,
                    index: def.managers.len() + i,
                },
                event,
            );
        }
    }
    pub(crate) fn trigger_env(&mut self, key: &str, name: &str, target: Option<InstanceId>) {
        if let Some(s) = self.env(key) {
            self.change_env(
                s.uid,
                Change {
                    name,
                    target,
                    ..Default::default()
                },
            );
        }
    }
    pub(crate) fn trigger_unit_env(
        &mut self,
        key: &str,
        name: Option<&str>,
        id: InstanceId,
        board: Option<&BoardRef>,
    ) {
        let Some(s) = self.env(key) else { return };
        let (uid, def) = (s.uid, s.def.clone());
        for (index, m) in def.managers.iter().enumerate() {
            if self.environment(uid).is_none() {
                return;
            }
            m.trigger(self, Part { uid, index }, name, Some(id), board);
        }
    }
    pub(super) fn tutorial(&mut self, cmd: Option<&Command>) {
        for (uid, def) in self.snapshot_env() {
            for (index, m) in def.managers.iter().enumerate() {
                if self.environment(uid).is_some() {
                    m.tutorial(self, Part { uid, index }, cmd);
                }
            }
        }
    }
    pub(crate) fn mark_environment_tile(&mut self, key: &str, g: Grid, value: i32, time: Fp) {
        if let Some(s) = self.env(key) {
            let (uid, def) = (s.uid, s.def.clone());
            for (index, m) in def.managers.iter().enumerate() {
                m.mark(self, Part { uid, index }, g, value, time);
            }
        }
    }
    pub(in crate::engine) fn tick_environment(&mut self, dt: Fp) {
        let snapshot = self.snapshot_env();
        for (uid, def) in &snapshot {
            self.env_pass(*uid, def, Pass::Tick(dt));
        }
        for (uid, def) in snapshot.into_iter().rev() {
            if self
                .environment(uid)
                .is_some_and(|s| def.release.is_some_and(|release| release(self, &s.board)))
            {
                self.remove_env(&def.key);
            }
        }
    }
}
