use super::BattleController;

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

impl BattleController {
    /// BattleController.OnTick (RVA 0x26D921C) advances the clock once, then traces all nine phases.
    pub fn on_tick(&mut self, mut trace: impl FnMut(Phase, &Self)) {
        self.advance_clock();
        trace(Phase::Clock, self);
        trace(Phase::ActivePlayers, self);
        trace(Phase::ObjectFixedUpdate, self);
        trace(Phase::BattleSystems, self);
        trace(Phase::PlayerOrReplayInput, self);
        trace(Phase::PhysicsAndDialog, self);
        trace(Phase::CoroutineSimulateTick, self);
        trace(Phase::GlobalBuffAndEnv, self);
        trace(Phase::ObjectLateFixedUpdate, self);
    }
}
