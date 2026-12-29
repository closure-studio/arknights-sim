use super::{BattleController, Fp, InstanceId};

/// Trace boundaries in BattleController.OnTick (RVA 0x26D921C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Clock accumulation and BattleTweenMgr.Tick (0x26D9368–0x26D9468).
    Clock,
    /// UpdateCost, _UpdateGameInfo and Deck.OnFixedUpdate (0x26D94EC–0x26D9560).
    ActivePlayers,
    /// ObjectManager.OnFixedUpdate (0x26D9588).
    ObjectFixedUpdate,
    /// UIController.OnFixedUpdate, Map.OnFixedUpdate, ActionExecutorManager.Tick, LevelScriptEventManager.OnTick and ClientAntiCheatChecker.OnFixedUpdate (0x26D95BC–0x26D9610).
    BattleSystems,
    /// _UpdatePlayerOrReplayInput and _UpdateDelayToRecycleBuffContainer (0x26D9618–0x26D9620).
    PlayerOrReplayInput,
    /// Physics2D.Simulate, OnAfterPhysicSimulate and DialogController.OnTick (0x26D9628–0x26D973C).
    PhysicsAndDialog,
    /// CoroutineSimulator.SimulateTick (0x26D9750–0x26D9764).
    CoroutineSimulateTick,
    /// GlobalBuff.OnTick and GlobalEnvSystemController.Tick (0x26D97B4–0x26D97D8).
    GlobalBuffAndEnv,
    /// ObjectManager.OnLateFixedUpdate and SpineAnimatorBatchUpdater.FlushPose (0x26D97F0–0x26D9810).
    ObjectLateFixedUpdate,
}

impl Phase {
    /// In OnTick order, so `ALL[phase as usize] == phase`.
    pub const ALL: [Self; 9] = [
        Self::Clock,
        Self::ActivePlayers,
        Self::ObjectFixedUpdate,
        Self::BattleSystems,
        Self::PlayerOrReplayInput,
        Self::PhysicsAndDialog,
        Self::CoroutineSimulateTick,
        Self::GlobalBuffAndEnv,
        Self::ObjectLateFixedUpdate,
    ];
}

/// The steps of BattleController.OnTick (RVA 0x26D921C). Each comes in every frame, also one that has
/// nothing to do, and each walks its table in its own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameStep {
    /// BattleTweenMgr.Tick (0x26D9468).
    Tweens,
    /// UpdateCost of each active player (0x26D94EC).
    Cost,
    /// _UpdateGameInfo adds up the time without enemies, which no rule reads.
    GameInfo,
    /// Deck.OnFixedUpdate of each active player (0x26D9560).
    Decks,
    /// ObjectManager.OnFixedUpdate (0x26D9588).
    Objects,
    /// UIController.OnFixedUpdate (0x26D95BC), which only the UI of some game modes has.
    Ui,
    /// Map.OnFixedUpdate: the tiles that asked for it, whose number it reads each time.
    Map,
    /// ActionExecutorManager.Tick: backwards, and what is over leaves the table at once.
    ParallelScripts,
    /// LevelScriptEventManager.OnTick, which walks like the step before it.
    MainScripts,
    /// ClientAntiCheatChecker.OnFixedUpdate (0x26D9610) has no part in the battle.
    AntiCheat,
    /// _UpdatePlayerOrReplayInput (0x26D9618).
    Operations,
    /// _UpdateDelayToRecycleBuffContainer (0x26D9620): only what is due in this very frame.
    RemovedBuffs,
    /// Physics2D.Simulate and OnAfterPhysicSimulate (0x26D9628–0x26D9724).
    Physics,
    /// DialogController.OnTick (0x26D973C).
    Dialog,
    /// CoroutineSimulator.SimulateTick (0x26D9750–0x26D9764).
    Coroutines,
    /// GlobalBuff.OnTick (0x26D97B4) of each, whose number it reads each time.
    GlobalBuffs,
    /// GlobalEnvSystemController.Tick (0x26D97D8) of a copy of its list.
    Environment,
    /// ObjectManager.OnLateFixedUpdate (0x26D97F0).
    LateObjects,
    /// SpineAnimatorBatchUpdater.FlushPose (0x26D9810), which the default game mode does not enable.
    Poses,
}

impl FrameStep {
    /// Each step in its order, with the phase that begins with it.
    const ALL: [(Self, Option<Phase>); 19] = [
        (Self::Tweens, Some(Phase::Clock)),
        (Self::Cost, Some(Phase::ActivePlayers)),
        (Self::GameInfo, None),
        (Self::Decks, None),
        (Self::Objects, Some(Phase::ObjectFixedUpdate)),
        (Self::Ui, Some(Phase::BattleSystems)),
        (Self::Map, None),
        (Self::ParallelScripts, None),
        (Self::MainScripts, None),
        (Self::AntiCheat, None),
        (Self::Operations, Some(Phase::PlayerOrReplayInput)),
        (Self::RemovedBuffs, None),
        (Self::Physics, Some(Phase::PhysicsAndDialog)),
        (Self::Dialog, None),
        (Self::Coroutines, Some(Phase::CoroutineSimulateTick)),
        (Self::GlobalBuffs, Some(Phase::GlobalBuffAndEnv)),
        (Self::Environment, None),
        (Self::LateObjects, Some(Phase::ObjectLateFixedUpdate)),
        (Self::Poses, None),
    ];
}

/// BattleController.OnTick (RVA 0x26D921C) phase boundaries and object calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickEvent {
    Phase(Phase),
    Tick(InstanceId),
    LateTick(InstanceId),
}

impl BattleController {
    /// BattleController.OnTick (RVA 0x26D921C) uses controller-owned snapshot buffers.
    /// Tick and birth callbacks, routine steps, predicates, invokes and event callbacks must not
    /// re-enter `on_tick`, replace the controller or swap it out. A panicking tick cannot be resumed.
    pub fn on_tick(&mut self, callback: impl FnMut(&mut Self, TickEvent)) {
        if self.mode.allow_manual_tick(self) {
            self.step_frame(callback);
        }
    }

    /// 26EE304–3E0: the mode, not the driver, owns the decision to call OnTick.
    pub(crate) fn fixed_update(&mut self, paused: bool, always_move: bool) {
        if self.is_playing()
            && (always_move || !(paused || self.critical_pause() || self.presentation_paused()))
        {
            self.mode.clone().tick(self, |b| b.step_frame(|_, _| {}));
        }
    }

    fn step_frame(&mut self, mut callback: impl FnMut(&mut Self, TickEvent)) {
        let dt = self.advance_clock();
        for (step, phase) in FrameStep::ALL {
            if let Some(phase) = phase {
                self.set_phase(Some(phase));
                callback(self, TickEvent::Phase(phase));
            }
            self.run_step(step, dt, &mut callback);
        }
        self.empty_slots();
        self.set_phase(None);
        self.record_frame_end();
        // shortcut: allow a Unity sample between ticks until the render schedule is available.
        self.sample_automatic_clips();
    }

    /// `dt` is the step that the frame took at its head. An object may scale its own copy of it.
    fn run_step(
        &mut self,
        step: FrameStep,
        dt: Fp,
        callback: &mut impl FnMut(&mut Self, TickEvent),
    ) {
        match step {
            FrameStep::Tweens => self.tick_tweens(dt),
            FrameStep::Cost if self.game().is_some() => {
                for side in self.active_sides() {
                    self.update_cost(side, dt);
                }
            }
            FrameStep::Decks if self.game().is_some() => {
                for side in self.active_sides() {
                    self.update_deck(side, dt);
                }
            }
            FrameStep::Objects => self.dispatch_objects(|battle, id| {
                battle.tick_content(id, dt);
                callback(battle, TickEvent::Tick(id));
            }),
            FrameStep::Operations if self.game().is_some() => self.execute_operations(),
            FrameStep::RemovedBuffs => self.recycle_buffs(),
            FrameStep::Physics => self.simulate_physics(dt.as_float()),
            FrameStep::Coroutines => {
                self.simulate_tick();
                self.end_frame_dialog();
            }
            FrameStep::LateObjects => self.dispatch_objects(|battle, id| {
                battle.late_tick(id, dt);
                callback(battle, TickEvent::LateTick(id));
            }),
            // Without a game nobody plays.
            FrameStep::Cost | FrameStep::Decks | FrameStep::Operations => {}
            FrameStep::Map => self.tick_tiles(dt),
            FrameStep::ParallelScripts => {}
            FrameStep::MainScripts => self.tick_scripts(),
            FrameStep::Dialog => self.tick_dialog(dt),
            FrameStep::GlobalBuffs => self.tick_globals(dt),
            FrameStep::Environment => self.tick_environment(dt),
            FrameStep::GameInfo | FrameStep::Ui | FrameStep::AntiCheat | FrameStep::Poses => {}
        }
    }
}

#[test]
fn each_of_the_nineteen_steps_has_its_place_and_each_phase_begins_with_one() {
    for (index, (step, _)) in FrameStep::ALL.into_iter().enumerate() {
        assert_eq!(step as usize, index);
    }
    let phases = FrameStep::ALL.into_iter().filter_map(|(_, phase)| phase);
    assert_eq!(phases.collect::<Vec<_>>(), Phase::ALL);
}
