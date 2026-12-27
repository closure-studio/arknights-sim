//! Battle-side effects of playback. The ordinary playback clock is external: a signal
//! never acquires an invented completion time from its action's preDelay or interval.
use super::{
    BattleController as B,
    deploy::Direct,
    scheduler::{ActionRef, Done, summon::Npc},
};
use crate::engine::{CostLockReason, Fp, InstanceId as Id, ObjectPtr};
use crate::entity::BattleSide;
use crate::stage::{
    GridPosition as Grid,
    map::MotionMode,
    route::RouteData,
    story::{Command, Opera, OperaOp},
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

#[derive(Clone, Default)]
pub(super) struct Playback {
    normal: VecDeque<Arc<str>>,
    sources: Vec<(Arc<str>, ObjectPtr)>,
    active: Option<Arc<str>>,
    interval: Fp,
    story: Option<(ActionRef, Option<Done>)>,
    targets: Vec<ObjectPtr>,
    aliases: BTreeMap<String, ObjectPtr>,
    pauses: BTreeSet<String>,
    disabled: i32,
    locked: bool,
    param: Option<ActionRef>,
    cursor: usize,
    origin: u32,
}
impl B {
    pub(super) fn init_dialog(&mut self) {
        self.dialog.disabled = self.stage().rules.disable;
    }
    pub(crate) fn dialog_playing(&self) -> bool {
        self.dialog.active.is_some() && self.dialog.story.is_none()
    }
    pub(crate) fn presentation_paused(&self) -> bool {
        !self.dialog.pauses.is_empty()
    }
    pub(crate) fn queue_dialog(&mut self, signal: Arc<str>, source: Option<ObjectPtr>, delay: f32) {
        if let Some(ptr) = source {
            self.dialog.sources.push((signal, ptr));
        } else if delay > 0. {
            self.invoke_async_fixed_seconds(
                None,
                move |b| b.dialog.normal.push_back(signal),
                delay,
            );
        } else {
            self.dialog.normal.push_back(signal);
        }
    }
    pub(crate) fn wave_dialog(&self, before: bool) -> Option<Arc<str>> {
        if self.is_replay() {
            return None;
        }
        self.stage()
            .rules
            .config
            .text(if before {
                "dialog_before_battle"
            } else {
                "dialog_after_battle"
            })
            .filter(|k| !k.is_empty())
            .map(Arc::from)
    }
    pub(crate) fn start_dialog(&mut self, key: Arc<str>) -> bool {
        if !self.stage().presentation.contains_key(key.as_ref()) {
            return false;
        }
        self.dialog.active = Some(key);
        self.dialog.origin = self.fixed_frame_cnt();
        self.dialog.cursor = 0;
        self.lock_cost_increasement(true, CostLockReason::DialogShow);
        self.drive_presentation();
        true
    }
    pub(crate) fn start_story(&mut self, a: &ActionRef, done: Option<Done>) -> bool {
        if self.dialog.active.is_some() {
            return false;
        }
        let Some(key) = self.action_data(a).key.clone() else {
            return false;
        };
        if self
            .stage()
            .stories
            .get(key.as_ref())
            .is_some_and(|s| !s.allows(&self.stage().story_state))
        {
            return false;
        }
        if !self.stage().presentation.contains_key(key.as_ref()) {
            return false;
        }
        self.dialog.story = Some((a.clone(), done));
        self.dialog.active = Some(key);
        self.dialog.origin = self.fixed_frame_cnt();
        self.dialog.cursor = 0;
        self.drive_presentation();
        true
    }
    fn stop_dialog(&mut self) {
        self.dialog.active = None;
        for p in std::mem::take(&mut self.dialog.targets) {
            if let Some(id) = p.lock(self).filter(|&id| self.is_enemy(id)) {
                self.enemy_mut(id).dialog = false;
            }
        }
        self.dialog.aliases.clear();
        if let Some((a, done)) = self.dialog.story.take() {
            self.dialog.pauses.remove("AVG");
            self.vase_command(Some(false), Some(false));
            if let Some(f) = done {
                f(self, a)
            }
        } else {
            self.dialog.pauses.remove("DIALOG_STATE");
            self.lock_cost_increasement(false, CostLockReason::DialogShow);
        }
    }
    fn drive_presentation(&mut self) {
        while let Some(key) = self.dialog.active.clone() {
            let Some((when, cmd)) = self
                .stage()
                .presentation
                .get(key.as_ref())
                .and_then(|v| v.get(self.dialog.cursor))
                .cloned()
            else {
                break;
            };
            if self.fixed_frame_cnt().wrapping_sub(self.dialog.origin) < when {
                break;
            }
            self.dialog.cursor += 1;
            self.play_command(&cmd);
        }
    }
    pub(in crate::engine) fn tick_dialog(&mut self, dt: Fp) {
        if self.game().is_none() || self.game().unwrap().result().is_some() {
            return;
        }
        self.drive_presentation();
        if self.dialog.interval > Fp::from(0) {
            self.dialog.interval = self.dialog.interval - dt;
        }
        if self.dialog.active.is_none() && self.dialog.interval <= Fp::from(0) {
            let selected = self
                .dialog
                .sources
                .iter()
                .position(|(_, p)| p.lock(self).is_some_and(|id| self.alive(id)));
            let signal = selected
                .map(|i| self.dialog.sources.remove(i).0)
                .or_else(|| self.dialog.normal.pop_front());
            if signal.is_some_and(|s| self.start_dialog(s)) {
                self.dialog.interval = Fp::from(1);
            }
        }
        for i in (0..self.dialog.sources.len()).rev() {
            if !self.dialog.sources[i]
                .1
                .lock(self)
                .is_some_and(|id| self.alive(id))
            {
                self.dialog.sources.remove(i);
            }
        }
    }
    fn mark_dialog(&mut self, id: Id, alias: Option<&str>) {
        let ptr = ObjectPtr::new(self, id);
        if self.is_enemy(id) {
            self.enemy_mut(id).dialog = true;
        }
        self.dialog.targets.push(ptr);
        if let Some(alias) = alias.filter(|s| !s.is_empty()) {
            self.dialog.aliases.insert(alias.into(), ptr);
        }
    }
    fn pause_for(&mut self, reason: &str, on: bool) {
        if on {
            self.dialog.pauses.insert(reason.into());
        } else {
            self.dialog.pauses.remove(reason);
        }
    }
    fn play_command(&mut self, cmd: &Command) {
        let side = self.game().unwrap().players.current;
        match cmd {
            Command::End => self.stop_dialog(),
            Command::Pause(on) => self.pause_for(
                if self.dialog.story.is_some() {
                    "AVG"
                } else {
                    "DIALOG_STATE"
                },
                *on,
            ),
            Command::Vase(click, count) => self.vase_command(*click, *count),
            Command::Lock(mask, on) => {
                if *on {
                    self.dialog.disabled |= mask
                } else {
                    self.dialog.disabled &= !mask
                }
            }
            Command::Cost(n) => {
                if self.game().unwrap().player(side).cost < *n {
                    self.set_side_cost(side, *n);
                }
            }
            Command::Sp(key, n) => {
                if let Some(id) = self
                    .character_by_key(key)
                    .filter(|&id| n.above(self.unit(id).sp.value()))
                {
                    self.set_sp(id, *n);
                }
            }
            Command::Withdraw(key) => {
                if let Some(id) = self.character_by_key(key) {
                    self.withdraw(id, false, false, false);
                }
            }
            Command::Trap(key, at, dir, token, skill) => {
                let data = self.game().unwrap().run.squad.iter().position(|c| {
                    c.npc
                        && c.member.character == *key
                        && c.is_token() == *token
                        && c.member.skill == *skill
                });
                if let Some(id) = self.bottom(*at) {
                    self.withdraw(id, false, true, true);
                }
                if let Some(id) = data.and_then(|index| {
                    self.create_runtime_instance(index, *at, *dir, side, Direct::default())
                }) {
                    self.mark_dialog(id, None);
                }
            }
            Command::Enemy(key, alias, start, end) => {
                let p = Npc {
                    alias: alias.as_deref(),
                    start: *start,
                    end: *end,
                    mode: MotionMode::Walk,
                    harmless: true,
                    always_killed: false,
                    random_offset: false,
                };
                let entry = self.game().unwrap().run.npcs.get(key).cloned();
                let sid = self.current_sid();
                if let Some(id) = self.spawn_npc(sid, key, p, |_, _| entry) {
                    self.mark_dialog(id, alias.as_deref());
                }
            }
            Command::Move(alias, to) => {
                if let Some((id, at)) = self
                    .dialog
                    .aliases
                    .get(alias)
                    .and_then(|p| p.lock(self))
                    .and_then(|id| Some((id, self.enemy(id).registered?)))
                {
                    let n = self.next_serial(self.current_sid());
                    let route = self.runtime_route(n, RouteData::new(MotionMode::Walk, at, *to));
                    self.reassign_route(id, route, 0);
                }
            }
            Command::Position(alias, to) => {
                if let Some(id) = self.dialog.aliases.get(alias).and_then(|p| p.lock(self)) {
                    self.set_position(id, to.center());
                }
            }
            Command::Animation(alias, key, speed, direction) => {
                if let Some(id) = self.dialog.aliases.get(alias).and_then(|p| p.lock(self)) {
                    let bundle = crate::engine::event_pool::AnimBundle {
                        key: key.as_str().into(),
                        speed: *speed,
                        direction: *direction,
                    };
                    self.emit(
                        crate::engine::UnitEvent::DialogAnim,
                        id,
                        crate::engine::Arg::Bundle(Arc::new(bundle)),
                    );
                }
            }
        }
    }
    pub(crate) fn play_opera(&mut self, a: &ActionRef) {
        if self.dialog.locked || self.stage().operas.is_empty() {
            return;
        }
        self.dialog.param = Some(a.clone());
        let Some(key) = self.action_data(a).key.as_deref() else {
            return;
        };
        let Some(Opera {
            nodes, duration, ..
        }) = self
            .stage()
            .operas
            .iter()
            .find(|row| row.key == key)
            .cloned()
        else {
            return;
        };
        for (delay, node) in nodes {
            self.invoke_async_fixed_seconds(None, move |b| b.opera_node(&node), delay);
        }
        self.dialog.locked = true;
        self.invoke_async_fixed_seconds(None, |b| b.dialog.locked = false, duration);
    }
    fn opera_node(&mut self, op: &OperaOp) {
        match op {
            // 2C4748C / 2C47AA4: include dying units. No caster and no ability.
            OperaOp::Buff(target, buff) => {
                use crate::stage::story::OperaTarget;
                let targets = self.tables().all().to_vec();
                for id in targets {
                    if !self.alive_or_dying(id) {
                        continue;
                    }
                    let matches = match target {
                        OperaTarget::Key(key) => self.unit_key(id) == key,
                        OperaTarget::Area(min, max) => {
                            let g = self.grid(id);
                            (min.row..=max.row).contains(&g.row)
                                && (min.col..=max.col).contains(&g.col)
                        }
                    };
                    if matches {
                        self.new_buff(id, None, buff, None);
                    }
                }
            }
            OperaOp::Spawn(on) => self.scheduler_mut(self.current_sid()).allow_summon = *on,
            OperaOp::Pause(key, on) => self.pause_for(key, *on),
            OperaOp::Trigger(key) => {
                let signal = self
                    .dialog
                    .param
                    .as_ref()
                    .and_then(|a| self.action_data(a).key.clone())
                    .unwrap_or_default();
                self.trigger_env(key, &signal, None);
            }
            OperaOp::Tile(min, max, build) => {
                for row in min.row.max(0)..=max.row.min(self.stage().map.height as i32 - 1) {
                    for col in min.col.max(0)..=max.col.min(self.stage().map.width as i32 - 1) {
                        let g = Grid { row, col };
                        if let Some(v) = build {
                            let mut t = self.tile(g).clone();
                            t.buildable = *v;
                            self.try_tile(g, t, true);
                        } else {
                            self.restore_tile(g);
                        }
                    }
                }
            }
            OperaOp::Kill(side, mask, end) => {
                let targets = self.tables().of_side(*side).to_vec();
                for id in targets {
                    if self.is_enemy(id)
                        && self.alive(id)
                        && mask.is_none_or(|m| m & (1 << self.enemy(id).level_type) != 0)
                    {
                        self.suicide(id, true, true);
                    }
                }
                if *side == BattleSide::Enemy && *end {
                    self.scheduler_mut(self.current_sid())
                        .finish_current_wave(false);
                }
            }
            OperaOp::Withdraw(kinds, force, ratio) => {
                use crate::entity::card::{CardBuff, Lifetime};
                let targets = self.tables().all().to_vec();
                for id in targets.into_iter().rev() {
                    if !self.is_character(id) {
                        continue;
                    }
                    let kind = match self.profession(id) {
                        256 => 0,
                        128 => 1,
                        _ => 2,
                    };
                    if !kinds[kind] {
                        continue;
                    }
                    if let Some(by) = ratio.filter(|_| kind == 2) {
                        let uid = self.character_data(id).member.card;
                        if let Some(card) = self.find_card(crate::engine::PlayerSide::Default, uid)
                        {
                            let mut board = crate::engine::Blackboard::default();
                            board.put("respawn_time", crate::engine::BlackboardValue::Number(by));
                            self.add_card_buff(
                                card,
                                CardBuff {
                                    board,
                                    ratio: true,
                                    advance: 0,
                                    stack_key: String::new(),
                                    key: String::new(),
                                    checker: None,
                                    owner: ObjectPtr::NULL,
                                    uid: None,
                                    source: None,
                                    life: Lifetime::Next,
                                },
                            );
                        }
                    }
                    self.withdraw(id, false, *force, false);
                }
            }
        }
    }
}
