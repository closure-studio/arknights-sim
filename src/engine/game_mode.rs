use std::panic::{RefUnwindSafe, UnwindSafe};

use super::{BattleController, LegacyRandom, Routine, Step};

/// IGameMode (cs 598881). What a method does by itself is what DefaultGameMode (cs 543573) does. The
/// battle and its clones share one mode, so its state belongs in the battle.
pub trait GameMode: Send + Sync + UnwindSafe + RefUnwindSafe {
    /// Init (0x26D1524), which may change the seed of the battle before anything reads it.
    fn init(&self, _random_seed: &mut i32) {}

    /// OnImportantRandomReset (0x26D8330), after `randomImp` has begun anew. It may replace it.
    fn on_important_random_reset(&self, _seed: i32, _random: &mut LegacyRandom) {}

    /// OnMapRandomReset (0x2965FE8), the same for the stream of the map.
    fn on_map_random_reset(&self, _seed: i32, _random: &mut LegacyRandom) {}

    /// IgnoreFixedPlayTimeStatistics (0x26D9404): whether this frame does not count as time of the
    /// player. By default it does while no dialog shows, and loading admits none.
    fn ignore_fixed_play_time_statistics(&self, _battle: &BattleController) -> bool {
        false
    }

    /// FinalSchedule (0x2A3A184), after the last wave.
    fn final_schedule(&self) -> Routine {
        Routine::new(|_| Step::Done)
    }

    /// GameNotFinishCondition (0x2A35EC8): what else keeps the battle from being won once no enemy
    /// is left.
    fn game_not_finish_condition(&self, _battle: &BattleController) -> bool {
        false
    }
}

/// DefaultGameMode (cs 543573).
pub struct DefaultGameMode;

impl GameMode for DefaultGameMode {}
