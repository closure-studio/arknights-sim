//! BattleController.StartGame, FinishGame and GiveUpGame. The result is not the state.
use super::{BattleController as B, GameResult, PlayerSide as Side};
use crate::engine::{Arg, BattleEvent};
use crate::stage::GridPosition;
use crate::trace::Event;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) type Tail = Arc<dyn Fn(&mut B) + Send + Sync + UnwindSafe + RefUnwindSafe>;
pub(crate) type Execute = fn(&mut B, GameResult, bool);

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum BattleState {
    #[default]
    None,
    InitedButNotStart,
    Playing,
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ModuleEvent {
    Init,
    Ready,
    Start,
    Over(GameResult),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Rank {
    Failed,
    Pass,
    Perfect,
}

pub(crate) type Module = fn(&mut B, ModuleEvent);

/// Evaluation reads the live values. Neither temporary life nor the two loss statistics decide the rank.
pub(crate) type Evaluation = (Rank, i32, [i32; 2], f32, i32);

#[derive(Default, Clone)]
pub(super) struct Settlement {
    state: BattleState,
    always_win: bool,
    ready: Vec<Tail>,
    modules: Vec<Module>,
    tail: Option<Tail>,
}

fn driver(b: &mut B, event: ModuleEvent) {
    match event {
        ModuleEvent::Start => b.start_schedulers(),
        ModuleEvent::Over(_) => b.stop_schedulers(),
        ModuleEvent::Init | ModuleEvent::Ready => {}
    }
}

impl B {
    /// 26D1C48: presets load after NONE.
    pub(in crate::engine) fn in_none_state(&self) -> bool {
        self.game()
            .is_some_and(|g| g.settlement.state == BattleState::None)
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.game()
            .is_some_and(|g| g.settlement.state == BattleState::Playing)
    }

    // 26CCECC: a nested finish may have made this change already.
    fn set_state(&mut self, state: BattleState) {
        let current = self.running_game().settlement.state;
        if current != state {
            self.record(Event::State {
                from: current as u8,
                to: state as u8,
                objects: self.global_counter(),
                buffs: self.buff_counter,
            });
            self.running_game().settlement.state = state;
            self.emit(BattleEvent::StateChanged, None, Arg::State(state));
        }
    }

    pub(crate) fn add_module(&mut self, module: Module) {
        self.running_game().settlement.modules.push(module);
    }

    fn modules(&mut self, event: ModuleEvent) {
        let mut i = 0;
        while let Some(&module) = self.running_game().settlement.modules.get(i) {
            let current = self.current_event(event);
            module(self, current);
            i += 1;
        }
    }

    fn current_event(&self, event: ModuleEvent) -> ModuleEvent {
        match event {
            ModuleEvent::Over(_) => ModuleEvent::Over(self.game().unwrap().result.unwrap()),
            _ => event,
        }
    }

    fn tiles(&mut self, event: ModuleEvent) {
        let map = &self.stage().map;
        let (height, width) = (map.height as i32, map.width as i32);
        let mode = self.mode.clone();
        for row in 0..height {
            for col in 0..width {
                let g = GridPosition { row, col };
                self.tile_parts(g, |part, b| match event {
                    ModuleEvent::Start => part.start(b, g),
                    ModuleEvent::Over(_) => part.end(b, g),
                    _ => unreachable!(),
                });
                mode.tile_event(self, g, self.current_event(event));
            }
        }
    }

    /// RegisterMustInvokeGameReadyCallback 26DAB54.
    pub(crate) fn when_ready(&mut self, callback: Tail) {
        let state = &mut self.running_game().settlement;
        if state.state == BattleState::None {
            state.ready.push(callback);
        } else {
            callback(self);
        }
    }

    pub(super) fn init_modules(&mut self) {
        self.mode.clone().bind_driver(
            self,
            Self::fixed_update,
            Self::give_up_game,
            Self::evaluate,
            Self::set_rune_runtime_enabled,
        );
        self.add_module(driver);
        self.mode.clone().install_modules(self, Self::when_ready);
        self.running_game().stage.routes.begin_batch();
        self.modules(ModuleEvent::Init);
        self.set_state(BattleState::InitedButNotStart);
    }

    /// 26D1CC0–1F44. A callback installed during preset placement has already run.
    pub(super) fn ready_and_start(&mut self) {
        let mode = self.mode.clone();
        mode.common_ready(self);
        self.emit(
            BattleEvent::GameReady,
            None,
            Arg::Bgm(self.stage().bgm.clone()),
        );
        self.modules(ModuleEvent::Ready);
        for callback in std::mem::take(&mut self.running_game().settlement.ready) {
            callback(self);
        }
        let player = self.game().unwrap().player(Side::Default);
        let start = Event::Start {
            cost: player.cost,
            cost_max: player.max_cost,
            cost_min: player.min_cost,
            limit: player.limit,
            life: player.life_point,
        };
        self.record(start);
        mode.start_game(self, Self::default_start);
    }

    /// 26F06A8. The scheduler has made its first advance before PLAYING.
    fn default_start(&mut self) {
        self.emit(BattleEvent::GameStart, None, Arg::Nothing);
        self.tiles(ModuleEvent::Start);
        self.modules(ModuleEvent::Start);
        let stage = &mut self.running_game().stage;
        if stage.routes.batching {
            stage.routes.end_batch(&stage.map, true);
        }
        self.set_state(BattleState::Playing);
        self.emit(BattleEvent::Playing, None, Arg::Nothing);
    }

    /// FinishGame 26D3100. Even a null callback replaces a pending one.
    pub(crate) fn mark_always_win(&mut self, on: bool) {
        self.running_game().settlement.always_win = on;
    }
    pub(crate) fn finish_game(&mut self, result: GameResult, silent: bool, tail: Option<Tail>) {
        if !self.is_playing() {
            return;
        }
        let mode = self.mode.clone();
        let result = if self.game().unwrap().settlement.always_win
            || mode.always_win(self)
            || self.stage().campaign
        {
            GameResult::Win
        } else {
            result
        };
        self.running_game().settlement.tail = tail;
        mode.finish_game(self, Self::do_finish_game, result, silent);
    }

    /// _DoFinishGame 26D345C. No second gate; the local and the field can diverge at any callback.
    fn do_finish_game(&mut self, mut result: GameResult, silent: bool) {
        let mode = self.mode.clone();
        mode.release_bgm(self);
        mode.on_game_over(self, &mut result);
        self.running_game().result = Some(result);
        self.tiles(ModuleEvent::Over(result));
        self.game_over_units();
        // The recorder stands behind the scheduler driver, which writes nothing here.
        self.log_finish();
        self.modules(ModuleEvent::Over(result));
        for index in 0..self.tables().of_type(false).len() {
            let Some(&id) = self.tables().of_type(false).get(index) else {
                continue;
            };
            if self.alive(id) {
                mode.log_character(self, id);
            }
        }
        self.set_state(BattleState::Finished);
        self.emit(BattleEvent::GameOver, None, Arg::GameResult(Some(result)));
        if !silent && !self.stage().quiet_finish && !mode.hook_finish_audio(self) {
            mode.finish_audio(self, result);
        }
        if let Some(callback) = self.running_game().settlement.tail.clone() {
            callback(self);
        }
    }

    /// GiveUpGame 26D40B4 neither settles nor stops the scheduler.
    pub(crate) fn give_up_game(&mut self) {
        self.set_state(BattleState::Finished);
        self.log_finish();
        self.emit(
            BattleEvent::GiveUp,
            None,
            Arg::GameResult(self.game().unwrap().result),
        );
    }

    fn evaluate(&self, side: Side) -> Evaluation {
        let game = self.game().unwrap();
        let player = game.player(side);
        let shown = player
            .life_point
            .wrapping_add(player.temp_life_point)
            .max(0);
        let losses = game
            .players
            .losses
            .get(&game.players.resolve(side))
            .copied()
            .unwrap_or_default();
        (
            self.mode.complete_rank(self),
            shown,
            losses,
            self.mode.complete_progress(self),
            self.scheduler(self.current_sid()).remaining(),
        )
    }

    /// DefaultGameMode.GetBattleCompleteRank 2D906E8: temporary life does not count.
    pub(crate) fn default_rank(&self) -> Rank {
        let g = self.game().unwrap();
        if g.result == Some(GameResult::Win) {
            if g.player(Side::Default).life_point >= g.stage.max_life_point {
                Rank::Perfect
            } else {
                Rank::Pass
            }
        } else if g.stage.campaign {
            Rank::Pass
        } else {
            Rank::Failed
        }
    }
}

#[cfg(test)]
mod tests;
