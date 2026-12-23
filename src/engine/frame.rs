use super::{BattleController, InstanceId, PlayerSide};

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
    pub fn on_tick(&mut self, mut callback: impl FnMut(&mut Self, TickEvent)) {
        assert!(
            self.game().and_then(|game| game.result()).is_none(),
            "on_tick called after the game finished at frame {}",
            self.fixed_frame_cnt()
        );
        let mut callback = |battle: &mut Self, event| {
            if let TickEvent::Phase(phase) = event {
                battle.phase = Some(phase);
                if phase == Phase::Clock {
                    battle.advance_clock();
                }
            }
            callback(battle, event);
        };
        callback(self, TickEvent::Phase(Phase::Clock));
        self.tick_tweens();
        callback(self, TickEvent::Phase(Phase::ActivePlayers));
        // Only for m_sortedActivePlayers (0x26D946C, 0x26D950C). The one deck is that of Default.
        if self.game().is_some() && !self.inactive_players.contains(&PlayerSide::Default) {
            self.update_player();
        }
        callback(self, TickEvent::Phase(Phase::ObjectFixedUpdate));
        self.dispatch_objects(|battle, id| {
            battle.tick_payload(id);
            callback(battle, TickEvent::Tick(id));
        });
        callback(self, TickEvent::Phase(Phase::BattleSystems));
        callback(self, TickEvent::Phase(Phase::PlayerOrReplayInput));
        if self.game().is_some() {
            self.replay_operations();
        }
        callback(self, TickEvent::Phase(Phase::PhysicsAndDialog));
        let dt = self.delta_play_time();
        if let Some((stage, objects)) = self.stage_and_objects() {
            objects.simulate_physics(&stage.map, dt);
            self.enter_auras();
        }
        callback(self, TickEvent::Phase(Phase::CoroutineSimulateTick));
        self.simulate_tick();
        callback(self, TickEvent::Phase(Phase::GlobalBuffAndEnv));
        callback(self, TickEvent::Phase(Phase::ObjectLateFixedUpdate));
        self.dispatch_objects(|battle, id| {
            battle.late_tick(id);
            callback(battle, TickEvent::LateTick(id));
        });
        self.phase = None;
    }
}
