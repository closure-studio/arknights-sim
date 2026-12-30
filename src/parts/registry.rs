//! What reads each class that the data names: a table for each kind of part, with one line for each
//! part. A class without a line is a missing part.
use super::ability::read as ability;
use super::ability::read::Entry::{Buff, Plain as Ability, Scaled};
use super::node::NodeReader;
use super::node::buff::{clear_all_buffs, create_buff, finish_buff, finish_derived_buff};
use super::node::calculation::{EnemyKey, enemy_key};
use super::node::change::{
    override_range, overwrite_raw, reset_timers, set_modifier, set_priority, set_resistance,
    set_time, stack_limit, trigger_buffs,
};
use super::node::element::{
    element_damage, element_heal, reduce_break, set_max_es, set_max_minus_hp,
};
use super::node::finish::{
    finish_buffs, finish_buffs_by_source, finish_derived_by_id, finish_flagged, finish_one,
    finish_resistable,
};
use super::node::flow::{
    always_next, check_blocked, check_mode, if_else, if_not, if_target, verify_target,
};
use super::node::modifier::{
    aoe_damage, atk_scale_up, block_damage, check_key, consume, damage_scale, evade, heal,
    is_consumer, modify_sp,
};
use super::node::palsy;
use super::node::player::{
    add_temp_life_point, modify_character_limit, modify_cost, modify_life_point, modify_max_cost,
};
use super::node::projectile::{emit, finish_managed, from_managed, from_projectile};
use super::node::query::{assign_board, assign_count, check_contains, filter_by_stack};
use super::node::unit::{CharacterAction, on_character};
use super::node::unit::{
    clear_sp, enemy_fall_down, instant_kill, interrupt_skill, knockback, reborn, set_disappear,
    sp_show_buff, switch_mode, switch_side, trigger_ability,
};
use super::projectile::read::ShotPart::{Acts, Bounces, Shaped, Shown};
use super::projectile::read::{self as projectile, ShotPart};
use super::schedule::{BossRush, DefaultWaves, Dialog, boss_groups, random_groups};
pub(crate) const GLOBAL_BUFFS: &[(&str, super::global::Reader)] = &[
    ("GlobalBuff", |_| {
        Ok(std::sync::Arc::new(super::global::Ordinary))
    }),
    ("DynamicGlobalBuff", super::global::dynamic),
    ("CooperateCommonGlobalBuff", super::global::cooperation),
];
use super::env;
pub(crate) const ENV_MANAGERS: &[(&str, env::ManagerReader)] = &[
    ("Mainline12SightManager", env::sight_manager),
    ("Mainline15PrtsManager", env::prts),
    ("Mainline17Manager", env::mainline17::read),
    ("Mainline16Manager", env::shadow::read),
    ("TileMarkManager", env::marks),
    ("FeverSystemManager", env::fever),
    ("OxiFireRainSlotManager", env::rain),
    ("EmitGameEventManager", env::events),
    ("UnitBornFinishManager", env::births),
    ("DummyBornFinishManager", env::dummy_births),
    ("Act41SideManager", env::view::sight),
    ("PollutedAreaManager", env::pollute::pollution),
    ("Act29SideManager", env::music::music),
    ("Act27SideBattleManager", env::paint::paint),
    ("Act33SideManager", env::rope::ropes),
    ("Act38SideBattleManager", env::carnival::read),
    ("Act35SideBattleManager", env::gems::gems),
    ("Act42SideBattleManager", env::sleep),
    ("Act55SideManager", env::trench::read),
];
pub(crate) const ENV_EXECUTORS: &[(&str, env::ExecutorReader)] = &[
    ("EnvTileInfoMaker", env::maker),
    ("EnvToEmitBranch", env::branch),
    ("EnvActionToGlobal", env::global_actions),
    ("EnvActionToTile", env::tile_actions),
    ("EnvActionToUnit", env::unit_actions),
    ("EnvActionToUnitOnTile", env::on_tile),
    ("EnvEnableBuffToTargetsOnTile", env::buff_tiles),
    ("EnvRegisterViewHitRange", env::view::register),
];
pub(crate) const VISUAL_ENV: &[&str] = &[
    "UnitHudPluginManager",
    "EnvFeverDuckingMusic",
    // 280825C / 2808380: scene meshes only, released on destroy.
    "EnvSceneEffectCoverTiles",
    "EnvAudioSignalToTile",
    "EnvLineCoverTiles", // 280596C / 2805A90: only RangeLineEffectHandler.
    "EnvEffectToTile",
    // 2805E10
    "EnvPolluteTileExecutor",
];
use super::target::range::{self, RangeReader};
use super::target::selector::{self, SelectorReader};
use super::target::trigger::{self, TriggerReader};
use super::target::validator::{self, ValidatorReader};
use super::target::{sort, tile};
use crate::engine::{BattleController, InstanceId, Reference, Sort, TileFilter, Weights};
use crate::engine::{
    DefaultGameMode, GameMode,
    scheduler::{Preprocess, WaveHandler, WavePlugin},
};

type Factory<T> = fn() -> std::sync::Arc<T>;
pub(crate) const MODES: &[(i32, Factory<dyn GameMode>)] = &[
    (0, || std::sync::Arc::new(DefaultGameMode)),
    (5, || std::sync::Arc::new(BossRush)),
];
pub(crate) const PREPROCESSORS: &[(&str, Preprocess)] = &[
    ("BossRushSchedulerPreprocessor", |b, waves, _| {
        boss_groups(b, waves)
    }),
    ("DefaultSchedulerPreprocessor", |_, _, _| {}),
    ("RandomGroupSchedulerPreprocessor", |b, waves, _| {
        random_groups(b, waves)
    }),
];
pub(crate) const HANDLERS: &[(&str, &dyn WaveHandler)] = &[
    ("DefaultWaveHandler", &DefaultWaves),
    ("BossrushGameModeWaveHandler", &BossRush),
];
pub(crate) const PLUGINS: &[(&str, Factory<dyn WavePlugin>)] =
    &[("DialogController", || std::sync::Arc::new(Dialog))];

use super::enemy::skill as enemy;
use super::node::{card as card_node, card_buff, effect, live, schedule, summon};
use super::{card, checkpoint as cp, controller, schedule as action, skill, talent, tile as build};
use crate::entity::card::{CardClass, Policy};
use crate::stage::route::CheckpointData;
use card::modifier as pass;
use std::sync::Arc;

// 2784C7C: deck constructors are not serialized components.
pub(super) const CARDS: &[(&str, CardClass)] = &[
    (
        "CharacterCard",
        CardClass {
            policy: |_| Policy::Unique,
            price: card::operator_price,
        },
    ),
    (
        "TokenCard",
        CardClass {
            policy: |token| token.unwrap().policy,
            price: |card, _, _, _| card.snapshot.int(crate::entity::Attribute::Cost),
        },
    ),
];
pub(super) const CARD_MODIFIERS: &[(&str, [Option<pass::Pass>; 3])] = &[
    ("RuntimeCostModifier", [Some(pass::cost), None, None]),
    (
        "RuntimeRespawnTimeModifier",
        [
            Some(pass::period),
            Some(pass::scale_period),
            Some(pass::bound_period),
        ],
    ),
    (
        "RemainingRespawnTimeModifier",
        [Some(pass::remaining), Some(pass::scale_remaining), None],
    ),
    ("MiscSettingModifier", [Some(pass::settings), None, None]),
];
pub(crate) const BUILD_CONDITIONS: &[(&str, build::Reader)] = &[
    ("FilterByTileOption", build::tile_option),
    ("FilterByTileEnemy", build::no_enemies),
    ("FilterByTileBlackboard", build::board),
    ("OverlapCharacterCondition", build::overlap),
    ("CloseToAdvancedMaskTile", build::adjacent),
    ("MlyssWtrmanCondition", |_| Some(Arc::new(build::Water))),
    ("Kalts2TokenBuildCondition", |_| {
        Some(Arc::new(build::LinkedToken))
    }),
];
pub(super) const CHECKPOINTS: &[(i32, &dyn cp::CheckpointClass)] = &[
    (0, &cp::Move),
    (1, &cp::WaitForSeconds),
    (2, &cp::WaitForPlayTime),
    (3, &cp::WaitForSchedule { fragment: true }),
    (4, &cp::WaitForSchedule { fragment: false }),
    (5, &cp::Disappear),
    (CheckpointData::APPEAR_AT_POS, &cp::AppearAtPos),
    (7, &cp::Alert),
    (8, &cp::PatrolMove),
    (9, &cp::WaitBossWave),
    (10, &cp::MapOffsetMove),
];
// 2A2E364: ActionType.EMPTY (13) has no executor.
pub(crate) const EXECUTORS: &[crate::engine::scheduler::Execute] = &[
    action::spawn,
    action::preview,
    action::story,
    action::story,
    action::music,
    action::info,
    action::activate,
    action::opera,
    action::trigger,
    action::parse,
    action::withdraw,
    action::dialog,
    action::show,
];

pub(crate) const SKILLS: &[(&str, skill::Reader)] = &[
    ("CastSkill", skill::cast),
    ("CastTokenSkill", skill::token),
    ("CastSkillWithCost", skill::cost),
    ("RetriggerableCastSkillWithCost", skill::retrigger),
    ("CastSkillWithLimitTimes", skill::ammo),
    ("BurstCastSkill", skill::burst),
    ("CastSkillWithSuspendable", skill::suspend),
    ("AutoCastablePassiveSkill", skill::auto_passive),
    ("PassiveSkill", skill::passive),
    ("AppearSkill", skill::appear),
    ("MultiAppearSkill", skill::multi_appear),
    ("AttachOrDetachSkill", skill::attach),
    ("ToggleSkill", skill::toggle),
    ("ToggleSkillWithEndAnimation", skill::end_toggle),
    ("NothinAdvancedToggleSkill", skill::advanced_toggle),
    ("NextAtkAdditionSkill", skill::addition),
    ("ReplacementSkill", skill::replace),
    ("ReplacementSkillFixed", skill::fixed),
];
use skill::BehaviourReader::{Plain, Singles, Stages};
pub(crate) const SKILL_BEHAVIOURS: &[(&str, skill::BehaviourReader)] = &[
    ("OxiFireRainSlotBehaviour", Plain(skill::fire_rain)),
    (
        "FeverCommonBehaviour",
        skill::BehaviourReader::Validated(skill::fever),
    ),
    ("CardBuffWithSkill", Plain(card::managed::skill)),
    ("BuffDuringSkill", Plain(skill::during)),
    ("BuffAfterSkill", Plain(skill::after)),
    ("SkillSubTalents", Plain(skill::subtalents)),
    (
        "SkillProgressHooker",
        Singles(skill::progress, &["_restoreSkillBuff", "_endSkillBuff"]),
    ),
    (
        "ChantBeforeSkill",
        Stages(
            skill::chant,
            [
                "_buffsWhenStartChant",
                "_buffsWhenMainChantEnd",
                "_buffsWhenExtraChantEnd",
            ],
        ),
    ),
    (
        "ChantWithProjectileBeforeSkill",
        Stages(
            skill::projectile_chant,
            [
                "_buffsWhenStartChant",
                "_buffsWhenMainChantEnd",
                "_buffsWhenExtraChantEnd",
            ],
        ),
    ),
    ("ModifySpDataAfterSkillCast", Plain(skill::modify_sp)),
    ("ReadySkillEffect", Plain(skill::ready)),
];
macro_rules! talents {
    ($(($name:literal, $read:path $(,)?),)*) => {
        pub(crate) const TALENTS: &[(&str, talent::Reader)] = &[
            $(($name, |d, _| $read(d)),)*
            ("RebornTalent", talent::reborn),
            ("ManualTriggerRebornTalent", talent::manual),
        ];
    };
}
talents! {
    ("Talent", talent::ordinary),
    ("MarblesPhysicalTalent", talent::physical),
    // 2A827A4 retains a HUD reference; 2A7D920 changes only the card avatar.
    ("RallyPointRebornTalent", talent::ordinary),
    ("DeckTalentToModifyCardData", card::avatar),
    ("DeckTalentToAddMaxCost", card::initial),
    ("DeckTalentToModifyRespawnMaxMultiplier", card::scale),
    ("DeckTalentToAddCardCost", card::cost),
    ("DeckTalentToAddMinCostWithBuff", card::minimum),
    ("DeckManagedCardBuffTalent", card::managed::talent),
    ("DeckBuffTalent", card::buffs),
    ("DeckTalentToModifyHealScaleByCost", card::heal),
    ("DecklikeRuntimeCostTalent", card::runtime),
    ("PeriodModifySharedDataBbTalent", card::hold::periodic),
    ("Thorn2CardTalent", card::hold::thorn),
    (
        "TokenCardBuffConditionAvailableTalent",
        card::hold::available,
    ),
    ("DeckMiscTalent", card::misc),
    ("DeckTakeExtraEnemyTalent", card::extra_enemies),
    ("SkillInfluencedTalent", talent::influenced),
    ("TraitTalent", talent::modify_trait),
    ("ConstrainedTalent", talent::ordinary),
    ("SkillSyncedTalent", talent::synced),
    ("AppearTalent", talent::appear),
    ("AppearSyncedTalent", talent::presence),
    ("SilenceableTalent", talent::silence),
    ("SandboxHudPluginTalent", talent::sandbox_hud),
    // 2A8BA50/BB54 only subscribes the HUD plugin, without changing SP.
    ("HlslpSpHudPluginTalent", talent::sandbox_hud),
    ("FootBallHudPluginTalent", super::unit::bar),
    ("ProbAdditionNextAtkTalent", talent::addition),
    ("ProbReplaceNextAtkTalent", talent::replace),
}

// The shipped-component test needs the skill names, not a second dispatch table.
macro_rules! nodes {
    (skills { $($name:literal => $read:ident,)* } $($other:tt)*) => {
        #[cfg(test)]
        pub(crate) const SKILL_NODE_NAMES: &[&str] = &[$($name,)*];
        /// `Torappu.Battle.Action.Nodes+<class>` with an optional assembly name.
        pub(crate) const NODES: &[(&str, NodeReader)] = &[
            $(($name, super::node::skill::$read),)*
            $($other)*
        ];
    };
}

nodes! {
    skills {
        "AmmoSkillCountModifier" => ammo,
        "AssignEnemyMoveDistIntoBlackboard" => distance,
        "AssignEnemyMoveSpeedByTotalDistIntoBlackboard" => speed,
        "AssignSkillProgressToSharedBlackboard" => assign_progress,
        "CheckIfDamageHasSharedFlags" => shared,
        "CheckTargetSkillDurationType" => duration,
        "CheckUnitInRebornState" => in_reborn,
        "ForceEnterSkillOverloadProgress" => overload,
        "ForceHideSkillRangeToShow" => hide_range,
        "LockCharacterSkillProgress" => lock,
        "MarkCurrentHpRatio" => mark,
        "ModifyCharacterSkillAbilityBlackboard" => modify_board,
        "ModifySpData" => modify_data,
        "RestoreCharacterSkillStates" => restore,
        "SetCastSkillManualTriggerOnly" => manual,
        "SetMultiAppearSkillPendingToCast" => pending,
        "SetSkillCastWithNoSp" => free,
        "SwitchSkillRangeIdModeIndex" => range,
        "SwitchToRebornState" => reborn,
        "TriggerAutoSkill" => auto,
        "TriggerNightmareWake" => wake,
        "TriggerSkill" => trigger,
        "TriggerTokenSkill" => token,
        "UnlockCharacterSkillProgress" => unlock,
        "UpdateCharSkillSelectorByBlackboard" => selector,
    }
    ("AOEDamage", aoe_damage),
    ("AddGameFinishBlockerByKey",|o,_|schedule::block(o,true)),
    ("RemoveGameFinishBlockerByKey",|o,_|schedule::block(o,false)),
    ("FinishGame",schedule::finish),
    ("WinGame",schedule::win),
    ("ActivePredifinedInst",schedule::activate),
    ("SummonEnemiesFollowMyRoute",|o,s| summon::follow(o,s,false)),
    ("SummonEnemiesFollowMyRouteWithBuff",|o,s| summon::follow(o,s,true)),
    ("SummonEnemiesFollowBranchRoute",|o,s| schedule::summon(o,s,false)),
    ("SurvivalSummonEnemiesFollowBranchRoute",|o,s| schedule::summon(o,s,true)),
    ("SummonEnemiesOnTargetTile",|o,s| summon::tile(o,s,false)),
    ("SummonEnemyWithRuntimeRoute", summon::runtime),
    ("SpawnTokenByIdUseAbilitySelector", summon::on_found_tiles),
    ("SpawnTokenInCharacterRangeById", summon::in_character_range),
    ("SummonEnemyOnTargetTileWithRuntimeRoute",|o,s| summon::tile(o,s,true)),
    ("SummonTrackingEnemyWithFixedDirection",summon::fixed),
    ("MoveNextLevelBranch",schedule::next),
    ("PickRandomBranchPhase",schedule::random),
    ("SkipCurrentBranchWave",schedule::skip),
    ("ModifyRuntimeRouteUseBranchRoute",schedule::route),
    ("FinishCurrentWave",schedule::wave),
    ("TrackEnemyInLaterWave",schedule::later),
    ("ReleaseEnemyFromCurrentWave",schedule::release),
    ("MarkEnemyKilledAndUnharmful",schedule::mark),
    ("AddTempLifePoint", add_temp_life_point),
    ("Dice",super::node::condition::dice),
    ("DicePRD",live::prd),
    ("StartTimeline", |o, _| live::timeline(o, true)),
    ("ConsumeTimeline", |o, _| live::timeline(o, false)),
    ("CheckCost",live::cost),
    ("CheckCurrentLevelProgressRatio",live::progress),
    ("SandboxCheckHasResource",live::resource),
    ("SandboxIsPlacedItem",live::placed),
    ("CreateEffect",effect::create),
    ("CreateEffectHookProjectileEffect",effect::hook_projectile),
    ("CreateEffectOnProjectile",effect::projectile),
    ("CreateLineEffect",effect::line),
    ("ShakeCamera", effect::shake),
    ("CreateEffectToSurroundingTiles",effect::surrounding),
    ("CreateTileEffect",effect::tile),
    ("FinishSpecifiedTileHoldingEffect",effect::finish),
    ("RewriteTileOptions",live::rewrite),
    ("Main16CheckTargetInShadowStateTile", super::node::envs::shadow::check),
    ("Main16ChangeTileShadowViaRange", super::node::envs::shadow::change),
    ("SwitchDynamicBuffTileModeInRange",super::node::tile_range::switch),
    ("CreateTileEffectInRange",super::node::tile_range::effect),
    ("RewriteTileOptionsInRange",super::node::tile_range::rewrite),
    ("CheckDynamicBuffTileModeInEnum",live::tile_mode),
    ("SwitchDynamicBuffTileMode",live::switch),
    ("TriggerTileInRange",live::trigger),
    ("AddGlobalBlackboard",super::node::level::add),
    ("RemoveGlobalBlackboard",super::node::level::remove),
    ("AssignGlobalBlackboardToBlackboard",super::node::level::copy),
    ("FilterByGlobalBlackboard",super::node::level::compare),
    ("AssignGlobalBuffBlackboardToBB",super::node::signals::assign),
    ("GainToken",super::node::signals::gain),
    ("BattleEventCenterEmitPluginEvt",super::node::signals::plugin),
    ("ForceSetBattleSpeedLevel",super::node::signals::speed),
    ("RegisterMagicCircuitRoute",super::node::level::register),
    ("UnregisterMagicCircuitRoute",super::node::level::unregister),
    ("RefreshMagicCircuitRoute",super::node::level::refresh),
    ("RemoveGlobalBuffByAlias",super::node::level::alias),
    ("EnsureFeverSystem",super::node::level::ensure_fever),
    ("AddFeverBySourceIfNotFull",super::node::level::add_fever),
    ("TryActiveFeverIfFull",super::node::level::start_fever),
    ("IsInFever",super::node::level::in_fever),
    ("IsFeverFull",super::node::level::full_fever),
    ("CheckOxiFireRainSlot",super::node::level::fire_rain),
    ("FilterGameMode",super::node::level::mode),
    ("CheckConatinsMapTags",super::node::level::tags),
    ("SetRuntimeMapTag",super::node::level::set_tag),
    ("CheckContainsEnvSystem",super::node::level::has_env),
    ("TriggerEnvSystem",super::node::level::trigger_env),
    ("RefreshTimedTileLease", super::node::lease::refresh),
    ("CreateNoSourceBuff", super::node::envs::no_source),
    ("CreateFirewallVulnerabilityButton", super::node::envs::firewall),
    ("IsRallyPoint", super::node::envs::rally_point),
    ("Act27sideAddTilesToEnemySideBlackList", super::node::envs::bar_paint),
    ("Act27sideModifyAllAllyTileCachedSideType", super::node::envs::turn_paint),
    ("Act27sideModifyTileCachedSideType", super::node::envs::paint),
    ("Act29SideCheckCurrentAudioType", super::node::envs::music_is),
    ("Act29SideSwitchCurretnAudioType", super::node::envs::switch_music),
    ("Act31SideAddAreaPollute", super::node::envs::pollute),
    ("Act31SideDeathPolluteTile", super::node::unit::death_pollution),
    ("Act31SideAssignAreaPolluteValueToBB", super::node::envs::assign_pollution),
    ("Act31SideCheckInPolluteArea", super::node::envs::in_pollution),
    ("Act31SideCheckRootTilePolluteValue", super::node::envs::compare_pollution),
    ("Act31SideCheckTileInWaterArea", super::node::envs::in_water),
    ("Act31SidePurifyAreaPollute", super::node::envs::pollute_area),
    ("Act31SideTriggerRebuildAreas", super::node::envs::rebuild_areas),
    ("Act33SideFilterByTargetRopeCnt", super::node::envs::rope_count),
    ("Act33SideCollectCharactersWithRope", super::node::envs::collect_rope),
    ("Act33SideBurnCharactersWithRope", super::node::envs::burn_rope),
    ("Act35SideAssignGemsCountToBlackboard", super::node::envs::count_gems),
    ("Act35SideCheckIfOnGemsTile", super::node::envs::on_gem),
    ("Act35SideCheckNotOnExcludedTile", super::node::envs::off_barred_tiles),
    ("Act35SideEliminateGems", super::node::envs::raze_gems),
    ("Act35SideSummonGems", super::node::envs::plant_gem),
    ("Act35SideSummonGemsInFourDirections", super::node::envs::plant_cross),
    ("Act35SideSummonGemsInRange", super::node::envs::plant_range),
    ("Act35SideSummonLinkGem", super::node::envs::plant_link),
    ("RaiseDialogue",super::node::level::signal),
    ("Act44SideGainGrade",super::node::level::grade),
    ("AlwaysExecuteNodeList", super::node::flow::always_execute),
    ("AlwaysNext", always_next),
    ("Empty", super::node::flow::empty),
    ("ModifyDamageType", super::node::impact::weak::modify),
    ("WeakDamage", super::node::impact::weak::weak),
    ("ApplyElementHeal", element_heal),
    ("FixedValueElementHeal", super::node::element::fixed_element_heal),
    ("ApplyElementDamage", super::node::element::apply_element_damage),
    ("ApplyElementDamageBasedOnDamageValue", super::node::element::based_on_damage),
    ("ApplyFixedElementDamage", element_damage),
    ("AssignBuffBlackboard", assign_board),
    ("AssignBuffBlackboardFromOthers",super::node::query::from_others),
    ("AssignBuffBlackboardFromAbility", super::node::query::from_ability),
    ("CheckBuffRemainingTime", super::node::condition::remaining_time),
    ("CheckBuffAttributeModifierChanged", super::node::query::terms_changed),
    ("AddBuffBlackboard",super::node::query::add_board),
    ("AssignBuffExistingTimeIntoBlackboard", super::node::values::existing),
    ("AssignBuffCountIntoBlackboard", assign_count),
    ("AssignEntityEsIntoBlackboard", super::node::impact::es),
    ("AssignHpRatioToBB", super::node::calculation::hp),
    ("RecordCurrentHpRatio", super::node::calculation::record_hp),
    ("AtkScaleUp", atk_scale_up),
    ("TargetHpRatioToAtkScale", super::node::modifier::hp_scale),
    ("AssignBBFromProjectile", super::node::buff::from_shot),
    ("AssignBBForProjectile", super::node::buff::to_shot),
    ("AssignDirectionToBB", super::node::spatial::assign_direction),
    ("ApplyCacheAtkDamageByBuffBlackBoardCnt", super::node::modifier::counted_damage),
    ("ApplyCacheAtkDamageFromBuff", super::node::modifier::cached_damage),
    ("CheckTriggerable", super::node::buff::triggerable),
    ("CheckTriggerableBuffsByKeys", super::node::buff::triggerable_keys),
    ("FilterByShieldValue", super::node::modifier::shield),
    ("CheckAbnormalFlag",super::node::condition::abnormal),
    ("CheckAbnormalFlags",super::node::condition::flags),
    ("CheckAbnormalImmune",super::node::condition::immune),
    ("FilterAbilityFamily",super::node::condition::family),
    ("FilterByAbilityFinishReason", palsy::finish_reason),
    ("FilterByAbilityIgnorePalsyInterrupt", palsy::ignores_palsy),
    ("CheckMainBuffId", palsy::main_buff),
    ("CheckAbnormalResistance", palsy::resistance),
    ("CheckBuffAbnormalResistance", palsy::buff_resistance),
    ("DiceByBuffKeys", palsy::dice),
    ("CalculateFeverSpShowBuffRemainingProgress", super::node::r3_w3::skill::fever),
    ("RestartCastSkill", super::node::r3_w3::skill::restart),
    ("CheckCharacterInBornState", super::node::r3_w3::state::born),
    ("CheckCharacterInIdleState", super::node::r3_w3::state::idle),
    ("PlayUnitAnimation", super::node::r3_w3::state::play),
    ("CheckCharSkillAvailable", super::node::r3_w3::state::available),
    ("CheckTileTypeCntInAttackRange", super::node::r3_w3::tiles),
    ("CheckTileCntInAttackRange", super::node::r3_w3::tile_count),
    ("CheckIfTargetGridPosInFrontOfSourceDeployDirection", super::node::r3_w3::front),
    ("AddFearTargetTiles", super::node::r3_w3::fear::add),
    ("RemoveFearTargetTiles", super::node::r3_w3::fear::remove),
    ("ExtendAbilityCooldown", super::node::r3_w3::extend),
    ("CheckSkillIndex",super::node::condition::skill_index),
    ("CheckHasSp",super::node::condition::has_sp),
    ("CheckUnitInAttackState",super::node::condition::attack_state),
    ("HpRatioTrigger",super::node::condition::hp_trigger),
    ("CheckEnemyCountWhenAttackDoCast", super::node::condition::attack_count),
    ("CheckEnemyId",super::node::condition::enemy_id),
    ("FilterId", super::node::condition::filter_id),
    ("RestartAuraAbilityBySideType", super::node::unit::restart_aura),
    ("CheckCharacterGroupTag",super::node::condition::group),
    ("CheckEnemySkillAffecting",super::node::condition::enemy_skill),
    ("FilterTargetWithPlayerSide",super::node::condition::player_side),
    ("IfTargetSide",super::node::condition::side),
    ("DisableEnemyHud", super::node::condition::disable_hud),
    ("EnableShadowController", super::node::condition::shadow),
    ("ChangeAnimatorMeshRenderer", super::node::condition::mesh),
    ("ModifyEnemySpUIFlag",super::node::condition::sp_ui),
    ("CheckEntityDisappeared",super::node::condition::entity_gone),
    ("CheckUnitInDisappearState",super::node::condition::unit_gone),
    ("IfEnemyIsMovingBySelf",super::node::condition::moving),
    ("CheckUnitAlive",super::node::condition::alive),
    ("CheckCanUseAtkOrCbt",super::node::condition::can_attack),
    ("IsCharacter",super::node::condition::character),
    ("IsCharacterOrTokenOrTrap",super::node::condition::character_or_token_or_trap),
    ("CheckEnemyUnbalanced",super::node::condition::unbalanced),
    ("CheckFilterTag",super::node::condition::tag),
    ("CheckTargetProfession",super::node::condition::profession),
    ("BlackboardAdd",super::node::calculation::add),
    ("IsBlackboardZero",super::node::condition::zero),
    ("IsBlackboardEqualWithString",super::node::condition::text),
    ("FilterByExecuteBlackboardValue",super::node::condition::execute_board),
    ("FilterByBlackboardValue",super::node::condition::board),
    ("AssignCurrentBlockNumToBB",super::node::calculation::blocked),
    ("AssignAttributeToBB",super::node::calculation::attribute),
    ("AssignHostAttributeToBB",super::node::calculation::host_attribute),
    ("AssignAttributeRawDataIntoBlackboard",super::node::calculation::raw),
    ("FilterByTargetMassLevel",super::node::condition::mass),
    ("FilterByTargetAttribute",super::node::condition::attribute),
    ("CheckHeightTypeOfCharacterRootTile",super::node::condition::height),
    ("CheckCurrentTileKey",super::node::condition::tile_key),
    ("CheckTargetRootTileInfoMask",super::node::condition::tile_info),
    ("CheckEnemyLevelType", |o, _| super::node::condition::level(o, false)),
    ("CheckEnemyLevelMask", |o, _| super::node::condition::level(o, true)),
    ("CheckEnemyInBornState", super::node::condition::born),
    ("CheckHeightTypeOfRootTile", super::node::condition::root_height),
    ("CheckTargetTokenOrHost", super::node::condition::linked),
    ("FilterModifierTargetType", super::node::condition::modifier_target),
    ("ChangeCharBlockMode", super::node::unit::change_block_mode),
    ("CheckBlockMode", super::node::unit::block_mode),
    ("CheckMotionMode", super::node::condition::motion),
    ("CheckRouteMotionMode", super::node::condition::route_motion),
    ("CheckRootTileAdvBuildableMask", super::node::condition::root_mask),
    ("FilterDistanceToRootTile", super::node::spatial::root_distance),
    ("AssignGridPositionToBlackboard", super::node::spatial::assign),
    ("FilterByGridManhattanDistance", super::node::spatial::manhattan),
    ("CheckManhattanDistance", super::node::unit::manhattan),
    ("AssignManhattanDistanceToBB", super::node::unit::assign_manhattan),
    ("CheckModifierDirectionOffset", super::node::spatial::direction_offset),
    ("CheckCharacterDefaultDirection", super::node::spatial::default_direction),
    ("CheckFaceDirection", super::node::spatial::face_direction),
    ("CheckDirection", super::node::spatial::direction),
    ("CheckEntityInAttackRange", super::node::spatial::attack_range),
    ("CheckUnitRootTileInTargetAttackRange", super::node::spatial::root_in_attack_range),
    ("CheckSourceInHitRange", super::node::spatial::hit_range),
    ("CheckIfSourceGridPosFaceTargetGridPos", super::node::spatial::facing),
    ("CheckDistance", super::node::spatial::distance),
    ("IgnoreAllButMoveCp", super::node::spatial::moves_only),
    ("SetBodyDirection", super::node::spatial::turn),
    ("FaceToTarget", super::node::spatial::face_to),
    ("ForceCharacterFaceDefaultDirection", super::node::spatial::face_default),
    ("SwitchSourceDirection", super::node::spatial::switch),
    ("ModifyAnimatorHookerReplacePair", super::node::effect::replace_pairs),
    ("SetSpineSkin", super::node::effect::skin),
    ("FilterAbilitySpellCnt", super::node::condition::spell_count),
    ("FilterAbilityValidCastTargetCnt", super::node::condition::valid_targets),
    ("AssignTargetsCountToBB", super::node::condition::assign_targets),
    ("FilterAbilityName", super::node::condition::ability_name),
    ("FilterByTargetSPType", super::node::condition::sp_type),
    ("FilterSkillTriggerdCnt", super::node::condition::trigger_count),
    ("CheckTargetInRange", super::node::query::target_in_range),
    ("CheckTargetRootTile",super::node::query::root),
    ("CheckHeightTypeInRange", super::node::query::highlands),
    ("CheckDamageType", super::node::impact::check_damage),
    ("CheckAbilityDamageDeadly", super::node::impact::deadly),
    ("CheckCharacterNextAttackOrCombatSkill", super::node::condition::next_attack),
    ("CheckCharSkillAffecting", super::node::condition::affecting),
    ("CheckHasCharacterInRange", super::node::query::character_in_range),
    ("CheckHasUnitInRange", super::node::query::unit_in_range),
    ("CheckHasEnemyInRange",super::node::query::in_range),
    ("FilterByTargetEpRatio", super::node::condition::ep_ratio),
    ("FilterByTargetSpRatio",super::node::condition::sp_ratio),
    ("AssignCurSpToBB",super::node::calculation::sp),
    ("ShowRoutePreviewCursor", super::node::effect::preview),
    ("AssignPlayTimeToBB", live::time),
    ("FilterEPBreakRecoveryType", super::node::impact::recovery_type),
    ("IsTargetInEPBreakRecovery", super::node::impact::recovering),
    ("IsIgnoreForSp", super::node::impact::ignore_sp),
    ("FilterByTargetHp", super::node::impact::hp),
    ("SetSharedFlag", super::node::impact::share),
    ("AssignModifierValueIntoBlackboard", super::node::impact::value),
    ("AssignDamageValueToBlackboard", super::node::impact::assign),
    ("FilterElementDamageModifer", super::node::impact::filtered),
    ("IsAtkScaleZero", super::node::impact::zero_scale),
    ("IsElementDamage", super::node::impact::damage),
    ("IsElementHeal", super::node::impact::heal),
    ("FilterByTargetHpRatio",super::node::condition::hp),
    ("FilterDeathReason",super::node::condition::death),
    ("PlayAudio",super::node::condition::audio),
    ("CheckAbnormalCombo", |v,_|super::node::buff::combo(v,false)),
    ("CheckAbnormalComboImmune", |v,_|super::node::buff::combo(v,true)),
    ("AtkToHpRecovery", super::node::buff::recovery),
    ("IsDamage", super::node::modifier::is_damage),
    ("FilterModifierByRealDelta", super::node::modifier::real_delta),
    ("FilterModifierCancelReason", super::node::modifier::cancelled_by),
    ("EnsureDmgOrHeal", super::node::modifier::ensure),
    ("SetIgnoreMissFlag", super::node::modifier::ignore_miss),
    ("SetIgnoreCancelReasonMask", super::node::modifier::ignore_cancel),
    ("CancelModifier", super::node::modifier::cancel),
    ("HpNoLessThanCertainPercentModifier", super::node::modifier::hp_floor),
    ("BlockDamage", block_damage),
    ("BlockElementDamage", super::node::modifier::block_element),
    ("HalfIdleCheckHasCertainTargetUseAbilitySelector", super::node::unit::count_targets),
    ("ExpandDminonS3Range", super::node::unit::expand),
    ("AssignCharacterSkillBlackboardToBB", super::node::unit::assign_skill),
    ("ModifyAttackBlackboard", super::node::unit::modify_attack),
    ("ModifyCharacterAttackTriggerRangeId", super::node::unit::modify_range),
    ("EnemyReconstructRouteToBlackboardGrid",super::node::enemy::grid),
    ("AssignSpecialEndPointOrRevert",super::node::enemy::endpoint),
    ("EnemySkipWaitCheckPoint",super::node::enemy::skip_wait),
    ("Act38SideCheckFunLevelLost", super::node::envs::carnival::check_loss),
    ("Act38SideFilterFireworkCondition", super::node::envs::carnival::filter),
    ("Act38SideLogKilled", super::node::envs::carnival::killed),
    ("Act38SideTryGetRouteAndCacheOrigin",super::node::enemy::swap),
    ("TryRemoveRuntimeRoute",super::node::enemy::remove),
    ("InterruptEnemyCombat",super::node::enemy::interrupt),
    ("AddHeightOffsetToSpine",super::node::enemy::height),
    ("AdjustEnemyHeightToRootTile",super::node::enemy::root_height),
    ("UpdateFrictionFactor",super::node::enemy::friction),
    ("AddEnemyBlockVolume",super::node::enemy::volume),
    ("Transport",super::node::enemy::transport),
    ("BlinkNode",super::node::enemy::blink),
    ("TriggerEnemySkill",super::node::enemy::skill),
    ("CreatePreviewCursor",super::node::enemy::preview),
    ("EnemyChangeRouteToStartTile",|v,_|super::node::enemy::nearest(v,true)),
    ("EnemyChangeRouteToEndTile",|v,_|super::node::enemy::nearest(v,false)),
    ("ChangeEnemyRouteMotionMode", super::node::unit::route_motion),
    ("ChangeMotionMode",super::node::enemy::motion),
    ("EnemyKillToken",super::node::enemy::kill_token),
    ("UpdateEnemyCurrentTile",super::node::enemy::update_tile),
    ("ReleaseFromBlocker",super::node::enemy::release),
    ("SetEnemyPathCostProfile",super::node::enemy::profile),
    ("SetEnemySpecialBlockCondition", super::node::enemy::block),
    ("CheckBlocked", check_blocked),
    ("CheckContainsBuff", check_contains),
    ("CheckContainsStatusResistableBuff", super::node::condition::resistable),
    ("CheckHostContainsBuff", super::node::query::host_contains),
    ("CheckModifierContainsKey", check_key),
    ("CompareModifierValueWithTargetType", super::node::modifier::against_hp),
    ("CheckUnitCurrentMode", check_mode),
    ("ClearAllBuffs", clear_all_buffs),
    ("ClearCharacterSp", clear_sp),
    ("ConsumeTrySetHpZeroModifier", consume),
    ("CreateBuff", create_buff),
    ("CreateBuffToToken", super::node::buff::to_token),
    ("CreateBuffAllowAll", super::node::give::allow_all),
    ("CreateBuffToCastedTargets", super::node::give::casted),
    ("CreateBuffToUnitInCurrentMapLayer", super::node::give::layer),
    ("AttachAsDerivedBuffById",super::node::buff::attach_derived),
    ("CreateBuffUseTargetAsSource",super::node::grants::from_target),
    ("CreateBuffToHost",super::node::grants::host),
    ("CreateBuffToCertainProfession", super::node::grants::to_profession),
    ("CreateBuffToCertainSideUnits",super::node::grants::to_side),
    ("CheckContainsDerviedBuff", super::node::buff::contains_derived),
    ("CreateBuffStacked", super::node::buff::stacked),
    ("RandomCreateBuff", super::node::buff::random),
    ("AttributeModifierWithBB", super::node::buff::by_board),
    ("CreateBuffs", super::node::buff::multiple),
    ("CreateBuffById", super::node::buff::by_id),
    ("CreateBuffWithOverrideEffect", super::node::grants::override_effect),
    ("CreateBuffToBlockee", super::node::grants::blockees),
    ("CreateBuffUseAbilitySelector", super::node::grants::selected),
    ("CreateBuffInCircleRange", super::node::grants::circle),
    ("CreateBuffInRange", super::node::grants::in_range),
    ("AttributeModifierWithCertainBuffCount", super::node::buff::by_count),
    ("IfTargetEqual", |o, _| super::node::condition::equal(o, true)),
    ("CheckEntityEquals", |o, _| super::node::condition::equal(o, false)),
    ("CompareCharSkillAvailableCnt", super::node::condition::available),
    ("ModifyDynamicVar", super::node::values::decay),
    ("AssignAttributeAsDynamicVarToBB", super::node::values::dynamic),
    ("AssignRandomValueToBB", super::node::values::random_value),
    ("RandomSetter", super::node::values::random),
    ("EnsureBlackboardDefaultValue", super::node::values::defaults),
    ("AddAbilityBlackboard", super::node::ability_board::read),
    ("ModifyAbilityBlackboard", super::node::values::modify),
    ("ModifyFunnelMaxAtkScaleMultiplier", super::node::values::funnel),
    ("ResetAbilityAtkScale", super::node::values::reset_scale),
    ("RemainingRatioToAttributeModifier", super::node::values::remaining),
    ("UpdateObjectScaleViaRemainingRatio", super::node::values::ui_scale),
    ("AttributeModifierWithLevelProgress", super::node::values::progress),
    ("AddEnemyIdToCharacterSharedBlackboard", |v, _| enemy_key(v, EnemyKey::AddShared)),
    ("CheckHasEnemyIdInCharacterSharedBlackboard", |v, _| enemy_key(v, EnemyKey::CheckShared)),
    ("AssignEnemyIdInBlackboard", |v, _| enemy_key(v, EnemyKey::Assign)),
    ("CheckHasEnemyIdInBlackboard", |v, _| enemy_key(v, EnemyKey::Check)),
    ("AssignValueToBB",super::node::calculation::assign),
    ("CheckBlackboardHasKey",super::node::calculation::has_key),
    ("ModifyBlackboard", |o, _| super::node::calculation::modify(o, false)),
    ("ModifyBlackboardFromTrait", |o, _| super::node::calculation::modify(o, true)),
    ("CalculateBlackboardValueViaParams",super::node::calculation::calculate),
    ("IsHeal",super::node::calculation::heal),
    ("ModifierScaleUp",super::node::calculation::scale),
    ("AOEHeal", super::node::damage::aoe_heal),
    ("AdvancedHealViaDamage", super::node::damage::heal_via_damage),
    ("AdvancedApplyHeal", super::node::damage::advanced_heal),
    ("HealViaDamage", super::node::damage::vampire),
    ("IfDamageTargetSide", super::node::damage::side),
    ("InverseDamage", super::node::damage::inverse),
    ("CopyHealth", super::node::damage::copy_health),
    ("SplashDamage", super::node::damage::splash),
    ("DamageViaCurHpRatio", super::node::damage::current_hp),
    ("AdvancedApplyDamage", super::node::damage::advanced),
    ("DamageViaAttr", super::node::damage::via_attr),
    ("DamageViaEs", super::node::damage::via_es),
    ("FixedValueDamage", super::node::damage::fixed),
    ("FixedValueHeal", super::node::damage::fixed_heal),
    ("BleedingDamageIncreasingReset", super::node::damage::bleeding_reset),
    ("BleedingDamagePerSec", super::node::damage::bleeding),
    ("NoSourceDamage", super::node::damage::no_source),
    ("DamageViaMaxHpRatio", super::node::damage::max_hp),
    ("FilterDamageModifer", super::node::damage::filter),
    ("DamageFixedValueResistance", super::node::modifier::resistance),
    ("DamageScale", |v,_| damage_scale(v,false)),
    ("EpDamageScale", |v,_| damage_scale(v,true)),
    ("DamageScaleBaseOnDistance",super::node::modifier::distance_scale),
    ("DamageByDistance",super::node::damage::movement_damage),
    ("EqualizeTargetHpRatio",super::node::damage::equalize),
    ("FetchHpToBlackboard",super::node::damage::fetch_hp),
    ("RecalculateDamage",super::node::damage::recalculate),
    ("EmitProjectile", emit),
    ("EmitProjectileUseAbilitySelector", super::node::projectile::selector_emit),
    ("EmitDirectionalMapEdgeProjectileVolley",super::node::projectile::volley),
    ("EmitProjectileOnSourceRootTile",super::node::projectile::root),
    ("EmitProjectileFromManagedProjectiles", from_managed),
    ("EmitProjectileFromProjectile", from_projectile),
    ("Evade", evade),
    ("FilterByBuffStackCount", filter_by_stack),
    ("FinishAllBuffsWithCertainAbnormalFlag", finish_flagged),
    ("FinishAllStatusResistableBuffs", finish_resistable),
    ("FinishBuff", finish_buff),
    ("FinishBuffsById", finish_buffs),
    ("FinishBuffsOfEveryCharacterById", super::node::finish::every_character),
    ("FinishBuffsByIdByBuffSource", finish_buffs_by_source),
    ("FinishDerivedBuff", finish_derived_buff),
    ("FinishDerivedBuffById", finish_derived_by_id),
    ("FinishManagedProjectiles", finish_managed),
    ("FinishOneBuffById", finish_one),
    ("HealViaMaxHpRatio", heal),
    ("HealToken", super::node::modifier::heal_token),
    ("RandomAction", super::node::flow::random_action),
    ("IfConditions", super::node::flow::if_conditions),
    ("IfElse", if_else),
    ("Loop", super::node::flow::repeat),
    ("IfNot", if_not),
    ("IfTarget", if_target),
    ("EnemyFallDown", enemy_fall_down),
    ("InstantKill", instant_kill),
    ("InterruptCharacterAttack", super::node::unit::interrupt_attack),
    ("InterruptCharacterSkill", interrupt_skill),
    ("IsConsumerOfTrySetHpZeroModifier", is_consumer),
    ("Knockback", knockback),
    ("KnockBackWithCharacterDirection", super::node::unit::directional_knockback),
    ("KnockBackWithDirection", super::node::unit::cardinal_knockback),
    ("DragTowardSource", super::node::unit::drag),
    ("ModifyAttributeDataRangeOverride", override_range),
    ("ModifyCharacterLimit", modify_character_limit),
    ("AssignCardUIDToBlackBoard", super::node::deck::assign),
    ("CreateDeckBuff",super::node::deck::create),
    ("FinishDeckBuffByKey",super::node::deck::finish),
    ("Svash2LRCardPositionSwap",super::node::deck::swap),
    ("Svash2RemoveCardOverrideByCardUid",super::node::deck::remove),
    ("CreateCardFilterByProfession", card_buff::profession),
    ("CreateCardBuffFilterByDeckBuff", card_buff::deck),
    ("CreateCardBuffFilterByTag", card_buff::tag),
    ("CreateCardBuffFilterByRarityAndProfession", card_buff::filtered),
    ("CreateCardBuff", card_buff::create),
    ("CreateCardBuffToAllCard", card_buff::all),
    ("CreateCardBuffToMyToken", card_buff::token),
    ("CreateCardBuffToMyHost", card_buff::host),
    ("FinishCardBuff", card_buff::finish),
    ("FinishCardBuffsByKey", card_buff::finish_by_key),
    ("CheckContainsDeckBuff", super::node::deck::contains),
    ("CheckContainsCardBuff", card_buff::contains),
    ("AddCostTimerModifier", card_node::add_timer),
    ("RemoveCostTimerModifier", card_node::remove_timer),
    ("ModifyCostIncreaseTime", card_node::rate),
    ("ApplyDeployCostPostDelta", card_node::post),
    ("ReturnDeployCost", card_node::return_cost),
    ("SetWithdrawCostRecoverRatio", card_node::ratio),
    ("CheckBuildCnt", card_node::build_count),
    ("SetDisableFaceToIdleDirection", card_node::idle_lock),
    ("SetAdditonalBuildCondition", card_node::additional_build),
    ("SetExternWithdrawGainCostFlag", card_node::allow_refund),
    ("SetCharacterDontOccupyDeployCntFlag", card_node::dont_occupy),
    ("ResetCardRespawnTime", super::node::deck::reset_respawn),
    ("CheckBuildableType", card_node::buildable),
    ("CheckBuildableTypeOfCharacterRootTile", card_node::root),
    ("RespawnCharacter", super::node::respawn::read),
    ("Withdraw", card_node::withdraw),
    ("ModifyOverlapSourceId",card_node::overlap_id),
    ("ModifyOverlapExcludeSourceId",card_node::overlap_exclude),
    ("ModifyOverlapSourceIdWithAllCardId",card_node::overlap_all),
    ("ModifyOverlapTakeEffect",card_node::overlap_effect),
    ("WithdrawTokens", card_node::withdraw_tokens),
    ("KillTokens", card_node::kill),
    ("RechargeToken", card_node::recharge),
    ("ForceRechargeToken", card_node::force),
    ("ResetTokenRespawnTime", card_node::reset),
    (
        "RefreshTokenRespawnTimerUsingCurrentPeriod",
        card_node::refresh,
    ),
    ("RefreshTokenDeployAndStackCnt", card_node::limits),
    ("SwitchRallyPointCategory", |v,_| card_node::category(v,false)),
    ("SwitchTokenCategory", |v,_| card_node::category(v,true)),
    ("FinishHostCardBuffByKey",card_buff::finish_host),
    ("FinishDeckBuffByCardUIDAndKey",card_buff::finish_uid),
    ("RallyPointReborn", card_node::reborn),
    ("CheckFirstRallyPointMode", card_node::first),
    ("LogExtraBattleInfo", super::node::log::extra),
    ("LogExtraBattleInfoForTile", |n, _| super::node::log::tile(n)),
    ("LogExtraBattleInfoWithNoTarget", super::node::log::global),
    ("ModifyCost", modify_cost),
    ("ModifyLifePoint", modify_life_point),
    ("ModifyMaxCost", modify_max_cost),
    ("ModifySp", modify_sp),
    ("OnRallyPointLikeReborn", reborn),
    ("ReduceEpBreakCooldownDuration", reduce_break),
    ("ResetAllBuffsTriggerTimer", reset_timers),
    ("SetBuffLifeTimeAndRemainingTime", set_time),
    ("SetCharacterMaxEs", set_max_es),
    ("SetMaxMinusHpRatio", set_max_minus_hp),
    ("ModifyGraphicHolderHeight", super::node::unit::holder_height),
    ("SetDisappear", set_disappear),
    ("SpShowBuff", sp_show_buff),
    ("SwitchMode", switch_mode),
    ("SwitchSide", switch_side),
    ("UpdateAbilityCoolDown", super::node::unit::cooldown),
    ("InterruptAbility", super::node::unit::interrupt),
    ("InterruptEnemyAbility", super::node::unit::interrupt_enemy),
    ("TriggerAbilityUseSelector", super::node::unit::trigger_selected),
    ("ModifyBoomberangMaxCnt", |v, _| {
        let reset = v.bool("_reset")?;
        on_character(v, CharacterAction::BoomberangLimit(reset))
    }),
    ("EnableTrait", |v,_| on_character(v,CharacterAction::Trait(true))),
    ("DisableTrait", |v,_| on_character(v,CharacterAction::Trait(false))),
    ("CharSearchBlockeeImmediate", |v,_| on_character(v,CharacterAction::SearchBlockee)),
    ("TriggerAbility", |v,_| trigger_ability(v,false)),
    ("TriggerAbilityMergeBB", |v,_| trigger_ability(v,true)),
    ("TriggerSpecifiedAbility", super::node::steal::give_back),
    ("TriggerBuffsByKeys", trigger_buffs),
    ("TriggerBuff", palsy::trigger_buff),
    ("PalsyBuffAdd", palsy::add),
    ("TriggerPalsy", palsy::trigger),
    ("UpdatePalsyDecayInterval", palsy::decay),
    ("UpdateAbnormalResistanceModifier", set_resistance),
    ("ModifyAttributeRawDataByEntity",super::node::change::copy_raw),
    ("UpdateAttributeRawData", overwrite_raw),
    ("CharSkillNotCountTimes", super::node::r3_w3::skill::spare),
    ("AssignAmmoSkillRemainingCountToBB", super::node::r3_w3::skill::remaining),
    ("HpRatioToAttributeMul", super::node::change::hp_ratio_mul),
    ("HpRatioToAttributeAdd", super::node::change::hp_ratio_add),
    ("UpdateBuffAttributeModifier", set_modifier),
    ("UpdateBuffPriorityBlackboardValues", set_priority),
    ("SetStackCountViaBlockNum", super::node::change::block_limit),
    ("UpdateStackBuffMaxStackCnt", stack_limit),
    ("VertifyTarget", verify_target),
    ("VerifyTargetWithCertainSource", super::node::flow::verify_side),
}

// Reference resolution precedes construction; a typed PPtr to an unregistered component is not null.
macro_rules! category {
    ($table:ident, $reader:ty, $accepts:ident, [$(($key:literal, $read:path $(,)?),)*] unbound [$($known:literal,)*]) => {
        pub(crate) const $table: &[(&str, $reader)] = &[$(($key, $read),)*];
        pub(crate) fn $accepts(class: &str) -> bool {
            matches!(class.strip_prefix("Torappu.Battle."), Some($($key |)* $($known)|*))
        }
    };
}
category! {RANGES, RangeReader, is_range, [
    ("DminonS3Range", range::dminon),
    ("AphrisRange", range::aphris),
    ("DemetrGridPositionRange", range::demetr),
    ("Act38sideCustomBoxRange", range::carnival),
    ("AutoLoadBoxRange", range::boxes),
    ("CircleRange", range::circle),
    ("ConstBoxRange", range::const_boxes),
    ("EmptyRange", range::empty),
    ("EntityLocateRange", range::locate),
    ("GlobalRange", range::global),
    ("GridPositionRange", range::grid),
    ("LiteCircleRange", range::lite_circle),
    ("PhysicsRange", range::physics),
] unbound [
    "ArcCircleRange", "CrossTileRange", "CrossTileRangeWithDist", "HollowInfiniteLineRange", "InfiniteLineRange",
]}

category! {SELECTORS, SelectorReader, is_selector, [
    ("AdvancedProjectileSelector", selector::of_projectiles),
    ("TokenOrHostSelector", selector::related),
    ("AdvancedSelectorTokenOrHost", selector::advanced_related),
    (
        "AdvancedSelectorWithHostOrTokenRange",
        selector::linked::borrowed,
    ),
    ("EnemyHostSelector", selector::linked::host),
    ("EnemyTokenSelector", selector::linked::tokens),
    ("AllyBlockedAdvancedSelector", selector::linked::allies),
    ("BlockedTargetAdvancedSelector", selector::linked::blocked),
    ("TokenOrAdvancedSelector", selector::linked::merge),
    (
        "Kalts2S3TransportCharacterSelector",
        selector::linked::transport,
    ),
    ("AdvancedSelectorWithTagAndBuffKey", selector::tagged),
    ("AdvancedSelector", selector::advanced),
    ("AdvancedSelectorBaseOnOwnerTile", selector::owner_tile),
    ("AdvancedSelectorIgnoredHitRange", selector::ignore_hit_range),
    ("AdvancedSelectorWithValidatorFilter", selector::advanced),
    ("AdvancedSelectorWithExCludeWhenSucceeded", selector::advanced),
    ("AdvancedSelectorWithBuffStackcount", selector::stack_count),
    ("AdvancedSelectorWithEnemyOptions", selector::enemy_options),
    ("AdvancedSelectorWithinHpRatio", selector::within_hp_ratio),
    ("AdvancedSelectorWithTagAndBuffWithinHpRatio", selector::tagged_ratio),
    ("AdvancedSelectorWithTileHeightType", selector::height),
    ("AdvancedSelectorWithAbnormalFlag", selector::abnormal),
    (
        "AdvancedSelectorWithinHpRatioInBb",
        selector::within_hp_ratio_of_board,
    ),
    ("AdvancedSelectorWithID", selector::by_id),
    ("AdvancedSelectorWithRandomTarget", selector::extra_target),
    ("BlockedAndAdvancedSelectorWithRestPostSort", selector::blocked_and_rest),
    ("BlockedOrAdvancedSelectorWithRestPostSort", selector::rest),
    ("BlockedSelector", selector::ranged::blocked),
    ("ChainedSelector", selector::ranged::chained),
    ("ChainedSelectorWithFilter", selector::ranged::filtered_chain),
    ("EmptyRangeSelector", selector::ranged::empty),
    ("EnemyBlockerOrAdvancedSelector", selector::blocker),
    ("RandomSelector", selector::ranged::random),
    ("BlockedRandomSelector", selector::ranged::blocked_random),
    ("BlockedOrAdvancedSelector", selector::blocked_or_advanced),
    ("BlemshSleepingFirstSelector", selector::sleeping_first),
    (
        "SecondaryFilterAdvancedSelector",
        selector::secondary_filter,
    ),
    ("FilterAttackRangeCoverTileSelector", tile::coverage),
    ("ParallelGroupSelector", selector::parallel),
    ("GroupSelector", selector::group),
    ("SecondaryFilterGroupSelector", selector::secondary_group),
    ("InputTargetOnlySelector", selector::input_only),
    ("LatestDeployedAllyAttackRangeSelector", selector::latest),
    ("NearestRangeSelector", selector::nearest),
    ("SelfSelector", selector::itself),
    ("SelfSelectorInCertainCondition", selector::conditional_self),
    ("BobbTileSelector", tile::bobb),
    ("TargetRootTileSelector", tile::target_root),
    ("TileSelector", tile::tiles),
    ("Tiles.RootTileSelector", tile::root),
] unbound [
    "AdvancedSelectorClemnt", "AdvancedSelectorForSandboxV3Gather",
    "AdvancedSelectorInSandbox", "AdvancedSelectorNightm",
    "AdvancedSelectorSortWithCausedDamage", "AdvancedSelectorUseOwnerPos", "AdvancedSelectorWithAllAllyBlocked",
    "AdvancedSelectorWithBuildableType", "AdvancedSelectorWithElementBreak",
    "AdvancedSelectorWithGroupTag", "AdvancedSelectorWithInstanceUid",
    "AdvancedSelectorWithMassRange", "AdvancedSelectorWithNoObstacleToTarget",
    "AdvancedSelectorWithNoVisionBehind", "AdvancedSelectorWithOffsetFromTileBind",
    "AdvancedSelectorWithTagAndBuffKeyAndSecondarySort", "AdvancedSelectorWithTagAndBuffKeyIgnoredHitRange",
    "AdvancedSelectorWithTagFilteredWithCreatedTime", "AdvancedSelectorWithTrapSheltr",
    "ArkDexAdvancedSelector", "ArkDexAdvancedSelectorWithEnemyOptions", "AutoChessAdvancedSelector",
    "BlockedAndAdvancedSelector", "BlockedOrRandomSelector", "BuffKeyInGlobalRangeOrAdvancedSelector",
    "CertainSideSelector",
    "ChainedSelectorWithSelectorGroup", "ChainedSelectorWithTargetFreeUnit", "EddSkillSelector",
    "EmpgrdTalentSelector", "EnemyOnlyBlockedSelector", "Kalts2Selector",
    "MostCharacterSurroundTileSelector", "MostUnitSurroundTileSelector", "NecromancerQueueTileSelector",
    "NecromancerUpgradeTokenSelector", "NextTargetsInSameMagicCircuitSelector", "RacingItemTargetSelector",
    "SecondaryFilterExAdvancedSelector", "SequenceGroupSelector",
    "SfsuiSkillSelector", "SmdeerTileSelector", "TargetOffsetTileSelector",
    "Tiles.RouteNextCheckPointTileSelector", "UdflowAdvancedSelector", "WangTileSelector",
]}

/// `Torappu.Battle.<class>` of the triggers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SelectorSource {
    None,
    Owner,
    Override,
}
use SelectorSource::{None as NoSelector, Override, Owner};
// 2B49758/2B45BA8: the reference graph must retain even triggers without a constructor.
pub(crate) const TRIGGERS: &[(&str, (SelectorSource, Option<TriggerReader>))] = &[
    (
        "CardWithProperCountTrigger",
        (NoSelector, Some(trigger::count)),
    ),
    ("GainCardTrigger", (NoSelector, Some(trigger::gain))),
    (
        "DeckCardAddBuffTrigger",
        (NoSelector, Some(trigger::deck_buff)),
    ),
    ("LevelBranchTrigger", (NoSelector, Some(trigger::branch))),
    ("HpRatioTrigger", (NoSelector, Some(trigger::hp_ratio))),
    ("AlwaysTrigger", (NoSelector, Some(trigger::always))),
    ("GroupTrigger", (Override, Some(trigger::group))),
    ("NeverTrigger", (NoSelector, Some(trigger::never))),
    ("RangedSelectorTrigger", (Owner, Some(trigger::ranged))),
    (
        "SelectorOrAlwaysTrigger",
        (Owner, Some(trigger::selects_or_always)),
    ),
    (
        "BoomberangAttackTrigger",
        (Owner, Some(trigger::boomberang)),
    ),
    ("SelectorTrigger", (Owner, Some(trigger::selects))),
    ("TileTrigger", (NoSelector, Some(trigger::tiles))),
    ("BuffTrigger", (NoSelector, None)),
    ("EntityOnRouteTrigger", (Owner, None)),
    (
        "SelectorTriggerWithCertainCondition",
        (Owner, Some(trigger::conditional)),
    ),
    ("LegionDangerLevelUpgradeTrigger", (NoSelector, None)),
    ("LegionFindLibraryCardTrigger", (NoSelector, None)),
    ("TileTriggerWithCertainCondition", (NoSelector, None)),
];

/// `Torappu.Battle.<class>` of the validators.
pub(crate) const VALIDATORS: &[(&str, ValidatorReader)] = &[
    ("FilterBuffTargetValidator", validator::filter_buff),
    ("FilterGroupTagTargetValidator", validator::group_tag),
    ("FilterTargetUnitModeValidator", validator::mode),
    ("MultiTargetValidator", validator::multi),
    ("OblvnsAttackRangeValidator", validator::overlap),
    ("TokenOrHostTargetValidator", validator::related),
    ("InAttackRangeTargetValidator", validator::in_attack_range),
    (
        "FilterSkillDurationTypeTargetValidator",
        validator::skill_duration,
    ),
    ("InTokenAttackRangeValidator", validator::in_token_range),
    ("SingleIdTargetValidator", validator::single_id),
    ("OriginCostTargetValidator", validator::cost),
    ("AdvancedCharacterValidator", validator::character),
    ("AdvancedEnemyValidator", validator::enemy),
    ("FilterTagTargetValidator", validator::filter_tag),
    ("TargetRootTileValidator", validator::root_tile),
    ("FeverValidator", validator::fever),
    ("TargetValidator", validator::target),
    ("WithCooldownTargetValidator", validator::cooldown),
];

/// `Torappu.Battle.Abilities.<class>`, and `Torappu.Battle.EmptyAbility`.
pub(crate) const ABILITIES: &[(&str, ability::Entry)] = &[
    ("AbilityChargeableGroup", Ability(ability::charge_group)),
    ("AbilityFirstSucceedGroup", Ability(ability::first_succeed)),
    ("AbilityParallelGroup", Ability(ability::parallel)),
    ("AbilityRandomGroup", Ability(ability::random)),
    ("AbilitySelectableGroup", Ability(ability::selectable)),
    ("BslimeTalent_1", Ability(ability::carrier)),
    ("BurstAttackGroup", Ability(ability::burst)),
    ("AbilitySequenceGroup", Ability(ability::sequence)),
    ("ActiveAbilityWrapper", Ability(ability::wrapper)),
    ("ActiveBuffAbility", Buff(ability::active)),
    ("ActiveOneOfBuffAbility", Buff(ability::active_one_of)),
    (
        "ColliderControllerAbility",
        Ability(ability::collider_controller),
    ),
    ("CreepTileLogAbility", Ability(ability::creep_log)),
    ("TriggerTileAbility", Ability(ability::trigger_tile)),
    (
        "AnimatedActionCastOnTileAbility",
        Ability(ability::tile_actions),
    ),
    ("AttachListenerToTileAbility", Ability(ability::listen)),
    ("TimedTileLeaseAbility", Ability(ability::lease)),
    ("ProjectileToTileAbility", Ability(ability::tile_projectile)),
    ("SpawnTokenOnTileAbility", Ability(ability::tile_instance)),
    ("SpawnTokenOnTileByIDAbility", Ability(ability::tile_token)),
    ("AnimatedActionToOwnerAbility", Ability(ability::to_owner)),
    ("AnimatedActionToTargetAbility", Ability(ability::to_target)),
    ("AuraAbility", Ability(ability::contacts)),
    ("AuraAbilityRealCheck", Ability(ability::real_check)),
    ("RandomAuraAbility", Ability(ability::random_aura)),
    (
        "ChargeRangedAttack",
        Scaled(ability::charge_reactor, "atk_scale"),
    ),
    ("EliminateProjectileAbility", Ability(ability::eliminate)),
    ("EmptyAbility", Ability(ability::empty)),
    ("EmptyActiveAbility", Ability(ability::empty_active)),
    ("EmptyAnimatedAbility", Ability(ability::empty_animated)),
    ("CammouTrait", Ability(ability::cammou)),
    (
        "FunnelNormalAttack",
        Scaled(ability::single_funnel, "atk_scale"),
    ),
    (
        "FunnelRemoteAttack",
        Scaled(ability::single_remote, "atk_scale"),
    ),
    ("GlobalAuraAbility", Ability(ability::global)),
    ("Heal", Scaled(ability::heals, "heal_scale")),
    (
        "MultiMeleeHeal",
        Scaled(ability::multi_melee_heal, "heal_scale"),
    ),
    (
        "MultiChargeRangedAttack",
        Scaled(ability::multi_charge, "atk_scale"),
    ),
    ("MeleeAttack", Scaled(ability::melee, "atk_scale")),
    (
        "MeleeAttackWithSplashDmg",
        Scaled(ability::splash_melee, "atk_scale"),
    ),
    (
        "ChannelingMeleeAttack",
        Scaled(ability::channeling_melee, "atk_scale"),
    ),
    (
        "MultiMeleeAttack",
        Scaled(ability::multi_melee, "atk_scale"),
    ),
    (
        "MultiMeleeAttackWithSplashDmg",
        Scaled(ability::multi_splash, "atk_scale"),
    ),
    (
        "NoTargetRangedAttack",
        Scaled(ability::no_target, "atk_scale"),
    ),
    (
        "MultiRangedAttack",
        Scaled(ability::multi_ranged, "atk_scale"),
    ),
    (
        "MultiFunnelExtraActiveCntAbility",
        Ability(ability::passive),
    ),
    (
        "MultiFunnelNormalAttack",
        Scaled(ability::funnel, "atk_scale"),
    ),
    (
        "MultiFunnelsNormalAttack",
        Scaled(ability::funnels, "atk_scale"),
    ),
    ("MultiFunnelRemoteAttack", Ability(ability::remote)),
    ("BoomberangTrait", Ability(ability::boomberang_trait)),
    ("MultiFunnelTrait", Ability(ability::funnel_trait)),
    ("PassiveAttachmentAbility", Ability(ability::attachment)),
    ("ProhibitBuildInRangeAbility", Ability(ability::prohibit)),
    ("PassiveOneOfBuffAbility", Ability(ability::one_of)),
    ("InstantActionToOwnerAbility", Ability(ability::instant)),
    ("GloballUniqueBuffAbility", Ability(ability::unique)),
    (
        "GlobalUniqueBuffToTargetsBySelectorAbility",
        Ability(ability::unique_set),
    ),
    (
        "RangedAttackWithConditionalActions",
        Scaled(ability::conditional::conditional, "atk_scale"),
    ),
    (
        "RangedAttackWithExtraActions",
        Scaled(ability::ranged_with_actions, "atk_scale"),
    ),
    ("PassiveBuffAbility", Ability(ability::passive)),
    ("BldskTalent_1", Ability(ability::fallen)),
    ("BrownbTalent_1", Ability(ability::same_target_stack)),
    ("StealAttributeAbility", Ability(ability::steal)),
    ("ProjectileAuraAbility", Ability(ability::projectiles)),
    (
        "AroundTargetRangedAttack",
        Scaled(ability::around::around, "atk_scale"),
    ),
    ("RangedAttack", Scaled(ability::ranged, "atk_scale")),
    (
        "RangedAttackWithControllProjectile",
        Scaled(ability::ranged_controlled, "atk_scale"),
    ),
    ("RangedHeal", Scaled(ability::ranged_heal, "heal_scale")),
    (
        "ContinuouslyRangedHeal",
        Scaled(ability::continuous_heal, "heal_scale"),
    ),
    (
        "ToggleableOnlyOncePassiveBuffAbility",
        Ability(ability::toggle_once),
    ),
    ("ToggleablePassiveBuffAbility", Ability(ability::toggle)),
    (
        "ToggleablePassiveAbilityGroup",
        Ability(ability::toggle_group),
    ),
    (
        "ToggleablePassiveWrapperAbility",
        Ability(ability::toggle_wrapper),
    ),
    ("DurbusAbility", Ability(ability::durbus::read)),
    ("SimpleTraceTargetAbility", Ability(ability::simple_trace)),
    (
        "EnemyTraceTargetByPriorityAbility",
        Ability(ability::priority_trace),
    ),
    ("TraceTargetAbility", Ability(ability::trace_target)),
    (
        "TriggerWhenTakenDamageAbility",
        Ability(ability::taken_damage),
    ),
];

/// `Torappu.Battle.Abilities.<class>` of what stands beside an ability.
pub(crate) const BEHAVIOURS: &[(&str, ability::BehaviourReader)] = &[
    ("Svash2DeckAuraBehaviour", card::managed::aura),
    ("SharedCharacterRangeBehaviour", ability::shared_range),
    ("AbilityEventCounter", ability::counter),
    ("BehaviourLink", ability::behaviour_link),
    ("BuffTriggerEventCounter", ability::buff_counter),
    ("ActionToOwner", ability::owner_actions),
    ("AnimationEmitBehaviour", ability::emit_animation),
    ("BuffAfterAffecting", ability::after_affecting),
    ("ExtraPassiveBuff", ability::extra_passive),
    ("BuffDuringCasting", ability::casting),
    ("BuffDuringCastingFixed", ability::casting_fixed),
    ("BuffToOwner", ability::owner_buffs),
    ("BuffToOwnerDuringAbility", ability::during),
    ("AudioOnEventBehaviour", ability::audio_event),
    ("ChannelingEffectEmitter", ability::channeling_effect),
    ("FunnelEffectEmitter", ability::funnel_effect),
    (
        "ChannelingEffectGroupEmitter",
        ability::emitters::channel_group,
    ),
    ("RangeEffectEmitter", ability::emitters::area),
    ("UberEffectEmitterInCertainMode", ability::emitters::in_mode),
    ("GlazeTalentAbilityTrigger", ability::far_hit),
    ("MultiHitUberEffectEmitter", ability::multi_hit_effects),
    ("NoPreOneshotAnimation", ability::no_pre),
    ("PauseEffectDuringCasting", ability::paused_effect),
    ("BoomberangBehaviour", ability::boomberang_behaviour),
    ("ProjectileMoveScaleBehaviour", ability::move_scale),
    ("ProjectileProbElimateBehaviour", ability::prob_eliminate),
    ("SetAtkScaleAsHostBased", ability::host_on_cast),
    ("SetAtkScaleAsHostBasedFixed", ability::host_scale),
    ("SimpleProjectileEmitter", ability::emitter),
    ("ThreePartChannelingAnimation", ability::channeling),
    ("ThreePartOneshotAnimation", ability::oneshot),
    ("UberAnimationEffectEmitter", ability::uber_animation),
    ("UpdateAtkScaleByTalentData", ability::talent_scale),
    ("UpdateAtkScaleByTraitData", ability::trait_scale),
    ("UpdateHealScaleByTraitData", ability::trait_heal),
    (
        "ExCludeCastTargetsWhenSucceeded",
        ability::exclude_succeeded,
    ),
    ("BuffToCastTargets", ability::cast_targets),
    ("BuffWhenCastOnSameTarget", ability::same_target),
    ("ExtraAbilities", ability::extra),
    ("SetAttributeAsDynamicVar", ability::dynamic_var),
    ("UpdateAtkScaleByLastCastTime", ability::rested),
];

/// `Torappu.Battle.Abilities.<class>` of the checkers of a toggle.
/// `Torappu.Battle.<class>` of what moves an enemy along its way.
pub(crate) const MOVE_CONTROLLERS: &[(&str, controller::Reader)] = &[
    ("MoveController", controller::plain),
    ("SeparateMoveController", controller::separate),
];

/// `Torappu.Battle.<class>` of the skills of enemies, and of what is beside them. ReadyEnemySkillEffect only shows
/// that its skill is ready.
pub(crate) const ENEMY_SKILLS: &[(&str, enemy::ClassReader)] = &[
    ("EnemySkill", enemy::plain),
    ("EnemySkillWithCooldownVariable", enemy::variable),
];
pub(crate) const ENEMY_SKILL_BEHAVIOURS: &[(&str, enemy::BehaviourReader)] =
    &[("RecoverSpForEnemySkill", enemy::recover_sp)];

/// `Torappu.Battle.<class>` of the animators of enemies without a skeleton, whose mount points
/// `stage/prefab/animator.rs` finds.
pub(crate) const STILL_ANIMATORS: &[(&str, Still)] = &[
    ("EmptyAnimator", Still::Empty),
    ("MeshAnimator", Still::Mesh),
    ("MeshChangeableAnimator", Still::Mesh),
    ("Act12SideTideCtrlAnimator", Still::Scene),
];
#[derive(Clone, Copy)]
pub(crate) enum Still {
    Scene,
    Empty,
    Mesh,
}

pub(crate) const CHECKERS: &[(&str, ability::CheckerReader)] = &[
    ("AdjacentAllyToggleChecker", ability::adjacent),
    ("AdvancedCompoundToggleChecker", ability::compound),
    ("AttributeChecker", ability::attribute_checker),
    ("HpRatioToggleChecker", ability::hp_ratio),
    ("SpRatioToggleChecker", ability::sp_ratio),
    ("RoguelikeModeLifePointToggleChecker", |r| {
        super::checker::rogue(r)
    }),
    ("BlockedToggleChecker", ability::blocked),
    ("ProfessionCntToggleChecker", ability::professions),
    ("GameTagToggleChecker", |r| ability::game_tag(r)),
    ("MapTagToggleChecker", |r| ability::map_tags(r)),
    ("AdjacentTileToggleChecker", ability::adjacent_tiles),
    ("FilterBuffToggleChecker", ability::filter_buff),
    ("AbnormalFlagsToggleChecker", ability::has_flag),
    ("RangeTileToggleChecker", ability::range_tiles),
    ("RootTileBuildableMaskToggleChecker", ability::root_tile),
    ("Act27SideChecker", env::paint::on_color),
];

/// `Torappu.Battle.<class>` of the projectiles. The others come with P6.
pub(crate) const PROJECTILES: &[(&str, projectile::ClassReader)] = &[
    ("BounceProjectile", projectile::bounce),
    ("HarpoonProjectile", projectile::harpoon_projectile),
    ("LassoProjectile", projectile::lasso),
    ("NetCatcherProjectile", projectile::net),
    ("SimpleProjectile", projectile::simple),
];

/// `Torappu.Battle.Projectiles.<class>` of their parts, each with what the others must know of it before it is
/// read. The others come with P6.
pub(crate) const PROJECTILE_PARTS: &[(&str, ShotPart)] = &[
    (
        "ProjectileTileMarkBehaviour",
        Acts(|r| projectile::tile_mark(r)),
    ),
    ("EnvTileMarkInRangeBehaviour", Acts(projectile::area_mark)),
    ("SummonEnemyBehaviour", Acts(projectile::summon)),
    ("AdvancedMovement", Acts(projectile::advanced)),
    ("SectorFarthestPointMovement", Acts(projectile::sector)),
    ("ConditionalGridStopMovement", Acts(projectile::grid_stop)),
    (
        "ProjectileBBIncreaseByGridBehaviour",
        Acts(projectile::increase),
    ),
    (
        "AdvancedMovementWithRandomBodyOffset",
        Acts(projectile::random_body),
    ),
    (
        "AmiyaDefaultMovement",
        Acts(|r| projectile::amiya(r, false)),
    ),
    ("AmiyaS2Movement", Acts(|r| projectile::amiya(r, true))),
    ("BombdMovement", Acts(projectile::bombd)),
    ("RotateAroundMovement", Acts(projectile::orbit)),
    (
        "CoolDownAfterHitBehaviour",
        Shaped(projectile::cooldown_hit),
    ),
    ("HarpoonMovement", Acts(projectile::harpoon)),
    ("SnsantChangeForceBehaviour", Acts(projectile::change_force)),
    (
        "ChangeStateWithHighlandBehaviour",
        Acts(projectile::highland),
    ),
    ("ChainLightningHitBehaviour", Acts(projectile::chain)),
    // 2E9D4A8, 2E9D2DC: the line is owned by the display part, not a second hit.
    ("ChainLightningEffectBehaviour", Shown),
    ("AttachToTarget", Acts(projectile::attach)),
    ("AuraHitBehaviour", Shaped(projectile::aura)),
    ("ForcerSkill2HitBehaviour", Shaped(projectile::forcer)),
    (
        "RespawnProjectileAuraBehaviour",
        Shaped(projectile::respawn),
    ),
    ("SourceRangeSnapshotBehaviour", Acts(projectile::snapshot)),
    ("BounceHitBehaviour", Acts(projectile::bounces)),
    ("BouncedAdvancedMovement", Bounces(projectile::bounced)),
    ("EffectBehaviour", Shown),
    ("HarpoonRenderer", Shown),
    ("HitBehaviour", Shaped(projectile::hit)),
    ("FunnelHitbehaviour", Acts(projectile::single_funnel)),
    ("MultiFunnelHitBehaviour", Acts(projectile::funnel)),
    ("MultiHitBehaviour", Shaped(projectile::multi)),
    ("ParacurveMovement", Acts(projectile::paracurve)),
    ("PositionBasedLineRenderer", Shown),
    ("CacheAtkToBBBehaviour", Acts(projectile::cache_atk)),
    ("ProjectileActionBehaviour", Acts(projectile::adds)),
    ("PullHitTargetBehaviour", Acts(projectile::pulls)),
    #[cfg(test)]
    ("Registered", Shaped(projectile::hit)),
    ("ScaleableHitBehaviour", Shaped(projectile::scaled)),
    (
        "ScatteredProjectileHitBehaviour",
        Acts(projectile::scattered),
    ),
    ("SelectorHitBehaviour", Acts(projectile::selects)),
    ("SelectorForceHitBehaviour", Acts(projectile::force_hits)),
    ("SequenceEffectBehaviour", Shown),
    ("TileSelectorHitBehaviour", Acts(projectile::tiles)),
    ("TriggerAudioSignalBehaviour", Shown),
];

pub(super) const SECONDARY: &[(i32, selector::PreferenceReader)] = &[
    (0, |_, _, _, _| selector::Preference::Flyer),
    (1, |_, _, _, _| selector::Preference::Way(selector::RANGED)),
    (2, |tag, _, _, _| selector::Preference::Tagged(tag)),
    (3, |_, key, sourced, without| selector::Preference::Buffed {
        key,
        sourced,
        without,
    }),
    (5, |_, _, _, _| selector::Preference::Way(selector::MELEE)),
];
static TILE_FILTERS: &[TileFilter] = &[
    TileFilter {
        number: 0,
        shorten: tile::all,
    },
    TileFilter {
        number: 2,
        shorten: tile::without_character,
    },
    TileFilter {
        number: 6,
        shorten: tile::random_enemy_first,
    },
    TileFilter {
        number: 7,
        shorten: tile::enemy_then_nearest,
    },
    TileFilter {
        number: 8,
        shorten: tile::preferred,
    },
    TileFilter {
        number: 9,
        shorten: tile::around_rally,
    },
    TileFilter {
        number: 11,
        shorten: tile::around_owner,
    },
    TileFilter {
        number: 12,
        shorten: tile::forward,
    },
    TileFilter {
        number: 16,
        shorten: tile::vacant,
    },
    TileFilter {
        number: 17,
        shorten: tile::around_input,
    },
    TileFilter {
        number: 18,
        shorten: tile::forward,
    },
    TileFilter {
        number: 26,
        shorten: tile::blocker_then_hatred,
    },
    TileFilter {
        number: 27,
        shorten: tile::nearest_vacant,
    },
    TileFilter {
        number: 42,
        shorten: tile::matching_keys,
    },
    TileFilter {
        number: 29,
        shorten: tile::front_first,
    },
];

/// The kind of filter for tiles `number`.
pub(crate) fn tile_filters(number: i32) -> Option<&'static TileFilter> {
    TILE_FILTERS.iter().find(|filter| filter.number == number)
}

static SORTS: &[Sort] = &[
    kind(0, sort::all),
    kind(2, sort::hp_ratio_asc),
    kind(3, sort::hp_ratio_not_full_asc),
    kind(4, sort::hatred_des),
    kind(6, sort::hatred_des_fly_first),
    kind(8, sort::def_des),
    kind(9, sort::def_asc),
    kind(10, sort::farthest),
    kind(11, sort::dist_to_source_asc),
    kind(12, sort::not_stunned),
    kind(13, sort::forward),
    kind(14, sort::random),
    kind(15, sort::hp_des),
    kind(16, sort::hp_asc),
    kind(17, sort::atk_des),
    kind(19, sort::max_hp_des),
    kind(21, sort::on_axis),
    kind(22, sort::unblocked),
    kind(23, sort::wounded_random),
    kind(27, sort::mass_des),
    kind(29, sort::sleeping_first),
    kind(30, sort::resistable_first),
    kind(31, sort::exclude_sleep_immune),
    kind(34, sort::newest),
    kind(37, sort::hp_then_ep),
    kind(38, sort::ep_then_hp),
    kind(39, sort::hp_then_newest),
    kind(42, sort::block_count),
    kind(43, sort::resistable),
    kind(44, sort::sleeping_mass),
    kind(45, sort::hp_ratio_des),
    kind(53, sort::elite),
    kind(56, sort::nearest_blocker),
    kind(57, sort::not_recovering),
    kind(59, sort::blocked_by_owner),
    kind(63, sort::resistable_even_full),
    kind(64, sort::linked_hp),
    kind(65, sort::sp_loss_hp),
    kind(75, sort::hp_fly_first),
];

const fn kind(
    number: i32,
    weigh: fn(&mut BattleController, InstanceId, &Reference) -> Option<Weights>,
) -> Sort {
    Sort { number, weigh }
}

/// The kind of sort `number`.
pub(crate) fn sorts(number: i64) -> Option<&'static Sort> {
    SORTS.iter().find(|sort| i64::from(sort.number) == number)
}

/// What `table` has for `class`.
pub(crate) fn find<T: Copy>(table: &[(&str, T)], class: &str) -> Option<T> {
    named(table, class).map(|(_, part)| part)
}

pub(crate) fn named<'a, T: Copy>(table: &[(&'a str, T)], class: &str) -> Option<(&'a str, T)> {
    table.iter().find(|(name, _)| *name == class).copied()
}
