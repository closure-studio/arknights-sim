use std::collections::HashSet;
use std::sync::Arc;

use crate::stage::Stage;
use crate::trace::{Event, Header, Record, Trace};

use super::coroutine::CoroutineSimulator;
use super::event::FixedEventHandler;
use super::object::ObjectManager;
use super::{CoroutineHost, Fp, LegacyRandom, Phase, PlayerSide};

mod scheduler;

// GlobalConsts.FIXED_DELTA_TIME_FP comes from Time.fixedDeltaTime (2.8.01 RVA 0x99DD50C–0x99DD53C). Runtime value verified on 2.8.01 in docs/CLOCK.md.
pub(crate) const FIXED_DELTA_TIME_FP: Fp = Fp::from_float(f32::from_bits(0x3D08_8880));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameResult {
    Win,
    Lose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerCounts {
    pub wave_enemies: usize,
    pub final_enemies: usize,
    pub spawned_enemies_cnt: u32,
    pub spawned_waves_cnt: u32,
    pub finished_enemies_cnt: u32,
}

#[derive(Clone)]
pub struct Game {
    stage: Arc<Stage>,
    life_point: i32,
    result: Option<GameResult>,
    map_random: LegacyRandom,
    recycled: Vec<u32>,
    scheduler: scheduler::Scheduler,
    scheduler_host: CoroutineHost,
    // Recycle waits outlive the scheduler host stopped by finish_game.
    pool_host: CoroutineHost,
}

impl Game {
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn result(&self) -> Option<GameResult> {
        self.result
    }

    pub fn life_point(&self) -> i32 {
        self.life_point
    }

    // The recycled holders are always on top of the native LIFO pool.
    fn take_recycled(&mut self, template: usize) -> bool {
        let count = &mut self.recycled[template];
        let pooled = *count > 0;
        if pooled {
            *count -= 1;
        }
        pooled
    }

    pub(super) fn return_recycled(
        battle: &mut BattleController,
        template: usize,
    ) -> SchedulerCounts {
        let game = battle.running_game();
        game.recycled[template] += 1;
        game.counts()
    }
}

// The header needs both the loaded stage and the counter at StartGame.
#[derive(Clone)]
enum Recording {
    Disabled,
    Enabled(Option<Trace>),
}

/// BattleController owns the simulation state for one battle and advances it in OnTick (RVA 0x26D921C).
#[derive(Clone)]
pub struct BattleController {
    game: Option<Game>,
    random_seed: i32,
    recording: Recording,
    pub(super) phase: Option<Phase>,
    fixed_frame_cnt: u32,
    fixed_play_time: Fp,
    fixed_play_time_float: f32,
    delta_play_time_fp: Fp,
    random_imp: LegacyRandom,
    random_trivial: LegacyRandom,
    pub(super) object_manager: ObjectManager,
    pub(super) coroutine_simulator: CoroutineSimulator,
    pub(super) fixed_event_handler: FixedEventHandler,
    pub(super) inactive_players: HashSet<PlayerSide>,
}

impl BattleController {
    /// BattleController.ResetAll (0x26D0B68), RestoreDeltaTimeScale (0x26E4560) and ResetSeed(int) (0x26D8468).
    pub fn new(random_seed: i32) -> Self {
        Self::with_global_counter(random_seed, 0)
    }

    /// BObject.OnAllocate (RVA 0x273C1C8) continues from the last assigned UID.
    pub fn with_global_counter(random_seed: i32, global_counter: u32) -> Self {
        Self {
            game: None,
            random_seed,
            recording: Recording::Disabled,
            phase: None,
            fixed_frame_cnt: 0,
            fixed_play_time: Fp::from(0),
            fixed_play_time_float: 0.0,
            delta_play_time_fp: FIXED_DELTA_TIME_FP,
            random_imp: LegacyRandom::new(random_seed),
            random_trivial: LegacyRandom::new(random_seed),
            object_manager: ObjectManager::new(global_counter),
            coroutine_simulator: CoroutineSimulator::default(),
            fixed_event_handler: FixedEventHandler::default(),
            inactive_players: HashSet::new(),
        }
    }

    pub fn record_trace(&mut self) {
        assert!(self.game.is_none(), "record_trace called after start_game");
        self.recording = Recording::Enabled(None);
    }

    pub fn trace(&self) -> Option<&Trace> {
        match &self.recording {
            Recording::Disabled => None,
            Recording::Enabled(trace) => trace.as_ref(),
        }
    }

    pub(super) fn record(&mut self, event: Event) {
        if let Recording::Enabled(Some(trace)) = &mut self.recording {
            trace.records.push(Record {
                frame: self.fixed_frame_cnt,
                phase: self.phase,
                event,
            });
        }
    }

    pub fn start_game(&mut self, stage: Arc<Stage>) {
        assert!(self.game.is_none(), "start_game called twice");
        assert_eq!(self.fixed_frame_cnt, 0, "start_game called after a tick");
        let counter = self.global_counter();
        if let Recording::Enabled(trace) = &mut self.recording {
            *trace = Some(Trace {
                header: Header::for_simulator(
                    stage.stage_id().to_owned(),
                    stage.inputs().to_vec(),
                    self.random_seed,
                    counter,
                ),
                records: Vec::new(),
            });
        }
        let scheduler_host = self.create_coroutine_host(true);
        self.game = Some(Game {
            life_point: stage.max_life_point,
            map_random: LegacyRandom::new(stage.random_seed),
            // One temporary per template has already been recycled during loading.
            recycled: vec![1; stage.enemies.len()],
            stage,
            result: None,
            scheduler: scheduler::Scheduler::default(),
            scheduler_host,
            pool_host: self.create_coroutine_host(true),
        });
        self.start_battle_coroutine(Some(scheduler_host), scheduler::do_schedule());
    }

    pub fn game(&self) -> Option<&Game> {
        self.game.as_ref()
    }

    pub(super) fn stage_and_objects(&mut self) -> Option<(&Stage, &mut ObjectManager)> {
        Some((self.game.as_ref()?.stage(), &mut self.object_manager))
    }

    pub(super) fn delay_recycle(&mut self, id: super::InstanceId) {
        let host = self.running_game().pool_host;
        self.invoke_async_fixed_seconds(
            Some(host),
            move |battle| battle.recycle_enemy(id),
            super::Enemy::DELAY_TO_RECYCLE,
        );
    }

    fn running_game(&mut self) -> &mut Game {
        self.game
            .as_mut()
            .expect("game routines run only after start_game")
    }

    // Stage::load requires lifePointReduce = 1 and excludes life modifiers.
    pub(super) fn reduce_life_point(&mut self) {
        let game = self.running_game();
        // SB9: later leaks in the lethal frame change the wave list and count, not life.
        if game.result.is_some() {
            return;
        }
        game.life_point -= 1;
        if game.life_point == 0 {
            self.finish_game(GameResult::Lose);
        }
    }

    fn finish_game(&mut self, result: GameResult) {
        let game = self.running_game();
        assert!(game.result.is_none(), "game already finished");
        let host = game.scheduler_host;
        self.stop_all_battle_coroutines(host);
        let game = self.running_game();
        game.result = Some(result);
        let event = Event::FinishGame {
            result,
            life: game.life_point,
            counts: game.counts(),
        };
        self.record(event);
    }

    /// BattleController.MarkPlayerActive (RVA 0x26CCB9C).
    pub fn mark_player_active(&mut self, side: PlayerSide, active: bool) {
        if active {
            self.inactive_players.remove(&side);
        } else {
            self.inactive_players.insert(side);
        }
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

    /// BattleController.get_randomTrivial (RVA 0x26C8A44).
    pub fn random_trivial(&mut self) -> &mut LegacyRandom {
        &mut self.random_trivial
    }

    /// BattleController.OnTick clock update (RVAs 0x26D9368–0x26D93D0).
    pub(super) fn advance_clock(&mut self) {
        self.fixed_frame_cnt = self.fixed_frame_cnt.wrapping_add(1);
        let delta_fp = self.delta_play_time_fp();
        let delta_float = self.delta_play_time();
        self.fixed_play_time = self.fixed_play_time + delta_fp;
        self.fixed_play_time_float += delta_float;
    }
}
