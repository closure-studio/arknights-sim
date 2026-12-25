use std::collections::HashSet;
use std::sync::Arc;

use crate::stage::{LoadError, Run, Stage};
use crate::trace::{Event, Record};

use super::coroutine::CoroutineSimulator;
use super::event::FixedEvents;
use super::object::ObjectManager;
use super::random::{Dice, PrdCounter, PrdKey};
use super::{CoroutineHost, Fp, InstanceId, LegacyRandom, Phase, PlayerSide, Tweens};

#[cfg(test)]
pub(super) mod ability_tests;
mod action;
mod attack;
mod block;
mod buff;
#[cfg(test)]
mod buff_tests;
#[cfg(test)]
mod heal_tests;
mod lifecycle;
#[cfg(test)]
mod parallel_tests;
mod player;
mod push;
#[cfg(test)]
mod push_tests;
#[cfg(test)]
mod recovery_tests;
mod scheduler;
mod select;
#[cfg(test)]
mod sequence_tests;
#[cfg(test)]
mod side_tests;
mod skill;
#[cfg(test)]
mod skill_tests;
#[cfg(test)]
mod talent_tests;
#[cfg(test)]
mod target_tests;
#[cfg(test)]
mod trait_tests;
#[cfg(test)]
mod turn_tests;
pub use buff::{BuffError, BuffId};
use lifecycle::Reason;
pub(crate) use push::{FORCES, ZERO_INDEX};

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
    run: Arc<Run>,
    player: player::Player,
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
        &self.run.stage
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

/// BattleController owns the simulation state for one battle and advances it in OnTick (RVA 0x26D921C).
#[derive(Clone)]
pub struct BattleController {
    game: Option<Game>,
    records: Option<Vec<Record>>,
    pub(super) phase: Option<Phase>,
    fixed_frame_cnt: u32,
    fixed_play_time: Fp,
    fixed_play_time_float: f32,
    delta_play_time_fp: Fp,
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
            records: None,
            phase: None,
            fixed_frame_cnt: 0,
            fixed_play_time: Fp::from(0),
            fixed_play_time_float: 0.0,
            delta_play_time_fp: FIXED_DELTA_TIME_FP,
            random_imp: LegacyRandom::new(random_seed),
            random_trivial: LegacyRandom::new(random_seed),
            prd_counter: PrdCounter::default(),
            object_manager: ObjectManager::new(global_counter),
            coroutine_simulator: CoroutineSimulator::default(),
            tweens: Tweens::default(),
            fixed_events: FixedEvents::default(),
            inactive_players: HashSet::new(),
            buff_counter: 0,
        }
    }

    /// A trace starts at StartGame, so it must be requested before.
    pub fn record_trace(&mut self) {
        assert!(self.game.is_none(), "record_trace called after start_game");
        self.records = Some(Vec::new());
    }

    pub fn trace(&self) -> Option<&[Record]> {
        self.records.as_deref()
    }

    pub(super) fn record(&mut self, event: Event) {
        if let Some(records) = &mut self.records {
            records.push(Record {
                frame: self.fixed_frame_cnt,
                phase: self.phase,
                event,
            });
        }
    }

    pub fn start_game(&mut self, run: Arc<Run>) {
        assert!(self.game.is_none(), "start_game called twice");
        assert_eq!(self.fixed_frame_cnt, 0, "start_game called after a tick");
        let scheduler_host = self.create_coroutine_host(true);
        let stage = &run.stage;
        self.game = Some(Game {
            life_point: stage.max_life_point,
            map_random: LegacyRandom::new(stage.random_seed),
            // One temporary per template has already been recycled during loading.
            recycled: vec![1; stage.enemies.len()],
            player: player::Player::new(&run),
            run,
            result: None,
            scheduler: scheduler::Scheduler::default(),
            scheduler_host,
            pool_host: self.create_coroutine_host(true),
        });
        self.prepare_cards();
        self.start_battle_coroutine(Some(scheduler_host), scheduler::do_schedule());
    }

    pub fn game(&self) -> Option<&Game> {
        self.game.as_ref()
    }

    pub(super) fn stage_objects_and_tweens(
        &mut self,
    ) -> Option<(&Stage, &mut ObjectManager, &mut Tweens)> {
        let stage = self.game.as_ref()?.stage();
        Some((stage, &mut self.object_manager, &mut self.tweens))
    }

    fn running_game(&mut self) -> &mut Game {
        self.game
            .as_mut()
            .expect("game routines run only after start_game")
    }

    pub(super) fn reduce_life_point(&mut self, amount: i32) {
        let game = self.running_game();
        // SB9: later leaks in the lethal frame change the wave list and count, not life.
        if game.result.is_some() {
            return;
        }
        game.life_point = (game.life_point - amount).max(0);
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
        // OnGameOver 275E214 of every unit, from _DoFinishGame 26D36F4.
        let units: Vec<_> = self.units().map(|(id, _)| id).collect();
        for id in units {
            self.finish_buffs(id);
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
    /// a target, otherwise it returns to IDLE once the escape time of the last cast that ended has
    /// passed.
    ///
    /// In a run without a squad enemies have only mode 0.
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
        if let Err(refusal) = &next.slots {
            return Err(refusal.0.clone());
        }
        self.change_mode(id, mode);
        Ok(true)
    }

    fn require_on_field(&self, call: &str, id: InstanceId) {
        assert!(
            self.on_field(id),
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

    /// [`LegacyRandom::dice`] with `randomImp`. `consumer` names what asks.
    fn dice(&mut self, probability: f32, consumer: &str) -> bool {
        let dice = self.random_imp.dice(probability);
        self.record_draw(dice, consumer)
    }

    /// [`LegacyRandom::dice_prd`] with `randomImp` and the failures of this battle.
    pub fn dice_prd(
        &mut self,
        key: PrdKey,
        base: f32,
        max_multiplier: i32,
        consumer: &str,
    ) -> bool {
        let random = &mut self.random_imp;
        let dice = random.dice_prd(&mut self.prd_counter, key, base, max_multiplier);
        self.record_draw(dice, consumer)
    }

    fn record_draw(&mut self, dice: Dice, consumer: &str) -> bool {
        if let Some(value) = dice.drawn {
            self.record(Event::Draw {
                index: self.random_imp.drawn - 1,
                value: value.to_bits(),
                consumer: consumer.into(),
            });
        }
        dice.hit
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
