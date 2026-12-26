use std::panic::{RefUnwindSafe, UnwindSafe};

use crate::stage::GridPosition;

use super::{BattleController, GameResult, InstanceId, LegacyRandom, Modifier, Routine, Step};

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

    /// OnFinalizeEntityDamage (0x2D92F78), which may change the damage that `unit` takes, or cancel it. The
    /// buffs of the unit have heard of it, and whoever listens to the unit has not.
    fn on_finalize_entity_damage(
        &self,
        _battle: &mut BattleController,
        _unit: InstanceId,
        _modifier: &mut Modifier,
    ) {
    }

    /// OnEntityApplyModifier (0x2D92EF4), the last to change what is about to be written to `unit`, or to
    /// refuse it with false.
    fn on_entity_apply_modifier(
        &self,
        _battle: &mut BattleController,
        _unit: InstanceId,
        _modifier: &mut Modifier,
    ) -> bool {
        true
    }

    /// OnApplyingGlobalModifier (0x2D88184), before anyone else hears of one that belongs to no unit. It may
    /// change it or cancel it.
    fn on_applying_global_modifier(
        &self,
        _battle: &mut BattleController,
        _modifier: &mut Modifier,
    ) {
    }

    /// CheckEnemyCanExit (0x2D93558): whether an enemy at the end of its way leaves the battle there.
    fn can_enemy_exit(&self, _battle: &BattleController, _enemy: InstanceId) -> bool {
        true
    }

    /// Whether FetchValidMapGrids (0x2D9364C) has `tile`, or has no limit at all: where an enemy that is
    /// pushed can be.
    fn is_grid_valid(&self, _battle: &BattleController, _tile: GridPosition) -> bool {
        true
    }

    /// OnPlayerLifeToZero (0x2D92FF8), at once when no life point is left.
    fn on_player_life_to_zero(&self, battle: &mut BattleController) {
        battle.finish_game(GameResult::Lose);
    }

    /// FinalSchedule (0x2A3A184), after the last wave.
    fn final_schedule(&self) -> Routine {
        Routine::new(|_| Step::Done)
    }

    /// DestroyEntity (0x2D8DF58): whether a unit that has left stays an object for as long as its own delay
    /// says, by whether its end is a `death` or it has reached its `exit`. Any other one is recycled at once.
    fn recycles_later(&self, death: bool, exit: bool) -> bool {
        death || exit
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
