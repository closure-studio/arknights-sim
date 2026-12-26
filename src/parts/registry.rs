//! What reads each class that the data names: a table for each kind of part, with one line for each
//! part. A class without a line is a missing part.
use super::node::NodeReader;
use super::node::buff::{clear_all_buffs, create_buff, finish_buff, finish_derived_buff};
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
use super::node::player::{
    add_temp_life_point, modify_character_limit, modify_cost, modify_life_point, modify_max_cost,
};
use super::node::projectile::{emit, finish_managed, from_managed, from_projectile};
use super::node::query::{assign_board, assign_count, check_contains, filter_by_stack};
use super::node::unit::{
    clear_sp, instant_kill, interrupt_skill, knockback, reborn, set_disappear, sp_show_buff,
    switch_mode, switch_side, trigger_ability,
};
use super::target::range::{self, RangeReader};
use super::target::selector::{self, SelectorReader};
use super::target::trigger::{self, TriggerReader};
use super::target::validator::{self, ValidatorReader};
use super::target::{sort, tile};
use crate::engine::{BattleController, InstanceId, Sort, TileFilter, Weights};

use super::{skill, talent};

pub(crate) const SKILLS: &[(&str, skill::Reader)] = &[
    ("CastSkill", skill::cast),
    ("CastSkillWithCost", skill::cost),
    ("RetriggerableCastSkillWithCost", skill::retrigger),
    ("CastSkillWithLimitTimes", skill::ammo),
    ("CastSkillWithSuspendable", skill::suspend),
    ("AutoCastablePassiveSkill", skill::auto_passive),
    ("PassiveSkill", skill::passive),
    ("AppearSkill", skill::appear),
    ("MultiAppearSkill", skill::multi_appear),
    ("AttachOrDetachSkill", skill::attach),
    ("ToggleSkill", skill::toggle),
    ("NextAtkAdditionSkill", skill::addition),
    ("ReplacementSkill", skill::replace),
    ("ReplacementSkillFixed", skill::fixed),
];
use skill::BehaviourReader::{Plain, Singles, Stages};
pub(crate) const SKILL_BEHAVIOURS: &[(&str, skill::BehaviourReader)] = &[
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
    ("ModifySpDataAfterSkillCast", Plain(skill::modify_sp)),
];
pub(crate) const TALENTS: &[(&str, talent::Reader)] = &[
    ("Talent", talent::ordinary),
    ("SkillInfluencedTalent", talent::influenced),
    ("TraitTalent", talent::modify_trait),
    ("ConstrainedTalent", talent::ordinary),
    ("SkillSyncedTalent", talent::synced),
    ("AppearTalent", talent::appear),
    ("AppearSyncedTalent", talent::presence),
    ("SilenceableTalent", talent::silence),
    ("ProbAdditionNextAtkTalent", talent::addition),
    ("ProbReplaceNextAtkTalent", talent::replace),
    ("RebornTalent", talent::reborn),
    ("ManualTriggerRebornTalent", talent::manual),
];

use super::node::skill as skill_node;
/// `Torappu.Battle.Action.Nodes+<class>, Assembly-CSharp`.
pub(crate) const SKILL_NODES: &[(&str, NodeReader)] = &[
    ("AmmoSkillCountModifier", skill_node::ammo),
    ("AssignEnemyMoveDistIntoBlackboard", skill_node::distance),
    (
        "AssignEnemyMoveSpeedByTotalDistIntoBlackboard",
        skill_node::speed,
    ),
    (
        "AssignSkillProgressToSharedBlackboard",
        skill_node::assign_progress,
    ),
    ("CheckIfDamageHasSharedFlags", skill_node::shared),
    ("CheckTargetSkillDurationType", skill_node::duration),
    ("CheckUnitInRebornState", skill_node::in_reborn),
    ("ForceEnterSkillOverloadProgress", skill_node::overload),
    ("LockCharacterSkillProgress", skill_node::lock),
    ("MarkCurrentHpRatio", skill_node::mark),
    (
        "ModifyCharacterSkillAbilityBlackboard",
        skill_node::modify_board,
    ),
    ("ModifySpData", skill_node::modify_data),
    ("RestoreCharacterSkillStates", skill_node::restore),
    ("SetCastSkillManualTriggerOnly", skill_node::manual),
    ("SetMultiAppearSkillPendingToCast", skill_node::pending),
    ("SetSkillCastWithNoSp", skill_node::free),
    ("SwitchSkillRangeIdModeIndex", skill_node::range),
    ("SwitchToRebornState", skill_node::reborn),
    ("TriggerAutoSkill", skill_node::auto),
    ("TriggerNightmareWake", skill_node::wake),
    ("TriggerSkill", skill_node::trigger),
    ("UnlockCharacterSkillProgress", skill_node::unlock),
    ("UpdateCharSkillSelectorByBlackboard", skill_node::selector),
];
pub(crate) const NODES: &[(&str, NodeReader)] = &[
    ("AOEDamage", aoe_damage),
    ("AddTempLifePoint", add_temp_life_point),
    ("AlwaysNext", always_next),
    ("ApplyElementHeal", element_heal),
    ("ApplyFixedElementDamage", element_damage),
    ("AssignBuffBlackboard", assign_board),
    ("AssignBuffCountIntoBlackboard", assign_count),
    ("AtkScaleUp", atk_scale_up),
    ("BlockDamage", block_damage),
    ("CheckBlocked", check_blocked),
    ("CheckContainsBuff", check_contains),
    ("CheckModifierContainsKey", check_key),
    ("CheckUnitCurrentMode", check_mode),
    ("ClearAllBuffs", clear_all_buffs),
    ("ClearCharacterSp", clear_sp),
    ("ConsumeTrySetHpZeroModifier", consume),
    ("CreateBuff", create_buff),
    ("DamageScale", damage_scale),
    ("EmitProjectile", emit),
    ("EmitProjectileFromManagedProjectiles", from_managed),
    ("EmitProjectileFromProjectile", from_projectile),
    ("Evade", evade),
    ("FilterByBuffStackCount", filter_by_stack),
    ("FinishAllBuffsWithCertainAbnormalFlag", finish_flagged),
    ("FinishAllStatusResistableBuffs", finish_resistable),
    ("FinishBuff", finish_buff),
    ("FinishBuffsById", finish_buffs),
    ("FinishBuffsByIdByBuffSource", finish_buffs_by_source),
    ("FinishDerivedBuff", finish_derived_buff),
    ("FinishDerivedBuffById", finish_derived_by_id),
    ("FinishManagedProjectiles", finish_managed),
    ("FinishOneBuffById", finish_one),
    ("HealViaMaxHpRatio", heal),
    ("IfElse", if_else),
    ("IfNot", if_not),
    ("IfTarget", if_target),
    ("InstantKill", instant_kill),
    ("InterruptCharacterSkill", interrupt_skill),
    ("IsConsumerOfTrySetHpZeroModifier", is_consumer),
    ("Knockback", knockback),
    ("ModifyAttributeDataRangeOverride", override_range),
    ("ModifyCharacterLimit", modify_character_limit),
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
    ("SetDisappear", set_disappear),
    ("SpShowBuff", sp_show_buff),
    ("SwitchMode", switch_mode),
    ("SwitchSide", switch_side),
    ("TriggerAbility", trigger_ability),
    ("TriggerBuffsByKeys", trigger_buffs),
    ("UpdateAbnormalResistanceModifier", set_resistance),
    ("UpdateAttributeRawData", overwrite_raw),
    ("UpdateBuffAttributeModifier", set_modifier),
    ("UpdateBuffPriorityBlackboardValues", set_priority),
    ("UpdateStackBuffMaxStackCnt", stack_limit),
    ("VertifyTarget", verify_target),
];

/// `Torappu.Battle.<class>` of a range. The others come with P6.
pub(crate) const RANGES: &[(&str, RangeReader)] = &[
    ("AutoLoadBoxRange", range::boxes),
    ("CircleRange", range::circle),
    ("ConstBoxRange", range::const_boxes),
    ("EmptyRange", range::empty),
    ("GlobalRange", range::global),
    ("GridPositionRange", range::grid),
    ("LiteCircleRange", range::lite_circle),
    ("PhysicsRange", range::physics),
];

/// `Torappu.Battle.<class>` of the selectors.
pub(crate) const SELECTORS: &[(&str, SelectorReader)] = &[
    ("AdvancedProjectileSelector", selector::of_projectiles),
    ("AdvancedSelector", selector::advanced),
    ("AdvancedSelectorWithEnemyOptions", selector::enemy_options),
    ("AdvancedSelectorWithinHpRatio", selector::within_hp_ratio),
    (
        "AdvancedSelectorWithinHpRatioInBb",
        selector::within_hp_ratio_of_board,
    ),
    ("BlockedOrAdvancedSelector", selector::blocked_or_advanced),
    (
        "SecondaryFilterAdvancedSelector",
        selector::secondary_filter,
    ),
    ("FilterAttackRangeCoverTileSelector", tile::coverage),
    ("GroupSelector", selector::group),
    ("InputTargetOnlySelector", selector::input_only),
    ("LatestDeployedAllyAttackRangeSelector", selector::latest),
    ("SelfSelector", selector::itself),
    ("TileSelector", tile::tiles),
];

/// `Torappu.Battle.<class>` of the triggers.
pub(crate) const TRIGGERS: &[(&str, TriggerReader)] = &[
    ("AlwaysTrigger", trigger::always),
    ("GroupTrigger", trigger::group),
    ("NeverTrigger", trigger::never),
    ("RangedSelectorTrigger", trigger::ranged),
    ("SelectorOrAlwaysTrigger", trigger::selects_or_always),
    ("SelectorTrigger", trigger::selects),
    ("TileTrigger", trigger::tiles),
];

/// `Torappu.Battle.<class>` of the validators.
pub(crate) const VALIDATORS: &[(&str, ValidatorReader)] = &[
    ("FilterGroupTagTargetValidator", validator::group_tag),
    ("FilterTargetUnitModeValidator", validator::mode),
    ("MultiTargetValidator", validator::multi),
    ("OblvnsAttackRangeValidator", validator::overlap),
    ("TargetValidator", validator::target),
    ("WithCooldownTargetValidator", validator::cooldown),
];

/// By the number of the TileSelector.FilterType.
static TILE_FILTERS: [TileFilter; 1] = [TileFilter {
    number: 0,
    shorten: tile::all,
}];

/// The kind of filter for tiles `number`.
pub(crate) fn tile_filters(number: i32) -> Option<&'static TileFilter> {
    TILE_FILTERS.iter().find(|filter| filter.number == number)
}

/// By the number of the FilterType, `_postFilter` of a selector. The others come with P6.
pub(crate) static SORTS: [Sort; 9] = [
    kind(0, sort::all),
    kind(2, sort::hp_ratio_asc),
    kind(3, sort::hp_ratio_not_full_asc),
    kind(4, sort::hatred_des),
    kind(6, sort::hatred_des_fly_first),
    kind(8, sort::def_des),
    kind(11, sort::dist_to_source_asc),
    kind(14, sort::random),
    kind(27, sort::mass_des),
];

const fn kind(
    number: i32,
    weigh: fn(&mut BattleController, InstanceId, InstanceId) -> Option<Weights>,
) -> Sort {
    Sort { number, weigh }
}

/// The kind of sort `number`.
pub(crate) fn sorts(number: i64) -> Option<&'static Sort> {
    SORTS.iter().find(|sort| i64::from(sort.number) == number)
}

/// What `table` has for `class`.
pub(crate) fn find<T: Copy>(table: &[(&str, T)], class: &str) -> Option<T> {
    let line = table.iter().find(|(name, _)| *name == class);
    line.map(|&(_, part)| part)
}
