use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, OnceLock};

use crate::entity::{BattleSide, Kept};
use crate::math::Vec2;
use crate::nodes::NodeLog;
use crate::read::LoadError;
use crate::stage::{Run, Stage};
use crate::trace::{Event, Record};

use super::DefaultGameMode;
use super::context::{Call, Context, Layer};
use super::coroutine::CoroutineSimulator;
use super::event::FixedEvents;
use super::heap::Heap;
use super::object::ObjectManager;
use super::random::{PrdCounter, PrdKey};
use super::{
    BattleEvent, BuffEvent, CoroutineHost, EventPool, Fp, GameMode, InstanceId, LegacyRandom,
    Phase, PlayerSide, Tweens,
};

pub(crate) mod ability;
#[cfg(test)]
mod ability_component_tests;
#[cfg(test)]
pub(super) mod ability_tests;
mod action;
#[cfg(test)]
mod attribute_tests;
mod attributes;
mod block;
mod buff;
#[cfg(test)]
mod buff_group_tests;
mod buff_service;
#[cfg(test)]
mod buff_service_tests;
#[cfg(test)]
mod buff_tests;
#[cfg(test)]
mod buff_time_tests;
#[cfg(test)]
mod cast_tests;
mod circuit;
mod class;
mod collision;
mod control;
mod cursor;
mod deploy;
mod device;
mod dialog;
mod displace;
mod element;
#[cfg(test)]
mod element_tests;
mod enemy_skill;
#[cfg(test)]
mod enemy_tests;
pub(crate) mod env;
#[cfg(test)]
mod event_tests;
mod facing;
pub(crate) mod finish;
#[cfg(test)]
mod flag_tests;
mod frame_end;
#[cfg(test)]
mod frame_end_tests;
#[cfg(test)]
mod frame_tests;
pub(crate) mod global;
mod global_modifier;
#[cfg(test)]
mod global_modifier_tests;
#[cfg(test)]
mod heal_tests;
mod lifecycle;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod live_tests;
mod modifier;
#[cfg(test)]
mod modifier_tests;
mod mount;
mod movement;
#[cfg(test)]
mod node_tests;
#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod options_tests;
#[cfg(test)]
mod parallel_tests;
mod player;
mod script;
mod terrain;
pub(crate) use deck::CardRef;
pub(crate) use deploy::{Direct, Spawn, SpawnResult};
mod deck;
#[cfg(test)]
mod deck_tests;
mod operation;
mod places;
pub(crate) mod projectile;
#[cfg(test)]
mod projectile_ledger_tests;
#[cfg(test)]
mod projectile_repair_tests;
#[cfg(test)]
mod projectile_rule_tests;
#[cfg(test)]
mod projectile_tests;
#[cfg(test)]
mod projectile_user_tests;
mod push;
#[cfg(test)]
mod push_tests;
mod reborn;
#[cfg(test)]
mod reborn_tests;
#[cfg(test)]
mod recovery_tests;
pub(crate) mod scheduler;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod sequence_tests;
#[cfg(test)]
mod side_tests;
mod skill;
#[cfg(test)]
mod skill_component_tests;
#[cfg(test)]
mod skill_tests;
#[cfg(test)]
mod sp_component_tests;
#[cfg(test)]
mod sp_tests;
mod state;
#[cfg(test)]
mod state_tests;
mod talent;
#[cfg(test)]
mod talent_component_tests;
#[cfg(test)]
pub(super) mod talent_tests;
mod target;
#[cfg(test)]
mod target_tests;
#[cfg(test)]
mod trait_tests;
#[cfg(test)]
mod turn_tests;
pub use buff::{BuffError, BuffId};
pub(crate) use buff_service::By;
pub(crate) use class::UnitClass;
pub use displace::BlinkTime;
pub(crate) use lifecycle::Reason;
pub(crate) use modifier::HpSwitches;
pub use movement::Remote;
pub(crate) use push::Forces;
pub(crate) use target::{
    Ask, Checks, Given, HitRangeProvider, MOST, OnTiles, OptionsData, Range, RangeClass, RangeData,
    RangeOptions, RangeRef, RangeRow, RangeTable, Reference, Search, Selector, SelectorClass,
    SelectorData, SelectorRef, Shape, Sort, TargetOptions, TileFilter, Trigger, TriggerClass,
    TriggerData, TriggerRef, Validator, ValidatorClass, Weights, turned_up,
};

// GlobalConsts.FIXED_DELTA_TIME_FP comes from Time.fixedDeltaTime (2.8.01 RVA 0x99DD50C–0x99DD53C). Runtime value verified on 2.8.01 in docs/CLOCK.md.
pub(crate) const FIXED_DELTA_TIME_FP: Fp = Fp::from_float(f32::from_bits(0x3D08_8880));
/// GlobalConsts.HALF_FIXED_DELTA_TIME (0x99DD3A8–0x99DD3CC), which no game mode changes.
const HALF_FIXED_DELTA_TIME_FP: Fp = Fp::from_raw(FIXED_DELTA_TIME_FP.raw_value() / 2);

/// BattleController.get_userFixedPlayTime (RVA 0x26C88F8): the battle time without what the game mode
/// ignored. It is not comparable with the battle time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UserTime(pub Fp);

/// CostLockReason (cs 269688). The lock takes the values themselves as bits, so [`Self::SandboxV3WaitBase`]
/// has those of both before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostLockReason {
    DialogShow = 1,
    AutochessRest = 2,
    SandboxV3WaitBase = 3,
    VaseMode = 4,
}

/// GameResult (cs 269757) but for NOT_YET, which an `Option` tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameResult {
    Win = 1,
    Lose = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerCounts {
    pub wave_enemies: usize,
    pub final_enemies: usize,
    pub blocking: i32,
    pub spawned_enemies_cnt: u32,
    pub spawned_waves_cnt: u32,
    pub finished_enemies_cnt: u32,
    pub killed: i32,
    pub valid_missed: i32,
}

/// The first mode a battle tried to enter but could not execute.
#[derive(Clone, Debug)]
pub struct ModeError {
    pub frame: u32,
    pub unit: String,
    pub uid: u32,
    pub mode: usize,
    cause: crate::entity::Refusal,
}

impl ModeError {
    pub fn reason(&self) -> &LoadError {
        &self.cause.0
    }
}

impl std::fmt::Display for ModeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "F{} {} uid {} mode {} refused: {}",
            self.frame,
            self.unit,
            self.uid,
            self.mode,
            self.reason()
        )
    }
}

impl std::error::Error for ModeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.reason())
    }
}

/// The first unsupported action actually reached by this battle.
#[derive(Clone, Debug)]
pub enum BattleError {
    Mode(ModeError),
    Effect {
        frame: u32,
        key: String,
    },
    ElementBreak {
        frame: u32,
        key: String,
    },
    Mount {
        frame: u32,
        unit: String,
        uid: u32,
        mount: String,
        clip: Arc<str>,
    },
    Enumeration {
        frame: u32,
        site: &'static str,
        uid: u32,
    },
}

impl std::fmt::Display for BattleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mode(error) => error.fmt(f),
            Self::Effect { frame, key } => {
                write!(f, "F{frame} effect_index.json: unindexed effect {key}")
            }
            Self::Mount {
                frame,
                unit,
                uid,
                mount,
                clip,
            } => write!(
                f,
                "F{frame} {unit} uid {uid} MeshAnimator: cannot sample {mount} after {clip}"
            ),
            Self::Enumeration { frame, site, uid } => write!(
                f,
                "F{frame} {site} uid {uid}: dictionary changed during enumeration"
            ),
            Self::ElementBreak { frame, key } => {
                write!(
                    f,
                    "F{frame} ep_breakbuff_table.json: unloaded break buff {key}"
                )
            }
        }
    }
}

impl std::error::Error for BattleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Mode(error) => Some(error),
            Self::Effect { .. }
            | Self::ElementBreak { .. }
            | Self::Enumeration { .. }
            | Self::Mount { .. } => None,
        }
    }
}

#[derive(Clone)]
pub struct Game {
    pub(crate) run: Arc<Run>,
    /// That of the run, with what the battle has changed in it.
    stage: Stage,
    players: player::Players,
    attack_ranges: Vec<target::AttackTiles>,
    operations: operation::Operations,
    pub(crate) inputs: Arc<crate::parts::mode::Inputs>,
    pub(crate) node_values: Vec<(Arc<dyn super::action::ActionNode>, Fp)>,
    slots: std::collections::BTreeMap<(i32, i32), Vec<super::ObjectPtr>>,
    sp_groups: Vec<Vec<super::ObjectPtr>>,
    character_pool: std::collections::BTreeMap<String, Vec<(InstanceId, Kept)>>,
    /// BattleCostManager.m_costLockReason, one for all players.
    cost_lock: i32,
    /// ReplayController.Options.retryFailedLogs.
    retry_failed_logs: bool,
    result: Option<GameResult>,
    error: OnceLock<BattleError>,
    settlement: finish::Settlement,
    map_random: LegacyRandom,
    on_tiles: OnTiles,
    /// By the key of its prefab, the pooled objects of enemies. The last one to come is the first to go
    /// (49FD008, 49FC54C).
    pooled: BTreeMap<Arc<str>, Vec<Kept>>,
    driver: scheduler::Driver,
    // Recycle waits outlive the scheduler host stopped by finish_game.
    pool_host: CoroutineHost,
}

impl Game {
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    /// Raw settlement, even for an unsupported battle. Use [`Self::checked_result`] to validate a run.
    pub fn result(&self) -> Option<GameResult> {
        self.result
    }

    /// Check after starting and after each tick. A refused action invalidates even a later win or loss.
    pub fn checked_result(&self) -> Result<Option<GameResult>, BattleError> {
        match self.error.get() {
            Some(error) => Err(error.clone()),
            None => Ok(self.result),
        }
    }

    /// The side and the place of the unit that `object` was last, while it waits in its pool.
    fn last_state(&self, object: u32) -> Option<(BattleSide, Vec2)> {
        let characters = self.character_pool.values().flatten().map(|(_, kept)| kept);
        let mut pooled = self.pooled.values().flatten().chain(characters);
        pooled.find(|kept| kept.object == object)?.last
    }
}

/// BattleController owns the simulation state for one battle and advances it in OnTick (RVA 0x26D921C).
#[derive(Clone)]
pub struct BattleController {
    pub(crate) mode: Arc<dyn GameMode>,
    pub(crate) mode_state: crate::entity::States,
    seed: i32,
    terrain: terrain::Tiles,
    globals: global::Globals,
    environments: env::Environments,
    scripts: script::Scripts,
    dialog: dialog::Playback,
    global_boards: [Option<super::BoardRef>; 7],
    remote: Remote,
    game: Option<Game>,
    records: Option<Vec<Record>>,
    pub(super) nodes: Option<NodeLog>,
    phase: Option<Phase>,
    fixed_frame_cnt: u32,
    fixed_play_time: Fp,
    fixed_play_time_float: f32,
    ignored_play_time: Fp,
    delta_play_time_fp: Fp,
    /// BattleController.s_buildCountInOneFrame.
    build_count: i32,
    random_imp: LegacyRandom,
    random_trivial: LegacyRandom,
    prd_counter: PrdCounter,
    pub(super) object_manager: ObjectManager,
    pub(super) coroutine_simulator: CoroutineSimulator,
    pub(super) tweens: Tweens,
    pub(super) fixed_events: FixedEvents,
    pub(super) inactive_players: HashSet<PlayerSide>,
    /// The UID of the last buff, as Buff.OnAllocate 27440F4 counts them.
    buff_counter: u32,
    /// The buffs that have had their finish, each with the frame of it, until they are recycled.
    finished_buffs: Vec<(u32, BuffId)>,
    /// The buffs that a unit still had at its recycle, which ends none of them (ClearOnRecycle 275A1D4), by
    /// UID: that of their unit, and those derived from each.
    pub(super) stranded_buffs: BTreeMap<u32, (u32, Vec<BuffId>)>,
    pub(super) context: Call<Context>,
    /// BattleController.eventPool.
    pub(crate) events: EventPool<BattleEvent>,
    abilities: Heap<crate::entity::Ability>,
    /// The last of GenNextUniqueId 26897AC, which abilities and the parts of projectiles count together.
    unique_ids: u32,
    pub(crate) hit_states: Heap<ability::HitState>,
    pub(super) places: places::Places,
    contacts: Vec<crate::entity::Contacts>,
    /// The blackboards at run time, which more than one owner can share.
    pub(crate) boards: Heap<super::Blackboard>,
    pub(crate) extra_data: Heap<Box<dyn crate::entity::PartState>>,
    /// More than one selector or aura can share a range.
    ranges: Heap<Range>,
    selectors: Heap<Selector>,
    triggers: Heap<Trigger>,
}

impl BattleController {
    /// BattleController.ResetAll (0x26D0B68), RestoreDeltaTimeScale (0x26E4560) and ResetSeed(int) (0x26D8468).
    pub fn new(random_seed: i32) -> Self {
        Self::with_global_counter(random_seed, 0)
    }

    /// BObject.OnAllocate (RVA 0x273C1C8) continues from the last assigned UID.
    pub fn with_global_counter(random_seed: i32, global_counter: u32) -> Self {
        Self::with_game_mode(Arc::new(DefaultGameMode), random_seed, global_counter)
    }

    /// Creates the battle as `mode` has it.
    pub(crate) fn with_game_mode(
        mode: Arc<dyn GameMode>,
        random_seed: i32,
        global_counter: u32,
    ) -> Self {
        let random_imp = LegacyRandom::new(random_seed);
        Self {
            mode,
            seed: random_seed,
            mode_state: Default::default(),
            terrain: Default::default(),
            globals: Default::default(),
            environments: Default::default(),
            scripts: Default::default(),
            dialog: Default::default(),
            global_boards: Default::default(),
            remote: Remote::default(),
            game: None,
            records: None,
            nodes: None,
            phase: None,
            fixed_frame_cnt: 0,
            fixed_play_time: Fp::from(0),
            fixed_play_time_float: 0.0,
            ignored_play_time: Fp::from(0),
            delta_play_time_fp: FIXED_DELTA_TIME_FP,
            build_count: 0,
            random_imp,
            random_trivial: LegacyRandom::new(random_seed),
            prd_counter: PrdCounter::default(),
            object_manager: ObjectManager::new(global_counter),
            coroutine_simulator: CoroutineSimulator::default(),
            tweens: Tweens::default(),
            fixed_events: FixedEvents::default(),
            inactive_players: HashSet::new(),
            buff_counter: 0,
            finished_buffs: Vec::new(),
            stranded_buffs: BTreeMap::new(),
            context: Call::default(),
            events: EventPool::default(),
            boards: Heap::default(),
            extra_data: Heap::default(),
            abilities: Heap::default(),
            unique_ids: 0,
            hit_states: Heap::default(),
            places: Default::default(),
            contacts: Vec::new(),
            ranges: Heap::default(),
            selectors: Heap::default(),
            triggers: Heap::default(),
        }
    }

    /// What the server has switched on or off, which stays for the whole battle.
    pub fn set_remote(&mut self, remote: Remote) {
        assert!(self.game.is_none(), "set_remote called after start_game");
        self.remote = remote;
    }

    /// Start recording before loading the battle, including card transitions in NONE.
    pub fn record_trace(&mut self) {
        assert!(self.game.is_none(), "record_trace called after start_game");
        self.records = Some(Vec::new());
        self.nodes = Some(NodeLog::default());
        self.random_imp.log = Some(Vec::new());
    }

    pub fn trace(&self) -> Option<&[Record]> {
        self.records.as_deref()
    }

    pub(crate) fn take_trace(&mut self) -> Option<Vec<Record>> {
        self.flush_random();
        self.records.take()
    }

    pub(crate) fn take_nodes(&mut self) -> Option<Vec<String>> {
        self.nodes.take().map(|log| log.rows)
    }

    pub(super) fn set_phase(&mut self, phase: Option<Phase>) {
        self.flush_random();
        self.phase = phase;
    }

    fn flush_random(&mut self) {
        if self.random_imp.log.as_ref().is_none_or(Vec::is_empty) {
            return;
        }
        let live = !self.in_none_state();
        let events = self.random_imp.log.as_mut().unwrap().drain(..);
        if let Some(records) = self.records.as_mut().filter(|_| live) {
            records.extend(events.map(|event| Record {
                frame: self.fixed_frame_cnt,
                phase: self.phase,
                event,
            }));
        }
    }

    pub(crate) fn record(&mut self, event: Event) {
        self.flush_random();
        if self.in_none_state() && !matches!(event, Event::State { .. } | Event::Card { .. }) {
            return;
        }
        if let Some(records) = &mut self.records {
            records.push(Record {
                frame: self.fixed_frame_cnt,
                phase: self.phase,
                event,
            });
        }
    }

    /// Starts with the recorded input policy, independent of the number of logged operations.
    pub fn start_game(&mut self, run: Arc<Run>) {
        let replay = run.stage.rules.replay;
        self.assemble(run, replay, true);
        self.begin_play();
    }

    /// Starts an automatic replay. Without `retry_failed_logs` a failed operation is discarded.
    pub fn start_replay(&mut self, run: Arc<Run>, retry_failed_logs: bool) {
        self.assemble(run, true, retry_failed_logs);
        self.begin_play();
    }

    pub(super) fn reset_streams(&mut self) {
        let mut seed = self.seed;
        self.mode.clone().init(self, &mut seed);
        let log = self.random_imp.log.take();
        self.random_imp = LegacyRandom::new(seed);
        self.random_imp.log = log;
        self.mode
            .on_important_random_reset(seed, &mut self.random_imp);
        self.random_trivial = LegacyRandom::new(seed);
        self.prd_counter = PrdCounter::default();
    }
    fn assemble(&mut self, run: Arc<Run>, replay: bool, retry_failed_logs: bool) {
        assert!(self.game.is_none(), "start_game called twice");
        assert_eq!(self.fixed_frame_cnt, 0, "start_game called after a tick");
        let stage = &run.stage;
        if stage.schedule.mode.kind() != 0 {
            self.mode = stage.schedule.mode.clone();
        }
        let map_random = LegacyRandom::new(stage.random_seed);
        self.places.map(&stage.map);
        self.game = Some(Game {
            map_random,
            on_tiles: OnTiles::default(),
            inputs: run.inputs.clone(),
            pooled: BTreeMap::new(),
            players: player::Players::new(&run),
            attack_ranges: Vec::new(),
            operations: operation::Operations::new(replay),
            node_values: vec![],
            slots: Default::default(),
            sp_groups: Vec::new(),
            character_pool: Default::default(),
            cost_lock: 0,
            retry_failed_logs,
            stage: stage.clone(),
            run: run.clone(),
            result: None,
            error: OnceLock::new(),
            settlement: Default::default(),
            driver: scheduler::Driver::default(),
            pool_host: self.create_coroutine_host(true),
        });
        self.reset_streams();
        let mode = self.mode.clone();
        let game = self.running_game();
        mode.on_map_random_reset(game.stage.random_seed, &mut game.map_random);
        self.reserve_units(mode.hook_max_units());
        stage.rules.randomize_tokens(self);
        self.init_attack_ranges();
        let stage = &self.game.as_ref().unwrap().stage;
        let effects = stage.effects.clone();
        let graphs = stage.scripts.clone();
        for (i, board) in stage.rules.boards.iter().enumerate() {
            if !board.entries().is_empty() {
                self.global_boards[i] = Some(self.boards.insert(board.clone()));
            }
        }
        self.init_cells();
        self.load_environment(&effects);
        self.setup_scripts(&graphs);
        for env in mode.gather_env_systems(self) {
            self.create_env(env, None);
        }
        for g in &effects.globals {
            self.add_global(g.clone(), false);
        }
        for g in mode.gather_global_buffs(self) {
            self.add_global(g, false);
        }
        mode.preprocess_player_data(self);
        self.build_decks();
        self.init_schedulers();
        self.init_modules();
        self.empty_slots();
        self.predefined(None, true);
        self.post_init_environments();
        mode.on_post_init(self);
    }

    fn begin_play(&mut self) {
        // Predefines (26D1C54) can already have been sampled before UI StartGame (3441C70).
        self.sample_automatic_clips();
        self.ready_and_start();
    }

    pub fn game(&self) -> Option<&Game> {
        self.game.as_ref()
    }

    pub(super) fn physics_world(&mut self) -> (&Stage, &mut ObjectManager, &mut places::Places) {
        (
            self.game.as_ref().unwrap().stage(),
            &mut self.object_manager,
            &mut self.places,
        )
    }

    pub(crate) fn pool_enemy(&mut self, prefab_key: &str, kept: Kept) -> SchedulerCounts {
        let game = self.running_game();
        let pool = game.pooled.get_mut(prefab_key);
        pool.expect("its enemy came from it").push(kept);
        game.counts()
    }

    pub(crate) fn running_game(&mut self) -> &mut Game {
        self.game
            .as_mut()
            .expect("game routines run only after start_game")
    }

    pub(crate) fn game_over_units(&mut self) {
        // Unit.OnGameOver 2BCA348 of each that is alive, from _DoFinishGame 26D36F4.
        // The count is that before the first (26D3684).
        for index in 0..self.tables().all().len() {
            let Some(&id) = self.tables().all().get(index) else {
                continue;
            };
            if self.alive(id) {
                self.mode.clone().game_over_animation(self, id);
                self.raise(BuffEvent::GameOver, id, Layer::default());
            }
        }
    }

    /// BattleController.MarkPlayerActive (RVA 0x26CCB9C).
    pub fn mark_player_active(&mut self, side: PlayerSide, active: bool) {
        if active {
            self.inactive_players.remove(&side);
        } else {
            self.inactive_players.insert(side);
        }
    }

    /// Makes `mode`, an index into the unit's modes, its current one. Returns whether it changed:
    /// the current mode, also under another index, and an index the unit does not have change
    /// nothing, as in the client.
    ///
    /// The switch itself is complete on return:
    /// - The abilities of the old mode are detached. A running cast is gone with everything it
    ///   still had to do; it is recorded as a cast end only if the ability's
    ///   `_interruptAbilityOnDetach` is set. A projectile that has been launched flies on. If the
    ///   cast still waited for its animation event, the next such event of the unit is recorded
    ///   for it too, without effect. Its own clip can still bring that event, unless the cast end
    ///   plays the ability's `_endAnimKey` instead.
    /// - The abilities of the new mode are attached with their cooldown at zero, also one that
    ///   belongs to both modes. Only they count down from now on. Each trigger keeps the time of
    ///   its next search.
    /// - The talents below the old mode take their buffs off the unit and off the operators that
    ///   their aura has reached. Those below the new mode put theirs on the unit, and their aura
    ///   reaches others with the next [`Phase::PhysicsAndDialog`].
    /// - An operator that still shows its back although its last cast looked sideways turns to the
    ///   front. Everything else the unit has stays: HP, block, movement, state and other buffs.
    ///
    /// The state acts on it with the next state poll in [`Phase::ObjectFixedUpdate`]. An enemy in
    /// ATTACK returns to MOVE. One in COMBAT returns to MOVE if it is no longer held; otherwise it
    /// strikes at once with the `_combat` of the new mode, or stays held
    /// without a cast if that has none. A blocker catches only an enemy whose current mode has a
    /// `_combat`. An operator in ATTACK searches with the new mode and attacks at once if it finds
    /// a target, otherwise it returns to IDLE once the escape time of the last ATTACK cast that
    /// ended has passed. An operator in COMBAT with a `_combat` in the new mode and a blocked
    /// target strikes as soon as the ability is ready. Otherwise it returns to IDLE at that poll.
    ///
    /// # Errors
    ///
    /// The reason why the simulator cannot execute the mode, where the client would switch. The
    /// unit keeps its mode.
    ///
    /// # Panics
    ///
    /// Panics if `id` does not name a unit, or names one that has died, withdrawn or left through
    /// the exit.
    pub fn switch_mode(&mut self, id: InstanceId, mode: usize) -> Result<bool, Arc<LoadError>> {
        self.require_on_field("switch_mode", id);
        let unit = self.unit(id);
        let Some(next) = unit.other_mode(mode) else {
            return Ok(false);
        };
        if let Some(refusal) = &next.refusal {
            return Err(refusal.0.clone());
        }
        Ok(self.switch_ability_mode(id, mode, false, false, false))
    }

    /// Whether `mode` was read at load. A refused one has neither ranges nor abilities and must not pass for an empty
    /// mode: entering it or reading its range ends the battle with the reason.
    pub(crate) fn usable_mode(&self, id: InstanceId, mode: usize) -> bool {
        let spec = self.unit(id).combat.modes.get(mode);
        let Some(cause) = spec.and_then(|spec| spec.refusal.clone()) else {
            return true;
        };
        self.refuse_mode(id, mode, cause);
        false
    }

    pub(crate) fn refuse_mode(&self, id: InstanceId, mode: usize, cause: crate::entity::Refusal) {
        self.refuse_action(BattleError::Mode(ModeError {
            frame: self.fixed_frame_cnt,
            unit: self.unit_key(id).to_owned(),
            uid: self.instance_uid(id),
            mode,
            cause,
        }));
    }

    pub(crate) fn refuse_effect(&mut self, key: String) {
        self.refuse_action(BattleError::Effect {
            frame: self.fixed_frame_cnt,
            key,
        });
    }

    pub(crate) fn refuse_enumeration(&mut self, site: &'static str, uid: u32) {
        self.refuse_action(BattleError::Enumeration {
            frame: self.fixed_frame_cnt,
            site,
            uid,
        });
    }

    fn refuse_action(&self, error: BattleError) {
        // A read of a location may be the first unsupported action.
        let _ = self
            .game()
            .expect("an action requires a battle")
            .error
            .set(error);
    }

    fn require_on_field(&self, call: &str, id: InstanceId) {
        assert!(
            self.alive_or_reborn(id),
            "caller bug: {call}({id:?}) requires a deployed operator or a living enemy"
        );
    }

    /// BattleController.get_fixedFrameCnt (RVA 0x26C8738).
    pub fn fixed_frame_cnt(&self) -> u32 {
        self.fixed_frame_cnt
    }

    /// BattleController.get_fixedPlayTime, deterministic path (RVA 0x26C87C0).
    pub fn fixed_play_time(&self) -> Fp {
        self.fixed_play_time
    }

    /// BattleController.s_fixedPlayTimeFloat (OnTick store at RVA 0x26D93D0).
    pub fn fixed_play_time_float(&self) -> f32 {
        self.fixed_play_time_float
    }

    pub fn user_fixed_play_time(&self) -> UserTime {
        UserTime(self.fixed_play_time - self.ignored_play_time)
    }

    /// Sets the step (ReqChangeDeltaTimeFPInStepMode, RVA 0x26E4620), as a game mode may do. The
    /// frame that runs keeps its own, except that a wait which begins from here on counts with the
    /// new one (0x26F98F8, 0x26FA2C0).
    pub fn change_delta_play_time(&mut self, step: Fp) {
        self.delta_play_time_fp = step;
    }

    /// Takes the first step back (RestoreDeltaTimeScale, RVA 0x26E4560).
    pub fn restore_delta_play_time(&mut self) {
        self.delta_play_time_fp = FIXED_DELTA_TIME_FP;
    }

    /// BattleCostManager.LockCostIncreasement (RVA 0x2733448): the cost does not recover while any bit
    /// is left. A reason that locks twice is unlocked by one call.
    ///
    /// # Panics
    ///
    /// Panics before [`Self::start_game`].
    pub fn lock_cost_increasement(&mut self, lock: bool, reason: CostLockReason) {
        let bits = &mut self.running_game().cost_lock;
        if lock {
            *bits |= reason as i32;
        } else {
            *bits &= !(reason as i32);
        }
    }

    /// BattleController.get_deltaPlayTimeFP (RVA 0x26CF6E4).
    pub fn delta_play_time_fp(&self) -> Fp {
        self.delta_play_time_fp
    }

    /// BattleController.get_deltaPlayTime (RVA 0x26CF76C).
    pub fn delta_play_time(&self) -> f32 {
        self.delta_play_time_fp.as_float()
    }

    /// BattleController.get_randomImp (RVA 0x26C89BC).
    pub fn random_imp(&mut self) -> &mut LegacyRandom {
        &mut self.random_imp
    }

    pub(crate) fn dice(&mut self, probability: f32) -> bool {
        let hit = self.random_imp.dice(probability).hit;
        self.flush_random();
        hit
    }

    /// [`LegacyRandom::dice_prd`] with `randomImp` and the failures of this battle.
    pub fn dice_prd(&mut self, key: PrdKey, base: f32, max_multiplier: i32) -> bool {
        let hit = self
            .random_imp
            .dice_prd(&mut self.prd_counter, key, base, max_multiplier)
            .hit;
        self.flush_random();
        hit
    }

    /// BattleController.get_randomTrivial (RVA 0x26C8A44).
    pub fn random_trivial(&mut self) -> &mut LegacyRandom {
        &mut self.random_trivial
    }

    /// The head of BattleController.OnTick (RVAs 0x26D9368–0x26D9454). Returns the step of the frame.
    pub(super) fn advance_clock(&mut self) -> Fp {
        self.flush_random();
        let dt = self.delta_play_time_fp;
        self.fixed_frame_cnt = self.fixed_frame_cnt.wrapping_add(1);
        self.build_count = 0;
        self.fixed_play_time = self.fixed_play_time + dt;
        self.fixed_play_time_float += dt.as_float();
        if self.mode.ignore_fixed_play_time_statistics(self) {
            self.ignored_play_time = self.ignored_play_time + dt;
        }
        dt
    }
}
