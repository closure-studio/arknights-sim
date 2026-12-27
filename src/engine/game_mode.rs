use std::panic::{RefUnwindSafe, UnwindSafe};

use super::scheduler::{
    ActionRef, Completed, Done, Input, Preprocess, Sid, WaveHandler, WavePlugin, WaveRef,
};
use crate::stage::{GridPosition, enemy::EnemyEntry};
use std::sync::Arc;

use super::battle::finish::{Execute, ModuleEvent, Tail};
use super::{
    BattleController, GameResult, InstanceId, LegacyRandom, Modifier, PlayerSide, Reason, Routine,
    Step,
};

type SetRuneRuntimeEnabled = fn(&mut BattleController, bool, &dyn Fn(&super::Blackboard) -> bool);

/// IGameMode (cs 598881). What a method does by itself is what DefaultGameMode (cs 543573) does. The
/// battle and its clones share one mode, so its state belongs in the battle.
pub(crate) trait GameMode: Send + Sync + UnwindSafe + RefUnwindSafe {
    /// HookPlayerOp (2D88050, 2D913B8, 2D91430): true means the mode took over the request.
    fn hook_spawn(
        &self,
        _: &mut BattleController,
        _: u32,
        _: crate::stage::GridPosition,
        _: u8,
    ) -> bool {
        false
    }
    fn hook_withdraw(&self, _: &mut BattleController, _: InstanceId) -> bool {
        false
    }
    fn hook_trig_skill(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: Option<&super::Blackboard>,
    ) -> bool {
        false
    }

    /// PreprocessCharacterCard (2D91990), while the first preview is still allocated.
    fn preprocess_character_card(&self, _: &mut BattleController, _: InstanceId) {}
    fn preprocess_deck_cards(&self, _: &mut BattleController, _: super::PlayerSide) {}
    fn preprocess_player_deck_list(&self, _: &mut BattleController) {}
    fn on_card_spawned(&self, _: &mut BattleController, _: InstanceId) {}
    fn on_card_recycle(&self, _: &mut BattleController, _: super::PlayerSide, _: u32) {}
    fn on_card_location_reached(&self, _: &mut BattleController, _: super::PlayerSide, _: u32) {}
    fn on_card_list_changed(&self, _: &mut BattleController, _: super::PlayerSide) {}
    // 2B2D588 checks the tile alone; 299BCF8 asks about the incoming character too.
    fn extra_buildable(
        &self,
        _: &BattleController,
        _: crate::stage::GridPosition,
        _: Option<(super::PlayerSide, u32)>,
    ) -> bool {
        true
    }
    fn blocks_manual(&self, b: &BattleController, at: crate::stage::GridPosition) -> bool {
        b.stage().rules.forbidden.contains(&at)
    }
    fn tile_board<'a>(
        &'a self,
        b: &'a BattleController,
        at: crate::stage::GridPosition,
    ) -> Option<&'a super::Blackboard> {
        b.on_map(at).then(|| &b.tile(at).board)
    }
    /// 2BEFE44: check the selected group before invoking any of the card's delegates.
    fn dynamic_buildable(
        &self,
        _: &BattleController,
        _: i32,
        _: crate::stage::GridPosition,
        _: u8,
        _: bool,
    ) -> bool {
        true
    }
    /// A veto here precedes even clearing occupants (26DB8A4, 26DF110).
    fn exclude_predefined(&self, _: &mut BattleController, _: usize) -> bool {
        false
    }
    fn check_occupation(
        &self,
        _: &BattleController,
        _: crate::stage::GridPosition,
        _: u8,
        _: bool,
        _: (super::PlayerSide, u32),
    ) -> Option<bool> {
        None
    }
    fn allow_none_buildable_type(
        &self,
        _: &BattleController,
        _: crate::stage::GridPosition,
    ) -> bool {
        false
    }
    fn bound_tiles(
        &self,
        b: &BattleController,
        at: crate::stage::GridPosition,
    ) -> Vec<crate::stage::GridPosition> {
        // Tile.Init 2986E70 registers non-empty keys in creation order.
        let Some(key) = b.tile(at).board.text("tile_bind").filter(|k| !k.is_empty()) else {
            return vec![];
        };
        let group: Vec<_> = b
            .all_tiles()
            .filter(|&g| b.tile(g).board.text("tile_bind") == Some(key))
            .collect();
        if group.len() < 2 { vec![] } else { group }
    }
    fn release_discard_card(&self, _: &mut BattleController, _: &str) -> bool {
        false
    }
    fn resource_stock(&self, _: &BattleController, _: &str) -> Option<i32> {
        None
    }
    fn drop_item(&self, _: &mut BattleController, _: InstanceId) {}
    fn exclude_from_tile_reset(&self, _: &mut BattleController, _: InstanceId, _: bool) {}
    fn tile_rally(&self, b: &mut BattleController, id: InstanceId, active: bool) {
        b.terrain_crossing(b.grid(id), id, active);
    }
    fn tile_category_changed(&self, _: &mut BattleController, _: InstanceId) {}
    fn tile_change(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: crate::stage::GridPosition,
        _: bool,
    ) {
    }
    fn on_character_respawn_failed(
        &self,
        b: &mut BattleController,
        c: super::CardRef,
        data: usize,
    ) {
        b.respawn_failed(c, data);
    }
    fn on_predefined_character_located(&self, _: &mut BattleController, _: InstanceId) {}
    /// Init (0x26D1524), which may change the seed of the battle before anything reads it.
    fn init(&self, _: &mut BattleController, _random_seed: &mut i32) {}
    fn preprocess_level_data(
        &self,
        _: &mut std::borrow::Cow<'_, serde_json::Value>,
        _: &crate::stage::BattleInput<'_>,
    ) {
    }
    fn preprocess_rune_input(&self, _: &mut Vec<serde_json::Value>) {}
    fn preprocess_rune_data(&self, _: &mut crate::stage::rune::Rules) {}
    fn postprocess_level_options(&self, _: &mut crate::stage::rune::Rules, _: &mut i32) {}
    fn postprocess_rune_extra_data(
        &self,
        _: &mut crate::stage::rune::Rules,
        _: &mut crate::stage::effects::Effects,
    ) {
    }
    fn postprocess_map(&self, _: &mut crate::stage::map::TileMap) {}
    fn preprocess_player_data(&self, _: &mut BattleController) {}
    fn gather_env_systems(&self, _: &mut BattleController) -> Vec<Arc<crate::stage::effects::Env>> {
        vec![]
    }
    fn gather_global_buffs(
        &self,
        _: &mut BattleController,
    ) -> Vec<Arc<crate::stage::effects::Global>> {
        vec![]
    }
    fn fetch_env_system_meta_data(
        &self,
        _: &BattleController,
        _: &str,
    ) -> Option<super::Blackboard> {
        None
    }
    fn on_post_init(&self, _: &mut BattleController) {}
    fn need_preprocess_predefined(&self) -> bool {
        false
    }
    fn global_buff_extra(
        &self,
        _: &mut BattleController,
        _: &crate::stage::effects::Global,
        _: &mut Option<super::Blackboard>,
    ) {
    }
    fn enable_global_buff_extra_data(&self) -> bool {
        false
    }
    fn hook_max_units(&self) -> usize {
        512
    }

    /// OnImportantRandomReset (0x26D8330), after `randomImp` has begun anew. It may replace it.
    fn on_important_random_reset(&self, _seed: i32, _random: &mut LegacyRandom) {}

    /// OnMapRandomReset (0x2965FE8), the same for the stream of the map.
    fn on_map_random_reset(&self, _seed: i32, _random: &mut LegacyRandom) {}

    /// IgnoreFixedPlayTimeStatistics (0x26D9404): whether this frame does not count as time of the
    /// player. By default it does while no dialog shows, and loading admits none.
    fn ignore_fixed_play_time_statistics(&self, battle: &BattleController) -> bool {
        battle.dialog_playing()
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

    /// GetPlayerSideOnMap 2D93818: whose an enemy is on `tile`.
    fn player_side_on_map(
        &self,
        battle: &BattleController,
        _enemy: InstanceId,
        tile: GridPosition,
    ) -> super::PlayerSide {
        battle.tile(tile).layer
    }

    /// Whether FetchValidMapGrids (0x2D9364C) has `tile`, or has no limit at all: where an enemy that is
    /// pushed can be.
    fn is_grid_valid(&self, _battle: &BattleController, _tile: GridPosition) -> bool {
        true
    }

    /// Driver callbacks installed at initialization; the manual driver calls OnTick directly.
    fn bind_driver(
        &self,
        _: &mut BattleController,
        _: fn(&mut BattleController, bool, bool),
        _: fn(&mut BattleController),
        _: fn(&BattleController, PlayerSide) -> super::battle::finish::Evaluation,
        _: SetRuneRuntimeEnabled,
    ) {
    }
    fn install_modules(&self, _: &mut BattleController, _: fn(&mut BattleController, Tail)) {}
    fn common_ready(&self, _: &mut BattleController) {}
    fn start_game(&self, b: &mut BattleController, start: fn(&mut BattleController)) {
        start(b);
    }
    /// FixedUpdate passes the step to the mode. ManualFrameTick calls the step directly.
    fn tick(&self, b: &mut BattleController, tick: fn(&mut BattleController)) {
        if !self.allow_manual_tick(b) {
            tick(b);
        }
    }
    fn allow_manual_tick(&self, _: &BattleController) -> bool {
        true
    }
    fn tile_event(&self, _: &mut BattleController, _: GridPosition, _: ModuleEvent) {}
    fn game_over_animation(&self, _: &mut BattleController, _: InstanceId) {}
    fn log_character(&self, _: &mut BattleController, _: InstanceId) {}
    fn release_bgm(&self, _: &mut BattleController) {}
    fn complete_rank(&self, b: &BattleController) -> super::battle::finish::Rank {
        b.default_rank()
    }
    fn enable_pause(&self, _: &BattleController) -> bool {
        true
    }
    fn always_win(&self, _: &BattleController) -> bool {
        false
    }
    fn hook_finish_audio(&self, _: &mut BattleController) -> bool {
        false
    }
    fn finish_audio(&self, _: &mut BattleController, _: GameResult) {}
    fn on_game_over(&self, _: &mut BattleController, _: &mut GameResult) {}
    fn finish_game(
        &self,
        b: &mut BattleController,
        execute: Execute,
        result: GameResult,
        silent: bool,
    ) {
        execute(b, result, silent);
    }
    fn on_unit_registered(&self, _: &mut BattleController, _: InstanceId) {}
    fn on_unit_unregistered(&self, _: &mut BattleController, _: InstanceId) {}
    fn on_any_enemy_die(&self, _: &mut BattleController, _: InstanceId) {}
    fn sub_schedulers(&self, _: &mut BattleController) -> Vec<Input> {
        vec![]
    }
    fn schedule_parts(&self) -> (&'static str, &'static str, &'static [&'static str]) {
        (
            "DefaultSchedulerPreprocessor",
            "DefaultWaveHandler",
            &["DialogController"],
        )
    }
    fn preprocessor(&self, b: &mut BattleController) -> Preprocess {
        b.stage().schedule.pre
    }
    fn sub_preprocessor(&self, b: &mut BattleController, _: Sid) -> Preprocess {
        b.stage().schedule.pre
    }
    fn preprocess_level(&self, _: &mut BattleController, _: &mut Input) {}
    fn wave_handler(&self, b: &mut BattleController, _: Sid) -> &'static dyn WaveHandler {
        b.stage().schedule.handler
    }
    fn wave_plugins(&self, b: &mut BattleController) -> Vec<Arc<dyn WavePlugin>> {
        b.stage().schedule.plugins.clone()
    }
    fn scheduler_completed(
        &self,
        _: &mut BattleController,
        _: fn(&mut BattleController, Sid, Tail),
    ) -> Option<Completed> {
        None
    }
    fn do_default_schedule(&self) -> bool {
        true
    }
    fn hook_get_next_wave(&self, _: &mut BattleController) -> bool {
        false
    }
    fn next_wave(&self, _: &mut BattleController) -> Option<usize> {
        None
    }
    fn on_wave_will_start(&self, _: &mut BattleController, _: &WaveRef) {}
    fn on_wave_will_finish(&self, _: &mut BattleController, _: &WaveRef) {}
    fn wave_not_finished(&self, _: &mut BattleController, _: bool) -> Option<bool> {
        None
    }
    fn complete_progress(&self, b: &BattleController) -> f32 {
        b.scheduler(b.current_sid()).progress()
    }
    fn animation_level(&self, _: &BattleController, _key: &str) -> Option<i32> {
        None
    }
    fn aircraft_position(&self, _: &BattleController) -> Option<[f32; 3]> {
        None
    }
    fn environment_route(
        &self,
        _: &BattleController,
        _: &str,
    ) -> Option<crate::stage::route::RouteRef> {
        None
    }
    fn kind(&self) -> i32 {
        0
    }
    /// 334C47C: None for the ordinary rule, false for a protected wave, true for tracking all.
    fn finish_wave_policy(&self, _: &BattleController) -> Option<bool> {
        None
    }
    fn multi_layer(&self) -> bool {
        false
    }
    // DynamicConfig.useRecycleToFinishScheduler 5C973E0, also true in N1/N2.
    fn recycle_to_finish(&self) -> bool {
        true
    }
    fn allocate_enemy(&self, b: &mut BattleController, _: &str) -> Option<InstanceId> {
        Some(b.allocate(PlayerSide::Default, None))
    }
    fn preprocess_enemy(&self, _: &mut BattleController, _: InstanceId, _: &mut EnemyEntry) {}
    fn temporary_tile(
        &self,
        _: &BattleController,
        _: InstanceId,
        last: Option<GridPosition>,
    ) -> Option<GridPosition> {
        last
    }
    fn critical_alert(&self, _: &mut BattleController, key: &str) {
        eprintln!("Enemy spawn failed: {key}");
    }
    fn boss_waves<'a>(&'a self, _: &'a BattleController) -> Option<(i32, &'a [i32])> {
        None
    }
    fn track_boss_recycle(&self, _: &mut BattleController, _: InstanceId, _: i32) {}
    fn parse_battle_events(&self, b: &mut BattleController, a: &ActionRef, done: Option<Done>) {
        if let Some(done) = done {
            done(b, a.clone());
        }
    }
    fn has_dialog(&self, b: &mut BattleController, _: Sid, before: bool) -> bool {
        b.wave_dialog(before).is_some()
    }
    fn start_wave_dialog(&self, b: &mut BattleController, _: Sid, before: bool) -> bool {
        b.wave_dialog(before).is_some_and(|key| b.start_dialog(key))
    }
    fn custom_music(&self, _: &mut BattleController, _: Option<Arc<str>>) {}
    fn sandbox_presets(&self) -> bool {
        false
    }
    fn on_spawn_summoned_enemy(&self, _: &mut BattleController) {}
    fn on_summoned_enemy_spawned(
        &self,
        _: &mut BattleController,
        _: Option<InstanceId>,
        _: InstanceId,
    ) {
    }
    fn on_spawn_summoned_enemy_finished(&self, _: &mut BattleController) {}
    fn on_enemy_finished(&self, _: &mut BattleController, _: InstanceId, _: Reason) {}
    fn on_enemy_reach_exit(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        _: Option<GridPosition>,
    ) {
        b.modify_life_point(
            Some(id),
            -b.enemy(id).data.life_reduction,
            PlayerSide::Default,
            true,
        );
    }
    fn hook_exit_audio(&self, _: &mut BattleController, _: InstanceId) -> bool {
        false
    }
    fn exit_audio(&self, _: &mut BattleController, _: InstanceId) {}
    fn on_modify_life_point(&self, _: &mut BattleController, _: &mut Modifier) {}
    fn remote_cooperation(&self) -> bool {
        false
    }
    /// OnPlayerLifeToZero (0x2D92FF8), at once when no life point is left.
    fn on_player_life_to_zero(&self, battle: &mut BattleController, side: PlayerSide) {
        if crate::parts::mode::life_zero(battle, side) {
            return;
        }
        battle.finish_game(GameResult::Lose, false, None);
    }

    /// FinalSchedule (0x2A3A184), after the last wave.
    fn final_schedule(&self, _: &mut BattleController, _: Sid) -> Routine {
        Routine::new(|_| Step::Done)
    }

    /// DestroyEntity 2D8DF58. Overrides may consume the request or change the unit before sampling its delay.
    fn destroy_entity(&self, b: &mut BattleController, id: InstanceId, reason: Reason) {
        b.destroy_entity(id, reason);
    }

    /// GameNotFinishCondition (0x2A35EC8): what else keeps the battle from being won once no enemy
    /// is left.
    fn game_not_finish_condition(&self, _battle: &mut BattleController) -> bool {
        false
    }
}

/// DefaultGameMode (cs 543573).
pub(crate) struct DefaultGameMode;

impl GameMode for DefaultGameMode {}

#[test]
fn a_game_mode_decides_the_streams_and_which_time_counts_for_the_player() {
    use super::{Fp, UserTime};
    use std::sync::Arc;
    struct Mode;
    impl GameMode for Mode {
        fn init(&self, _: &mut BattleController, random_seed: &mut i32) {
            assert_eq!(*random_seed, 5);
            *random_seed = 1;
        }
        fn on_important_random_reset(&self, seed: i32, random: &mut LegacyRandom) {
            assert_eq!(seed, 1);
            *random = LegacyRandom::new(0);
        }
        fn ignore_fixed_play_time_statistics(&self, battle: &BattleController) -> bool {
            matches!(battle.fixed_frame_cnt(), 2 | 3)
        }
    }
    let mut controller = BattleController::with_game_mode(Arc::new(Mode), 5, 0);
    controller.reset_streams();
    assert_eq!(controller.random_imp().next(), 1_976_681_210);
    assert_eq!(
        controller.random_trivial().next(),
        LegacyRandom::new(1).next()
    );
    let mut times = Vec::new();
    for _ in 0..4 {
        controller.on_tick(|_, _| {});
        times.push(controller.user_fixed_play_time());
    }
    let steps = |count| UserTime(controller.delta_play_time_fp() * Fp::from(count));
    assert_eq!(times, [1, 1, 1, 2].map(steps));
    assert_eq!(controller.fixed_play_time().raw_value(), 4 * 143_165_440);
}
