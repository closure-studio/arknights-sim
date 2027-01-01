use super::{Site, find, flag, one_of, optional_key, target};
use crate::engine::{
    Attribute, BattleController, BlackboardValue, By, EnemyState, Flag, Fp, InstanceId,
    OptionsData, PlayerSide, Reason, TargetOptions,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::{BattleSide, Character, ELEMENTS, Element, FLAGS};
use crate::parts::target::Comparison;
use crate::parts::target::options::{PROFESSIONS, target_options};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::map::MotionMode;
use std::sync::Arc;

#[cfg(test)]
mod tests;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Condition {
    Motion(Target, bool),
    RouteMotion(Target, MotionMode),
    RouteEnd(Target),
    Hanging(Target),
    /// A text of whom the target is, which only an enemy has.
    Toast(Option<Target>),
    RootMask(Target, i32),
    Linked(Target, Target),
    OtherTokens(i32),
    Equal(Target, Target, bool),
    Available(Target, Comparison, i32),
    RemainingTime {
        owner: Target,
        key: Option<String>,
        compare: Comparison,
        threshold: String,
        default: f32,
    },
    RemainTime(f32),
    EnemyLevel(Target, i32),
    BlockedEnemyLevel(Target, i32, bool),
    EnemyLevelInRange {
        source: Target,
        mask: i32,
        options: Arc<OptionsData>,
        use_bb: bool,
    },
    SourceProjectileKey(Option<String>),
    GiantBoss(Target),
    SharedBoard {
        who: Target,
        key: Option<String>,
        rhs: f32,
        rhs_key: Option<String>,
        compare: Comparison,
    },
    Born(Target),
    ModifierTarget(crate::engine::TargetType),
    ModifierDelta(Option<crate::engine::TargetType>, crate::engine::DeltaType),
    RootHeight(Target, bool),
    Dice(String),
    Flag(Target, Flag, bool),
    AnyFlag(Target, Vec<i32>),
    Immune(Target, Flag, bool),
    Audio(Target, bool),
    Bgm(bool),
    ProjectileAudio(bool),
    FaceFront(bool),
    ValidToken(Target),
    Death(Target, Option<Reason>),
    PlayerSide {
        who: Target,
        source: Target,
        layer: bool,
        mine: bool,
        same: bool,
    },
    Side(Target, BattleSide),
    Height(Target, bool, bool),
    TileKey(Target, Vec<String>, bool),
    TileInfo(Target, i32),
    EnemyHud(Target),
    Mesh(Target),
    Shadow(Target),
    EffectTransform(Target),
    Disappeared(Target),
    Moving(Target),
    Velocity(Target),
    Alive(Target),
    CanAttack(Target),
    Character(Target),
    TargetCategory(Target, i32),
    CharacterOrTokenOrTrap(Target),
    Family(i32),
    AbilityName(String, bool),
    SpellCount(Comparison, Fp),
    ValidTargets(Comparison),
    AssignTargets(String),
    Id(Target, String, String, Vec<String>, bool),
    SpType(Target, i32),
    NextAttack(Target),
    Affecting(Target, bool, bool),
    TriggerCount(Target, bool, Comparison, i32),
    SkillIndex(Target, i32, bool),
    HasSp(Target, Comparison, String, i32),
    /// Of the state with this ID.
    State(Target, i32, bool),
    CharacterOnTile(Target, bool),
    Chess,
    AttackCount(Target, bool, String, Comparison),
    HpTrigger(Target, Comparison, f32, Option<String>),
    EnemyId(Target, Option<Vec<String>>, bool),
    Group(Target, String),
    EnemySkill(Target),
    Unbalanced(Target),
    Tag(Target, Option<String>, String),
    Profession(Target, i32, Option<String>),
    Hp(Target, Comparison, Threshold),
    Attribute(Target, Attribute, Comparison, Value),
    SpRatio(Target, Comparison, f32),
    EpRatio(Target, Comparison, f32),
    EpFull(Target, Option<Element>),
    StayStill(Target),
    Resistable(Target),
    Zero(String),
    /// Two texts of the board, whether they are to be equal, and whether without case.
    SameText(Target, [String; 2], bool, bool),
    AdvancedBuild(Target, i32),
    Float(String, f32),
    Text {
        key: String,
        other: Option<String>,
        literal: Option<String>,
        buff: Option<String>,
    },
    Board {
        who: Option<Target>,
        buff: Option<String>,
        key: String,
        indirect: Option<String>,
        other: Option<String>,
        default: Fp,
        compare: Comparison,
    },
}

#[derive(Debug)]
enum Threshold {
    Source(Target),
    Board(String, f32),
}

/// 27BA584, 2B8AE5C, 2BC2F44: Trap -> true; Enemy -> (!Move || hanging) && !Blink && !Unbalance && !Born && !Reborn.
pub(in crate::parts) fn stays_still(b: &BattleController, id: InstanceId) -> bool {
    if b.unit(id).class.token_data().is_some_and(|t| t.trap) {
        return true;
    }
    if !b.is_enemy(id) {
        return false;
    }
    let e = b.enemy(id);
    let state = e.state();
    (!matches!(state, Some(EnemyState::Move)) || e.move_hanging())
        && !matches!(
            state,
            Some(EnemyState::Blink | EnemyState::Unbalance | EnemyState::Born | EnemyState::Reborn)
        )
}
pub(in crate::parts) fn route_end(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::RouteEnd(target(o, "_targetType")?)))
}
pub(in crate::parts) fn hanging(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Hanging(target(o, "_ownerType")?)))
}
pub(in crate::parts) fn toast(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let shown = [
        "_toastType",
        "_seType",
        "_lastTime",
        "_descriptionUseStringTableKey",
        "_priority",
        "_toastKey",
    ];
    o.ignore(Unused::Battle, &shown);
    let mut asks = false;
    for name in ["_useTargetId", "_useTargetName", "_useTargetDescription"] {
        asks |= o.bool(name)?;
    }
    if !asks {
        o.ignore(Unused::Native, &["_target"]);
        return Ok(Box::new(Condition::Toast(None)));
    }
    Ok(Box::new(Condition::Toast(Some(target(o, "_target")?))))
}
pub(in crate::parts) fn stay_still(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::StayStill(target(o, "_target")?)))
}
pub(in crate::parts) fn ep_full(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let element = one_of(
        o,
        "_elementType",
        &[
            ("NONE", None),
            ("SANITY", Some(Element::Sanity)),
            ("WATER", Some(Element::Water)),
            ("FIRE", Some(Element::Fire)),
            ("DARK", Some(Element::Dark)),
            ("ANGER", Some(Element::Anger)),
        ],
        Data("require an ElementType"),
    )?;
    Ok(Box::new(Condition::EpFull(
        target(o, "_targetType")?,
        element,
    )))
}
pub(in crate::parts) fn motion(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Motion(
        target(o, "_targetType")?,
        one_of(
            o,
            "_mode",
            &[("WALK", true), ("FLY", false)],
            Data("require a motion mode"),
        )?,
    )))
}

pub(in crate::parts) fn route_motion(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::RouteMotion(
        target(o, "_targetType")?,
        one_of(
            o,
            "_mode",
            &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
            Data("require a motion mode"),
        )?,
    )))
}

pub(in crate::parts) fn root_mask(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::RootMask(
        target(o, "_ownerType")?,
        o.mask("_buildableMask", crate::parts::tile::ADVANCED)?,
    )))
}

pub(in crate::parts) fn dice(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Dice(o.string("_probKey")?.into())))
}

pub(in crate::parts) fn abnormal(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if o.word("_abnormalFlagKey")?.is_some() {
        return Err(o.reject("_abnormalFlagKey", Data("require a literal abnormal flag")));
    }
    Ok(Box::new(Condition::Flag(
        target(o, "_targetType")?,
        flag(o)?,
        o.bool("_isUnset")?,
    )))
}

pub(in crate::parts) fn flags(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let names = FLAGS.each_ref().map(|row| (row.name, row.flag as i32));
    Ok(Box::new(Condition::AnyFlag(
        target(o, "_targetType")?,
        o.members("_abnormalFlags", &names, Data("require abnormal flags"))?,
    )))
}

pub(in crate::parts) fn immune(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Immune(
        target(o, "_targetType")?,
        flag(o)?,
        o.bool("_isUnset")?,
    )))
}

pub(in crate::parts) fn bgm(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Bgm(o.bool("_needSourceStateRunning")?)))
}

pub(in crate::parts) fn projectile_audio(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::ProjectileAudio(
        o.word("_audioSignal")?.is_some(),
    )))
}

pub(in crate::parts) fn face_front(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::FaceFront(o.bool("_FroceFaceFront")?)))
}

pub(in crate::parts) fn valid_token(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::ValidToken(target(o, "_hostType")?)))
}

pub(in crate::parts) fn audio(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Audio(
        target(o, "_target")?,
        o.word("_audioSignal")?.is_some(),
    )))
}

pub(in crate::parts) fn death(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let reason = finish_reason(o)?;
    Ok(Box::new(Condition::Death(target(o, "_source")?, reason)))
}

pub(super) fn finish_reason(o: &mut Object<'_>) -> Result<Option<Reason>> {
    use Reason::*;
    // Entity.FinishReason (cs 490796), not the reason an ability ended.
    one_of(
        o,
        "_finishReason",
        &[
            ("NONE", None),
            ("REACH_EXIT", Some(ReachExit)),
            ("HP_ZERO", Some(HpZero)),
            ("FALLDOWN", Some(Falldown)),
            ("WITHDRAW", Some(Withdraw)),
            ("DEADLIKE_WITHDRAW", Some(DeadlikeWithdraw)),
            ("SILENT_WITHDRAW", Some(SilentWithdraw)),
            ("OTHER", Some(Other)),
            ("HP_ZERO_WITH_NO_SOURCE", Some(HpZeroWithNoSource)),
            ("REPLACED", Some(Replaced)),
            ("RESPAWN_SELF", Some(RespawnSelf)),
            ("MOVE_LIKE_RESPAWN_SELF", Some(MoveLikeRespawnSelf)),
            ("MOVE_LIKE_RESPAWN_EXTERNAL", Some(MoveLikeRespawnExternal)),
        ],
        Data("require an Entity.FinishReason"),
    )
}

pub(in crate::parts) fn player_side(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::PlayerSide {
        who: target(o, "_target")?,
        source: target(o, "_source")?,
        layer: o.bool("filterMapLayer")?,
        mine: o.bool("filterTargetPlayerSide")?,
        same: o.bool("filterSourcePlayerSide")?,
    }))
}

pub(in crate::parts) fn side(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Side(
        target(o, "_targetType")?,
        one_of(
            o,
            "_sideMask",
            &super::unit::SIDES,
            Data("require one side"),
        )?,
    )))
}

pub(in crate::parts) fn equal(o: &mut Object<'_>, explicit: bool) -> Node {
    let (a, b, both) = if explicit {
        ("_target1", "_target2", o.bool("_equalIfBothNull")?)
    } else {
        ("_lhsType", "_rhsType", true)
    };
    Ok(Box::new(Condition::Equal(
        target(o, a)?,
        target(o, b)?,
        both,
    )))
}

pub(in crate::parts) fn remaining_time(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = if o.bool("_useSnapshotBuff")? {
        o.ignore(Unused::Native, &["_buffKey"]);
        None
    } else {
        Some(o.string("_buffKey")?.into())
    };
    Ok(Box::new(Condition::RemainingTime {
        owner: target(o, "_ownerType")?,
        key,
        compare: Comparison::read(o, "_condType")?,
        threshold: o.string("_checkTimeKey")?.into(),
        default: o.float("_checkTime")?,
    }))
}

pub(in crate::parts) fn remain_time(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::RemainTime(
        o.float("_checkRemainTime")?,
    )))
}

pub(in crate::parts) fn available(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.ignore(Unused::Battle, &["_dontShowWarnning"]);
    Ok(Box::new(Condition::Available(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        o.int("_count")?,
    )))
}

pub(in crate::parts) fn other_tokens(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::OtherTokens(o.int("_minCnt")?)))
}

pub(in crate::parts) fn linked(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Linked(
        target(o, "_hostType")?,
        target(o, "_tokenType")?,
    )))
}

pub(in crate::parts) fn level(o: &mut Object<'_>, mask: bool) -> Node {
    let levels = &[
        ("NORMAL", 1),
        ("ELITE", 2),
        ("BOSS", 4),
        ("NONE", 0),
        ("ELITE_AND_NORMAL", 3),
        ("ELITE_AND_BOSS", 6),
        ("ALL", 7),
    ];
    let (field, values) = if mask {
        ("_targetLevelMask", &levels[..])
    } else {
        ("_targetLevelType", &levels[..3])
    };
    Ok(Box::new(Condition::EnemyLevel(
        target(o, "_targetType")?,
        one_of(o, field, values, Data("require an enemy level or its mask"))?,
    )))
}

/// CheckBlockEnemysLevelType 32F0834.
pub(in crate::parts) fn blocked_enemy_level(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let level = one_of(
        o,
        "_targetLevelType",
        &[("NORMAL", 0), ("ELITE", 1), ("BOSS", 2)],
        Data("require an enemy level type"),
    )?;
    Ok(Box::new(Condition::BlockedEnemyLevel(
        target(o, "_targetType")?,
        level,
        o.bool("isAND")?,
    )))
}

/// CheckEnemyLevelMaskInRange 32E7190.
pub(in crate::parts) fn enemy_level_in_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mask = one_of(
        o,
        "_targetLevelMask",
        &[
            ("NONE", 0),
            ("NORMAL", 1),
            ("ELITE", 2),
            ("ELITE_AND_NORMAL", 3),
            ("BOSS", 4),
            ("ELITE_AND_BOSS", 6),
            ("ALL", 7),
        ],
        Data("require an enemy level mask"),
    )?;
    let mut opts = o.get("_targetOptions")?.object()?;
    let options = target_options(&mut opts)?;
    Ok(Box::new(Condition::EnemyLevelInRange {
        source: target(o, "_sourceType")?,
        mask,
        options: Arc::new(options),
        use_bb: o.bool("_useBbRangeId")?,
    }))
}

/// CheckSourceProjectileKey 32822D8.
pub(in crate::parts) fn source_projectile_key(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::SourceProjectileKey(optional_key(
        o,
        "_projectileKey",
    )?)))
}

/// IsTargetGiantBoss 32E16F0.
pub(in crate::parts) fn giant_boss(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::GiantBoss(target(o, "_target")?)))
}

/// FilterByCharacterSharedBlackboard 32D4FEC.
pub(in crate::parts) fn shared_board(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::SharedBoard {
        who: target(o, "_target")?,
        key: optional_key(o, "_blackboardKey")?,
        rhs: o.get("_valueToCompare")?.float()?,
        rhs_key: optional_key(o, "_valueToCompareKey")?,
        compare: Comparison::read(o, "_condType")?,
    }))
}

pub(in crate::parts) fn born(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Born(target(o, "_ownerType")?)))
}

pub(in crate::parts) fn modifier_target(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::ModifierTarget(modifier_kind(o)?)))
}

pub(in crate::parts) fn modifier_delta(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    use crate::engine::DeltaType::*;
    let target = o.bool("_filterTargetType")?.then_some(modifier_kind(o)?);
    let delta = one_of(
        o,
        "_deltaType",
        &[("ADD", Add), ("MINUS", Minus), ("CANCELLED", Cancelled)],
        Data("require ADD, MINUS or CANCELLED"),
    )?;
    Ok(Box::new(Condition::ModifierDelta(target, delta)))
}

fn modifier_kind(o: &mut Object<'_>) -> crate::read::Result<crate::engine::TargetType> {
    use crate::engine::TargetType::*;
    one_of(
        o,
        "_modifierTargetType",
        &[
            ("HP", Hp),
            ("SP", Sp),
            ("EP", Ep),
            ("COST", Cost),
            ("LIFE_POINT", LifePoint),
            ("TRY_SET_HP_ZERO", TrySetHpZero),
        ],
        Data("require HP, SP, EP, COST, LIFE_POINT or TRY_SET_HP_ZERO"),
    )
}

fn highland(o: &mut Object<'_>) -> Result<bool> {
    one_of(
        o,
        "_heightType",
        &[("HIGHLAND", true), ("LOWLAND", false)],
        Data("require a tile height"),
    )
}

pub(in crate::parts) fn root_height(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::RootHeight(
        target(o, "_targetType")?,
        highland(o)?,
    )))
}

pub(in crate::parts) fn height(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Height(
        target(o, "_targetType")?,
        highland(o)?,
        o.bool("_isUnset")?,
    )))
}

pub(in crate::parts) fn tile_info(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::TileInfo(
        target(o, "_targetType")?,
        o.mask("_infoMask", crate::parts::env::TILE_INFO)?,
    )))
}

pub(in crate::parts) fn tile_key(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let keys = crate::read::every(
        o.get("_tileKey")?
            .items()?
            .map(|k| k.string().map(str::to_owned)),
    )?;
    Ok(Box::new(Condition::TileKey(
        target(o, "_targetType")?,
        keys,
        o.bool("_isExclude")?,
    )))
}

pub(in crate::parts) fn sp_ui(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.bool("_isShow")?;
    Ok(Box::new(Condition::EnemyHud(target(o, "_targetType")?)))
}

pub(in crate::parts) fn disable_hud(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::EnemyHud(target(o, "_target")?)))
}

pub(in crate::parts) fn effect_transform(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.bool("_enabled")?;
    let who = target(o, "_targetType")?;
    Ok(Box::new(Condition::EffectTransform(who)))
}
pub(in crate::parts) fn shadow(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.bool("_enabled")?;
    Ok(Box::new(Condition::Shadow(target(o, "_targetType")?)))
}

// 3351B98–BB8: like the renderer toggle, success requires only a Unit.
pub(in crate::parts) fn unit_shadow(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.bool("_enableShadow")?;
    Ok(Box::new(Condition::Mesh(target(o, "_targetType")?)))
}

pub(in crate::parts) fn mesh(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.bool("_rendererCurModeIndex")?;
    o.int("_rendererIndex")?;
    o.bool("_enable")?;
    o.bool("_exclusive")?;
    Ok(Box::new(Condition::Mesh(target(o, "_ownerType")?)))
}

pub(in crate::parts) fn entity_gone(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Disappeared(target(o, "_targetType")?)))
}

pub(in crate::parts) fn unit_gone(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Disappeared(target(o, "_ownerType")?)))
}

pub(in crate::parts) fn velocity(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Velocity(target(o, "_targetType")?)))
}

pub(in crate::parts) fn moving(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Moving(target(o, "_targetType")?)))
}

pub(in crate::parts) fn alive(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Alive(target(o, "_ownerType")?)))
}

pub(in crate::parts) fn can_attack(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::CanAttack(target(o, "_targetType")?)))
}

pub(in crate::parts) fn character(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Character(target(o, "_targetType")?)))
}

pub(in crate::parts) fn target_category(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let category = match o.string("_category")? {
        "DEFAULT" => OptionsData::DEFAULT,
        "TRAP_OR_ITEM" => 2,
        "OBSTACLE" => 4,
        _ => return Err(o.reject("_category", Data("require an EntityCategory"))),
    };
    Ok(Box::new(Condition::TargetCategory(
        target(o, "_targetType")?,
        category,
    )))
}

pub(in crate::parts) fn character_or_token_or_trap(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(Condition::CharacterOrTokenOrTrap(target(
        o,
        "_targetType",
    )?)))
}

pub(in crate::parts) fn spell_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.ignore(Unused::Native, &["_ownerType"]);
    Ok(Box::new(Condition::SpellCount(
        Comparison::read(o, "_condType")?,
        Fp::from_float(o.float("_compareValue")?),
    )))
}

pub(in crate::parts) fn filter_id(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Id(
        target(o, "_targetType")?,
        o.word("_filterIdKey")?.unwrap_or_default(),
        o.word("_filterId")?.unwrap_or_default(),
        o.words("_filterIds")?,
        o.bool("_isUnset")?,
    )))
}
pub(in crate::parts) fn assign_targets(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::AssignTargets(
        o.word("_targetKey")?.unwrap_or_default(),
    )))
}
pub(in crate::parts) fn valid_targets(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::ValidTargets(Comparison::read(
        o,
        "_condType",
    )?)))
}

pub(in crate::parts) fn ability_name(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::AbilityName(
        o.string("_abilityName")?.into(),
        o.bool("_useSearchName")?,
    )))
}

pub(in crate::parts) fn sp_type(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    use crate::{entity::Recovery, stage::SpSource};
    let [time, attack, hit, _] = Recovery::KEYS;
    let (a, h, t) = (
        SpSource::Attack as i32,
        SpSource::Hit as i32,
        SpSource::Time as i32,
    );
    let kind = one_of(
        o,
        "_spType",
        &[
            ("NONE", 0),
            (time, t),
            (attack, a),
            (hit, h),
            ("ATTACK_OR_DAMAGE", a | h),
            ("ALL", a | h | t),
        ],
        Data("require an SpType"),
    )?;
    Ok(Box::new(Condition::SpType(target(o, "_targetType")?, kind)))
}

pub(in crate::parts) fn next_attack(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::NextAttack(target(o, "_targetType")?)))
}

pub(in crate::parts) fn affecting(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Affecting(
        target(o, "_targetType")?,
        o.bool("_checkTargetHost")?,
        o.bool("_checkSpShowedBuff")?,
    )))
}
pub(in crate::parts) fn trigger_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::TriggerCount(
        target(o, "_target")?,
        o.bool("_useCurTriggerCnt")?,
        Comparison::read(o, "_compareType")?,
        o.int("_count")?,
    )))
}

pub(in crate::parts) fn family(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // Ability.FamilyGroupMask (cs 18880): ATTACK_OR_SKILL includes COMBAT.
    let mask = one_of(
        o,
        "_familyGroupMask",
        &[
            ("NONE", 0),
            ("ATTACK", 1),
            ("COMBAT", 2),
            ("ATTACK_OR_COMBAT", 3),
            ("SKILL", 4),
            ("ATTACK_OR_SKILL", 7),
            ("TALENT", 8),
            ("EXCEPT_GENERAL", 15),
            ("GENERAL", 16),
            ("ALL", 31),
        ],
        Data("require a FamilyGroupMask"),
    )?;
    Ok(Box::new(Condition::Family(mask)))
}

pub(in crate::parts) fn skill_index(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::SkillIndex(
        target(o, "_ownerType")?,
        o.int("_skillIndex")?,
        o.bool("_checkTargetHost")?,
    )))
}

pub(in crate::parts) fn has_sp(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::HasSp(
        target(o, "_ownerType")?,
        Comparison::read(o, "_condType")?,
        o.word("_checkKey")?.unwrap_or_default(),
        o.int("_checkHasSp")?,
    )))
}

pub(in crate::parts) fn attack_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::AttackCount(
        target(o, "_ownerType")?,
        o.bool("_checkSkillAbility")?,
        o.word("_countKey")?.unwrap_or_default(),
        Comparison::read(o, "_condType")?,
    )))
}
fn state(o: &mut Object<'_>, id: i32) -> Node {
    Ok(Box::new(Condition::State(
        target(o, "_ownerType")?,
        id,
        o.bool("_isUnset")?,
    )))
}
pub(in crate::parts) fn attack_state(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    state(o, Character::ATTACK)
}
pub(in crate::parts) fn combat_state(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    state(o, Character::COMBAT)
}
pub(in crate::parts) fn character_on_tile(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::CharacterOnTile(
        target(o, "_targetType")?,
        o.bool("_checkProfessionCategories")?,
    )))
}
pub(in crate::parts) fn same_text(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mut key = |name: &'static str| Ok(o.word(name)?.unwrap_or_default());
    let keys = [key("_valueKey")?, key("_valueKeyToCompare")?];
    Ok(Box::new(Condition::SameText(
        target(o, "_targetType")?,
        keys,
        o.bool("_checkIsEqual")?,
        o.bool("_useOrdinalIgnoreCase")?,
    )))
}
pub(in crate::parts) fn advanced_build(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let states = [("NONE", 0), ("IN_SPECIAL_BUILD", 1)];
    let mask = o.mask("_mask", &states)?;
    Ok(Box::new(Condition::AdvancedBuild(
        target(o, "_ownerType")?,
        mask,
    )))
}
pub(in crate::parts) fn chess(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.bool("_filterGolden")?;
    target(o, "_targetType")?;
    Ok(Box::new(Condition::Chess))
}

pub(in crate::parts) fn hp_trigger(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let min = if o.bool("_useMinHpRatio")? {
        o.word("_minHpKey")?
    } else {
        o.ignore(Unused::Native, &["_minHpKey"]);
        None
    };
    Ok(Box::new(Condition::HpTrigger(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        o.float("_hpRatioEachTime")?,
        min,
    )))
}

pub(in crate::parts) fn enemy_id(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let ids = if o.bool("_loadIdFromBb")? {
        o.ignore(Unused::Native, &["_filterIds"]);
        None
    } else {
        Some(o.words("_filterIds")?)
    };
    Ok(Box::new(Condition::EnemyId(
        target(o, "_targetType")?,
        ids,
        o.bool("_isUnset")?,
    )))
}

pub(in crate::parts) fn group(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Group(
        target(o, "_targetType")?,
        o.string("_groupTag")?.into(),
    )))
}

pub(in crate::parts) fn enemy_skill(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::EnemySkill(target(o, "_targetType")?)))
}

pub(in crate::parts) fn unbalanced(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Unbalanced(target(o, "_targetType")?)))
}

pub(in crate::parts) fn tag(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Tag(
        target(o, "_targetType")?,
        o.word("_bbKey")?,
        o.word("_filterTag")?.unwrap_or_default(),
    )))
}

pub(in crate::parts) fn profession(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if o.bool("_readProfessionFromBlackboard")? {
        return Err(o.reject(
            "_readProfessionFromBlackboard",
            Data("require a literal profession mask"),
        ));
    }
    // Serialized projectile actions also use comma-separated names without spaces (32D9F40).
    let mut mask = 0;
    for group in o.words("_profession")? {
        for name in group.split(',') {
            mask |= find(PROFESSIONS, name.trim())
                .ok_or_else(|| o.reject("_profession", Data("require a ProfessionCategory")))?;
        }
    }
    let sub = if o.bool("_checkSubProfession")? {
        Some(o.word("_subProfessions")?.unwrap_or_default())
    } else {
        o.ignore(Unused::Native, &["_subProfessions"]);
        None
    };
    Ok(Box::new(Condition::Profession(
        target(o, "_targetType")?,
        mask,
        sub,
    )))
}

impl BattleController {
    // Entity.get_spRatio 27B32A4: all charges, without the recovery timer.
    pub(crate) fn sp_ratio(&self, id: crate::engine::InstanceId) -> Fp {
        let sp = &self.unit(id).sp;
        (sp.value() / Fp::from(sp.max)).clamp(Fp::from(0), Fp::from(1))
    }
}

#[derive(Debug)]
enum Value {
    Integer(i32),
    Float(f32),
}

pub(in crate::parts) fn mass(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Attribute(
        target(o, "_target")?,
        Attribute::MassLevel,
        Comparison::read(o, "_condType")?,
        Value::Integer(0),
    )))
}

pub(in crate::parts) fn attribute(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let value = if o.bool("_useFloat")? {
        o.ignore(Unused::Native, &["_value"]);
        Value::Float(o.float("_valueFP")?)
    } else {
        o.ignore(Unused::Native, &["_valueFP"]);
        Value::Integer(o.int("_value")?)
    };
    Ok(Box::new(Condition::Attribute(
        target(o, "_target")?,
        super::buff::attribute(o)?,
        Comparison::read(o, "_condType")?,
        value,
    )))
}

pub(in crate::parts) fn ep_ratio(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::EpRatio(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        o.float("_epRatio")?,
    )))
}

pub(in crate::parts) fn resistable(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Resistable(target(o, "_targetType")?)))
}

pub(in crate::parts) fn sp_ratio(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::SpRatio(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        o.float("_spRatio")?,
    )))
}

pub(in crate::parts) fn hp(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let threshold = if o.bool("_useSourceHpRatio")? {
        o.ignore(Unused::Native, &["_blackboardPrefix", "_value"]);
        Threshold::Source(target(o, "_sourceType")?)
    } else {
        o.ignore(Unused::Native, &["_sourceType"]);
        let prefix = o
            .word("_blackboardPrefix")?
            .unwrap_or_default()
            .to_lowercase();
        Threshold::Board(format!("{prefix}hp_ratio"), o.float("_value")?)
    };
    Ok(Box::new(Condition::Hp(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        threshold,
    )))
}

pub(in crate::parts) fn zero(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.ignore(Unused::Battle, &["_noVarShowWarning"]);
    Ok(Box::new(Condition::Zero(o.string("_var")?.into())))
}

pub(in crate::parts) fn float(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Float(
        o.word("_var")?.unwrap_or_default(),
        o.float("_compareValue")?,
    )))
}

pub(in crate::parts) fn text(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let buff = if o.bool("_useBuffBlackboard")? {
        Some(o.word("_buffKey")?.unwrap_or_default())
    } else {
        o.ignore(Unused::Native, &["_buffKey"]);
        None
    };
    Ok(Box::new(Condition::Text {
        key: o.string("_var")?.into(),
        other: o.word("_compareBBKey")?,
        literal: o
            .get("_compareValue")?
            .nullable_string()?
            .map(str::to_owned),
        buff,
    }))
}

pub(in crate::parts) fn execute_board(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    board_check(o, None, None, None)
}

pub(in crate::parts) fn board(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let buff = if o.bool("_anotherBuff")? {
        Some(o.word("_buffKey")?.unwrap_or_default())
    } else {
        o.ignore(Unused::Native, &["_buffKey"]);
        None
    };
    let who = target(o, "_targetType")?;
    let indirect = o.word("_blackboardKeyFromBb")?;
    board_check(o, Some(who), buff, indirect)
}

fn board_check(
    o: &mut Object<'_>,
    who: Option<Target>,
    buff: Option<String>,
    indirect: Option<String>,
) -> Node {
    Ok(Box::new(Condition::Board {
        who,
        buff,
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        indirect,
        other: o.word("_anotherKeyToCompare")?,
        default: Fp::from(o.int("_valueToCompare")?),
        compare: Comparison::read(o, "_condType")?,
    }))
}

pub(super) fn hp_ratio(b: &BattleController, s: &Snapshot, who: Target) -> Option<Fp> {
    let u = b.unit(b.action_target(s, who)?);
    Some((u.hp / u.max_hp()).clamp(Fp::from(0), Fp::from(1)))
}

impl ActionNode for Condition {
    fn allowed_source(&self) -> SourceType {
        match self {
            Self::Height(..) => BUFF | crate::engine::action::FROM_ABILITY,
            Self::Linked(..)
            | Self::OtherTokens(_)
            | Self::Born(..)
            | Self::SkillIndex(..)
            | Self::HasSp(..)
            | Self::AttackCount(..)
            | Self::State(..)
            | Self::RemainTime(_) => BUFF,
            _ => ALL,
        }
    }

    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 32F30E8 → 2B7D79C → 29765F0: main route, not the live motion or movement cursor.
            Self::RouteMotion(who, mode) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_enemy(id) && b.cursor(b.main_cursor(id)).data.mode == *mode),
            // 32E041C: of the main route too, whatever the enemy follows now.
            Self::RouteEnd(who) => b.action_target(s, *who).is_some_and(|id| {
                b.is_enemy(id) && b.cursor(b.main_cursor(id)).data.end == b.grid(id)
            }),
            // 32F2480 → 2B8AC90
            Self::Hanging(who) => b.action_target(s, *who).is_some_and(|id| {
                b.is_enemy(id)
                    && b.enemy(id).state() == Some(EnemyState::Move)
                    && b.enemy(id).hanging
            }),
            // 3375E1C: the enemy table has every enemy of a stage.
            Self::Toast(who) => {
                who.is_none_or(|who| b.action_target(s, who).is_some_and(|id| b.is_enemy(id)))
            }
            // 32F8774–32F88F0: every bit must be present in the live options.
            Self::RootMask(who, mask) => b
                .action_target(s, *who)
                .and_then(|id| b.root_tile(id))
                .is_some_and(|g| mask & !b.tile(g).conditions == 0),
            // 32F2EF8 / 27AFDEC: on_ground applies the two overrides only to enemies.
            Self::Motion(who, walk) => b.action_target(s, *who).is_some_and(|id| {
                let flags = &b.unit(id).attributes.flags;
                let grounded = flags.is_ground_bound() || (!flags.levitates() && b.on_ground(id));
                grounded == *walk
            }),
            // 32E4A8C differs from 32F5750 only when both targets are absent.
            Self::Equal(left, right, both) => {
                let a = b.action_target(s, *left);
                let c = b.action_target(s, *right);
                a == c && (*both || a.is_some())
            }
            // 32D61D4–32D62C4: no owner fails, but a missing buff passes in either branch.
            Self::RemainingTime {
                owner,
                key,
                compare,
                threshold,
                default,
            } => {
                let Some(id) = b
                    .action_target(s, *owner)
                    .filter(|&id| b.any_unit(id).is_some())
                else {
                    return false;
                };
                let buff = match key {
                    Some(key) => b.enabled_buffs(id, key, By::Anyone).next(),
                    None => s.buff,
                };
                buff.and_then(|p| b.unit(p.target).buffs.state(p.uid))
                    .is_none_or(|buff| {
                        let time = board
                            .and_then(|v| b.board(Some(v)).number(threshold))
                            .unwrap_or(*default);
                        compare.test(buff.remaining, Fp::from_float(time))
                    })
            }
            // 32D15D8: requires snapshot.buff and MathUtil.LE(remainingTime, FP(_checkRemainTime)).
            Self::RemainTime(limit) => s
                .buff
                .and_then(|p| b.unit(p.target).buffs.state(p.uid))
                .is_some_and(|buff| buff.remaining.at_most(Fp::from_float(*limit))),
            // 32EEEF4 / 2A555F0 counts charges without checking whether the skill can start.
            Self::Available(who, cmp, default) => {
                let (Some(id), Some(_)) =
                    (b.operator(s, *who).filter(|&id| b.has_skill(id)), board)
                else {
                    return false;
                };
                let cost = b.skill(id).config.cost;
                let count = if cost < 1 {
                    0
                } else {
                    (b.unit(id).sp.value() / Fp::from(cost)).as_int()
                };
                cmp.test(
                    Fp::from(count),
                    b.board(board)
                        .number("cnt")
                        .map_or(Fp::from(*default), Fp::from_float),
                )
            }
            // 32CA660: count all sides by the source's forward link, excluding this instance.
            Self::OtherTokens(min) => {
                let Some(owner) = b.operator(s, Target::BuffOwner) else {
                    return false;
                };
                let data = b.character_data(owner);
                if data.linked == 0 || !data.is_token() {
                    return false;
                }
                let Some(host) = b.operator(s, Target::BuffSource) else {
                    return false;
                };
                let host = b.character_data(host);
                if host.is_token() {
                    return false;
                }
                let least = b.board(board).int("cnt").unwrap_or(*min);
                let others = b.tables().all().iter().filter(|&&id| {
                    id != owner && crate::parts::checker::live_card(b, id, host.linked)
                });
                others.count() as i32 >= least
            }
            // 32D43C4: a missing text is an empty one.
            Self::SameText(who, keys, equal, any_case) => {
                if b.action_target(s, *who).is_none() || keys.iter().any(String::is_empty) {
                    return false;
                }
                let [a, c] = keys.each_ref().map(|key| b.board(board).text(key));
                let (a, c) = (a.unwrap_or_default(), c.unwrap_or_default());
                let same = if *any_case {
                    a.eq_ignore_ascii_case(c)
                } else {
                    a == c
                };
                same == *equal
            }
            // 333F6B4.
            Self::AdvancedBuild(who, mask) => b
                .operator(s, *who)
                .is_some_and(|id| mask & !b.character(id).advanced_build == 0),
            // 32CAC0C / 2BF823C: both links must exist; only one has to match a card.
            Self::Linked(host, token) => {
                let (Some(h), Some(t)) = (b.operator(s, *host), b.operator(s, *token)) else {
                    return false;
                };
                let (a, c) = (b.character_data(h).linked, b.character_data(t).linked);
                a != 0 && c != 0 && (c == b.character(h).card_uid || a == b.character(t).card_uid)
            }
            // 32E01C8 / 32DFF6C: a single level is a one-bit mask.
            Self::EnemyLevel(who, mask) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_enemy(id) && mask & (1 << b.enemy(id).level_type) != 0),
            // 32F0834: returns false if target is not a Character or blocks no enemies.
            Self::BlockedEnemyLevel(who, level, is_and) => {
                let Some(id) = b.operator(s, *who) else {
                    return false;
                };
                let blocked = b.blocked_by(id);
                if blocked.is_empty() {
                    return false;
                }
                if *is_and {
                    blocked.into_iter().all(|e| b.enemy(e).level_type == *level)
                } else {
                    blocked.into_iter().any(|e| b.enemy(e).level_type == *level)
                }
            }
            // 32E7190 / 32E796C / 2BD1D88: mode range (or BB range_id), same mapLayer, alive Enemy.
            Self::EnemyLevelInRange {
                source,
                mask,
                options,
                use_bb,
            } => {
                let Some(src) = b
                    .action_target(s, *source)
                    .filter(|&id| b.any_unit(id).is_some())
                else {
                    return false;
                };
                let unit = b.unit(src);
                let mode_range = b.mode_range_id(src, unit.mode).map(|key| &**key);
                let range = if *use_bb {
                    b.board(board).text("range_id").or(mode_range)
                } else {
                    mode_range
                };
                let Some(range) = range.filter(|r| !r.is_empty()) else {
                    return false;
                };
                let opts = TargetOptions::bind(Arc::clone(options), b, src);
                let layer = unit.map_layer;
                b.find_on_tiles(range, b.grid(src), unit.direction, &opts)
                    .into_iter()
                    .any(|id| {
                        b.is_enemy(id)
                            && b.unit(id).map_layer == layer
                            && b.alive(id)
                            && (mask & (1 << b.enemy(id).level_type)) != 0
                    })
            }
            // 32822D8: checks snapshot.projectile.key (skin originalKey replacement deferred).
            Self::SourceProjectileKey(key) => {
                let Some(key) = key.as_deref() else {
                    return false;
                };
                s.projectile.is_some_and(|id| &*b.shot(id).data.key == key)
            }
            // 32E16F0 / 2B7B324 / 2BA2524.
            Self::GiantBoss(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_enemy(id) && b.is_giant_boss(id)),
            // 32D4FEC: compares sharedData.blackboard FP value against BB or literal float.
            Self::SharedBoard {
                who,
                key,
                rhs,
                rhs_key,
                compare,
            } => {
                let Some(id) = b.operator(s, *who) else {
                    return false;
                };
                let Some(key) = key.as_deref() else {
                    return false;
                };
                let lhs = Fp::from_float(b.shared_data(id).number(key).unwrap_or(0.));
                let rhs_f = rhs_key
                    .as_deref()
                    .and_then(|k| b.board(board).number(k))
                    .unwrap_or(*rhs);
                compare.test(lhs, Fp::from_float(rhs_f))
            }
            // 32F222C / 2B7B184: the committed state, not the requested one.
            Self::Born(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_enemy(id) && b.enemy(id).state() == Some(EnemyState::Born)),
            // 3278F40 does not test cancellation or the sign of the change.
            Self::ModifierTarget(kind) => s.modifier.target_type() == *kind,
            Self::ModifierDelta(kind, delta) => {
                kind.is_none_or(|k| k == s.modifier.target_type())
                    && s.modifier.effective_delta() == *delta
            }
            // 32F850C accepts enemies as well as characters.
            Self::RootHeight(who, high) => b
                .action_target(s, *who)
                .and_then(|id| b.root_tile(id))
                .is_some_and(|at| b.tile(at).highland == *high),
            // 32859B4, 29CEA88, 3B38F08.
            Self::Dice(key) => b.dice(b.fp(board, key, 0.).as_float()),
            // 32CE9E4: not Unit.stunned(), which also tests STUNNED_NO_AMPLIFY_DAMAGE.
            Self::Flag(who, flag, unset) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).has(*flag) != *unset),
            // 32CEC5C.
            Self::AnyFlag(who, flags) => b.action_target(s, *who).is_some_and(|id| {
                flags
                    .iter()
                    .any(|&i| b.unit(id).has(FLAGS[i as usize].flag))
            }),
            // 32CEF9C, 27005B8.
            Self::Immune(who, flag, unset) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).attributes.flags.immune(*flag) != *unset),
            // 3333128: camera culling inside PlayAudioAtPos (26E3B50) cannot change success.
            Self::Audio(who, signal) => b.action_target(s, *who).is_some() && *signal,
            // 33334C8, 27AF094: only the branch result matters to the simulation.
            Self::Bgm(running) => {
                s.source.is_some_and(|id| !running || b.alive_or_reborn(id))
                    && b.board(board).text("bgm").is_some()
            }
            // 3333724: PlayAudioAtPos has no battle side effects.
            Self::ProjectileAudio(signal) => *signal && s.projectile.is_some(),
            // 3254E4C → 26A4140: the animator keeps the flag and does not turn at once.
            Self::FaceFront(on) => {
                let animated = |&id: &crate::engine::InstanceId| {
                    b.is_character(id) && b.character(id).has_two_faces()
                };
                let Some(id) = s.target.filter(animated) else {
                    return false;
                };
                b.unit_mut(id).front_only = *on;
                true
            }
            // 32CA334–32CA480: FetchTokenOrHost caps the list before checking alive.
            Self::ValidToken(who) => b
                .action_target(s, *who)
                .filter(|&id| b.is_character(id))
                .is_some_and(|id| {
                    b.token_or_host(id)
                        .take(128)
                        .any(|t| b.is_character(t) && b.alive(t))
                }),
            // 32F50D4.
            Self::Death(who, reason) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).finish_reason == *reason),
            // 3279FD4, 27AEDF4, 2B5C514: isMine is always true for an enemy.
            Self::PlayerSide {
                who,
                source,
                layer,
                mine,
                same,
            } => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let current = b.game().unwrap().run.current;
                if current == PlayerSide::Default {
                    return true;
                }
                let side = b.unit(id).player_side;
                (!layer
                    || b.root_tile(id)
                        .is_some_and(|g| b.mode.player_side_on_map(b, id, g) == current))
                    && (!mine || b.is_enemy(id) || side == PlayerSide::Default || side == current)
                    && (!same
                        || b.action_target(s, *source)
                            .is_none_or(|other| b.unit(other).player_side == side))
            }
            // 32E5048: absolute equality, not a relative target mask.
            Self::Side(who, side) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).side == *side),
            // 32F9D74 / 299600C: ContainsInfoMask needs every bit; tile_marked tests any bit.
            Self::TileInfo(who, mask) => b
                .action_target(s, *who)
                .and_then(|id| b.root_tile(id))
                .is_some_and(|at| {
                    crate::parts::env::TILE_INFO
                        .iter()
                        .all(|&(_, bit)| mask & bit == 0 || b.tile_marked(at, bit))
                }),
            // 32F8234 / 32F7C6C: a missing root fails even the inverted tests.
            Self::Height(who, high, unset) => b
                .operator(s, *who)
                .and_then(|id| b.root_tile(id))
                .is_some_and(|at| (b.tile(at).highland == *high) != *unset),
            Self::TileKey(who, keys, exclude) => b
                .action_target(s, *who)
                .and_then(|id| b.root_tile(id))
                .is_some_and(|at| keys.iter().any(|k| k == &*b.tile(at).key) != *exclude),
            // 32167DC: both setting and clearing require the serialized Transform.
            Self::EffectTransform(who) => b
                .action_target(s, *who)
                .and_then(|id| b.any_unit(id))
                .is_some_and(|u| u.combat.tree.effect_transform),
            // 3216A40: SetActiveIfNecessary is visual; the return depends on the reference.
            Self::Shadow(who) => b
                .action_target(s, *who)
                .and_then(|id| b.any_unit(id))
                .is_some_and(|u| u.combat.tree.shadow),
            // 3351020: a renderer toggle is visual, and even a unit without that animator succeeds.
            Self::Mesh(who) => b
                .action_target(s, *who)
                .and_then(|id| b.any_unit(id))
                .is_some(),
            // 334D2B0 / 321757C: only hudPluginMask (2B79EF8) reads these flags.
            Self::EnemyHud(who) => b.action_target(s, *who).is_some_and(|id| b.is_enemy(id)),
            // 32F2B2C, 32F44AC: both read the flag, not the current FSM state.
            Self::Disappeared(who) => b
                .action_target(s, *who)
                .and_then(|id| b.any_unit(id))
                .is_some_and(|u| u.disappeared),
            // 32E3A7C
            // IfEnemyIsMoving 32E37B0, get_velocity 2B7CDB0: rigidbody, not steering.
            Self::Velocity(who) => b.action_target(s, *who).is_some_and(|id| {
                if !b.is_enemy(id) {
                    return false;
                }
                let (x, y) = b.velocity(id);
                (x * x + y * y).sqrt() > 0.1
            }),
            Self::Moving(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_enemy(id) && b.moves_by_itself(id)),
            // 32F3A98
            Self::Alive(who) => b.action_target(s, *who).is_some_and(|id| b.alive(id)),
            // 32F1868
            Self::CanAttack(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).can_attack()),
            // 32DABFC / 2BF925C / 2BF7BE0: profession subset, not merely a Character cast.
            Self::Character(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_character(id) && b.profession(id) & !639 == 0),
            Self::TargetCategory(who, category) => b.action_target(s, *who).is_some_and(|id| {
                let actual = if b.is_enemy(id) {
                    OptionsData::DEFAULT
                } else {
                    b.character(id).category
                };
                actual & category != 0
            }),
            // 32DAD84 casts to Character, including its Token and Trap subclasses.
            Self::CharacterOrTokenOrTrap(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_character(id)),
            // 32CDB08: the event ability, independent of _ownerType.
            Self::SpellCount(cmp, value) => s.ability.as_ref().is_some_and(|a| {
                let a = b.ability(a);
                a.meta.standard && cmp.test(Fp::from(a.cast.spells), *value)
            }),
            // 32E24B8–2564: unset negates the union, never a missing target.
            Self::Id(who, key, fallback, ids, unset) => {
                b.action_target(s, *who).is_some_and(|id| {
                    let actual = b.unit_key(id);
                    let wanted = board
                        .and_then(|h| b.board(Some(h)).text(key))
                        .unwrap_or(fallback);
                    (actual == wanted || ids.iter().any(|k| k == actual)) != *unset
                })
            }
            // 32DF150–2EC: the chosen channel's raw cast list, not the event's living targets.
            Self::AttackCount(who, skill, key, op) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_character(id)) else {
                    return false;
                };
                let a = if *skill {
                    b.has_skill(id).then(|| b.main_skill(id))
                } else {
                    b.channel(id, crate::engine::ability::Channel::Attack)
                };
                a.and_then(|a| b.ability(&a).locked_targets())
                    .is_some_and(|targets| {
                        let count = b.board(board).int(key).unwrap_or(0);
                        op.test(Fp::from(targets.len() as i32), Fp::from(count))
                    })
            }
            // 3255744, 31ABBC8: count live entries in this cast, including duplicates.
            Self::ValidTargets(_) | Self::AssignTargets(_) => {
                let Some(targets) = s
                    .ability
                    .as_ref()
                    .and_then(|a| b.ability(a).locked_targets())
                else {
                    return false;
                };
                let n = targets
                    .iter()
                    .filter(|p| p.lock(b).is_some_and(|id| b.alive(id)))
                    .count();
                match self {
                    Self::ValidTargets(cmp) => cmp.test(Fp::from(n as i32), b.fp(board, "cnt", 0.)),
                    Self::AssignTargets(key) if !key.is_empty() => {
                        b.write(board, key, BlackboardValue::Number(n as f32));
                        true
                    }
                    _ => false,
                }
            }
            // 32CD918: searchName has already resolved the alias in the prefab reader.
            Self::AbilityName(name, search) => s.ability.as_ref().is_some_and(|a| {
                let m = &b.ability(a).meta;
                let actual = if *search { &m.name } else { &m.object_name };
                actual.as_ref() == name
            }),
            // 32F6388: exact type, unlike ModifySp's mask.
            Self::SpType(who, kind) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).sp.kinds == *kind),
            // 32ED654–32ED920: the skill's ability itself, not the current attack channel.
            Self::NextAttack(who) => b.action_target(s, *who).is_some_and(|id| {
                b.is_character(id)
                    && b.has_skill(id)
                    && b.skill(id).class.next_attack()
                    && s.ability.as_ref() == Some(&b.main_skill(id))
            }),
            // 32EDCA8: the displayed buff belongs to the selected host, the countdown to the original target.
            Self::Affecting(who, host, show) => b.operator(s, *who).is_some_and(|id| {
                let selected = if *host { b.fetch_host(id) } else { Some(id) };
                selected.is_some_and(|unit| {
                    b.has_skill(unit) && b.skill_affecting(unit)
                        || *show && b.has_sp_showed_buff(unit) && !b.unit(id).sp_countdown
                })
            }),
            // 32EF5C0: even a request for the current count falls back if the skill is absent.
            Self::TriggerCount(who, current, cmp, n) => b.operator(s, *who).is_some_and(|id| {
                let count = if *current && b.has_skill(id) {
                    b.skill(id).state.count
                } else {
                    b.shared(id).skill_count
                };
                cmp.test(Fp::from(count), Fp::from(*n))
            }),
            // 32CD73C / 9A19A78
            Self::Family(mask) => s
                .ability
                .as_ref()
                .is_some_and(|a| mask & (1 << b.ability(a).family as u32) != 0),
            // 32EE824.
            Self::SkillIndex(who, index, host) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let owner = if *host { b.host_of(id) } else { Some(id) };
                owner.is_some_and(|id| {
                    b.is_character(id) && *index >= 0 && b.character_data(id).member.skill == *index
                })
            }
            // 32D1300
            Self::HasSp(who, cmp, key, fallback) => {
                s.buff.is_some()
                    && b.action_target(s, *who).is_some_and(|id| {
                        cmp.test(
                            b.unit(id).sp.value(),
                            Fp::from(b.board(board).int(key).unwrap_or(*fallback)),
                        )
                    })
            }
            // 32F3FC4 / 2B5D9D8 / 2B7AE50
            // 2B7AEDC / 2B5DA64 for COMBAT, which is not whether the unit is blocked.
            Self::State(who, state, unset) => b
                .action_target(s, *who)
                .and_then(|id| b.any_unit(id))
                .is_some_and(|u| (u.machine.current() == *state) != *unset),
            // 333DA50 with mask 0x27F of 333DBFC: neither a token nor a trap.
            Self::CharacterOnTile(who, operators) => b
                .action_target(s, *who)
                .and_then(|id| b.root_tile(id))
                .and_then(|at| b.bottom(at))
                .is_some_and(|id| !operators || b.profession(id) & !0x27f == 0),
            // 318BF68 → 2CDFFF0: only the auto chess modes, none of which `MODES` has, give an instance ID.
            Self::Chess => false,
            // 32DF9FC / 2B868AC: Entity.id is data.key, not the level alias.
            Self::EnemyId(who, ids, unset) => b
                .action_target(s, *who)
                .filter(|&id| b.is_enemy(id))
                .is_some_and(|id| {
                    let key = b.unit_key(id);
                    let found = match ids {
                        None => b.board(board).text("enemy_key") == Some(key),
                        Some(ids) => ids.iter().any(|k| k == key),
                    };
                    found != *unset
                }),
            // 32D9578: tag only gates the lookup. CheckGroupTag uses the literal, not token filter tags.
            Self::Group(who, tag) => b.action_target(s, *who).is_some_and(|id| {
                b.is_character(id)
                    && !b.board(board).text("tag").unwrap_or(tag).is_empty()
                    && b.character_data(id).tags.contains(tag)
            }),
            // 32EE5D0 / 2B7FD40: check every skill, even one no longer selected by the mode.
            Self::EnemySkill(who) => b.action_target(s, *who).is_some_and(|id| {
                b.is_enemy(id)
                    && b.enemy(id)
                        .skills
                        .iter()
                        .any(|skill| b.affecting(&skill.ability))
            }),
            // 32F28D8, 2B7ACDC: the current state, not a pending push.
            Self::Unbalanced(who) => b.action_target(s, *who).is_some_and(|id| {
                b.is_enemy(id) && b.enemy(id).state() == Some(EnemyState::Unbalance)
            }),
            // 32E1E50: enemy and trap filter tags (2B7F9D0, 2BC2E98), not group tags.
            Self::Tag(who, key, fallback) => b.action_target(s, *who).is_some_and(|id| {
                let tag = key
                    .as_ref()
                    .and_then(|k| b.board(board).text(k))
                    .unwrap_or(fallback);
                if tag.is_empty() {
                    return false;
                }
                let matches = |name: &String| name == tag;
                if b.is_enemy(id) {
                    b.enemy(id).tags.iter().any(matches)
                } else {
                    b.character_data(id)
                        .token
                        .as_ref()
                        .is_some_and(|t| t.filter_tags.iter().any(matches))
                }
            }),
            // 32DA060, 2BF7BE0.
            Self::Profession(who, mask, sub) => b.operator(s, *who).is_some_and(|id| {
                b.profession(id) & !mask == 0
                    && sub.as_ref().is_none_or(|fallback| {
                        let names = b.board(board).text("sub_profession").unwrap_or(fallback);
                        !names.is_empty() && names.contains(&b.character_data(id).sub_profession)
                    })
            }),
            // 32D2A30 / 32D1F98: only the threshold can be rounded down.
            Self::Attribute(who, attr, cmp, value) => b.action_target(s, *who).is_some_and(|id| {
                let rhs = match value {
                    Value::Integer(n) => Fp::from(b.board(board).int("value").unwrap_or(*n)),
                    Value::Float(f) => b.fp(board, "value", *f),
                };
                cmp.test(b.unit(id).get(*attr), rhs)
            }),
            // 32D2CD4
            // 32D77AC → 27B89FC → 27557AC.
            Self::Resistable(who) => b
                .action_target(s, *who)
                .is_some_and(|id| crate::parts::target::sort::has_resistable(b, id)),
            // 32F26D4
            Self::StayStill(who) => b
                .action_target(s, *who)
                .is_some_and(|id| stays_still(b, id)),
            // 32D17F0, 27AF360: CheckTargetEpIsFull::Execute and Entity::get_epIsFull.
            Self::EpFull(who, element) => b.action_target(s, *who).is_some_and(|id| {
                let max = b.max_ep(id);
                let ep = &b.unit(id).ep;
                match element {
                    Some(e) => max.at_most(ep.left(*e)),
                    None => ELEMENTS.iter().all(|&e| !ep.left(e).below(max)),
                }
            }),
            // 32D22A0: recovery counts as full, even with a depleted gauge.
            Self::EpRatio(who, compare, fallback) => b.action_target(s, *who).is_some_and(|id| {
                let max = b.max_ep(id);
                if max <= Fp::from(0) {
                    return false;
                }
                let ep = &b.unit(id).ep;
                let ratio = if ep.recovering {
                    Fp::from(1)
                } else {
                    ep.minimum(max) / max
                };
                compare.test(ratio, b.fp(board, "ep_ratio", *fallback))
            }),
            Self::SpRatio(who, compare, fallback) => b
                .action_target(s, *who)
                .is_some_and(|id| compare.test(b.sp_ratio(id), b.fp(board, "sp_ratio", *fallback))),
            // 32D3204: skip already crossed thresholds with one write, not repeated triggers.
            Self::HpTrigger(who, cmp, fallback, min) => {
                let Some(mut hp) = hp_ratio(b, s, *who) else {
                    return false;
                };
                let times = b.board(board).int("times").unwrap_or(1);
                let step = b.fp(board, "hp_ratio", *fallback);
                if let Some(key) = min {
                    hp =
                        Fp::from_float(hp.as_float().max(b.board(board).number(key).unwrap_or(0.)));
                }
                let loss = b.fp(board, "max_hp_ratio", 1.) - hp;
                if !hp.above(Fp::from(0)) || !cmp.test(loss, Fp::from(times) * step) {
                    return false;
                }
                let next = (loss / step).as_int().max(0).wrapping_add(1);
                b.write(board, "times", BlackboardValue::Number(next as f32));
                true
            }
            // 32D26C4, 27B2FE4.
            Self::Hp(who, compare, threshold) => {
                let Some(lhs) = hp_ratio(b, s, *who) else {
                    return false;
                };
                match threshold {
                    Threshold::Source(source) => {
                        hp_ratio(b, s, *source).is_some_and(|rhs| compare.test(lhs, rhs))
                    }
                    Threshold::Board(key, default) => compare.test(lhs, b.fp(board, key, *default)),
                }
            }
            // 3196988 / 99E9F3C
            Self::Zero(key) => b.fp(board, key, 0.).near(Fp::from(0)),
            // 3197AE0, 99E50D0: empty/missing/string key fails even for 0; raw f32 tolerance 1e-5.
            Self::Float(key, value) => {
                !key.is_empty()
                    && b.board(board)
                        .number(key)
                        .is_some_and(|v| (v - *value).abs() <= 1e-5_f32)
            }
            // 3197298: both strings come from the selected board. A null literal isn't "".
            Self::Text {
                key,
                other,
                literal,
                buff,
            } => {
                let selected = match buff {
                    None => board,
                    Some(name) => s.buff.filter(|_| !name.is_empty()).and_then(|own| {
                        b.enabled_buffs(own.target, name, By::Anyone)
                            .next()
                            .and_then(|first| b.unit(first.target).buffs.board(first.uid))
                    }),
                };
                let Some(h) = selected else { return false };
                let bb = b.board(Some(h));
                let rhs = other
                    .as_ref()
                    .and_then(|k| bb.text(k))
                    .or(literal.as_deref());
                Some(bb.text(key).unwrap_or_default()) == rhs
            }
            // 32D48EC, 32D4B50: resolve the key before changing boards, then read both sides there.
            Self::Board {
                who,
                buff,
                key,
                indirect,
                other,
                default,
                compare,
            } => {
                let key = board
                    .zip(indirect.as_ref())
                    .and_then(|(h, k)| b.board(Some(h)).text(k))
                    .unwrap_or(key);
                // 319DED8 has no target gate or buff lookup.
                let board = match who {
                    None => board,
                    Some(who) => {
                        let Some(id) = b.action_target(s, *who).filter(|_| !key.is_empty()) else {
                            return false;
                        };
                        match buff {
                            Some(name) => b
                                .enabled_buffs(id, name, By::Anyone)
                                .next()
                                .and_then(|own| b.unit(id).buffs.board(own.uid)),
                            None => board,
                        }
                    }
                };
                let Some(h) = board else {
                    return false;
                };
                let rhs = other
                    .as_ref()
                    .and_then(|k| b.board(Some(h)).number(k))
                    .map(Fp::from_float)
                    .unwrap_or(*default);
                compare.test(b.fp(Some(h), key, 0.), rhs)
            }
        }
    }
}
