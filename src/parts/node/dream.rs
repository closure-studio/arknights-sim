#![allow(dead_code)]
//! Actions used by dream enemies.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, AttackInfo, Snapshot};
use crate::engine::{BattleController, BlackboardValue, By, Fp, PlayerSide, TargetOptions};
use crate::entity::{BuffData, DamageType, MELEE, NORMAL};
use crate::parts::effect::Index;
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use std::fmt;
use std::sync::Arc;

const KEY: &str = "env_056_act56side_dreamkeeper_manager_iter2";

pub(in crate::parts) fn proxy(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Act56Call {
        target: target(o, "_proxyType")?,
        call: Call {
            name: "Act56SideIter2HandleProxyDamage",
            kind: CallKind::ProxyDamage,
        },
    }))
}
#[derive(Clone, Copy)]
struct Call {
    name: &'static str,
    kind: CallKind,
}
#[derive(Clone, Copy)]
enum CallKind {
    ProxyDamage,
    Create,
    Finish,
    Refresh,
    Burst,
    Healing,
}
struct Act56Call {
    target: ActionTargetType,
    call: Call,
}
impl fmt::Debug for Act56Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(self.call.name).finish()
    }
}
impl ActionNode for Act56Call {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        match self.call.kind {
            CallKind::ProxyDamage => {
                crate::parts::env::dream::handle_proxy_damage(b, id, &mut s.modifier)
            }
            CallKind::Create => crate::parts::env::dream::create_proxy_for_character(b, id),
            CallKind::Finish => crate::parts::env::dream::finish_proxy_for_character(b, id),
            CallKind::Refresh => crate::parts::env::dream::refresh_character_state(b, id),
            CallKind::Burst => crate::parts::env::dream::apply_skill_start_burst(b, id),
            CallKind::Healing => crate::parts::env::dream::handle_healing(b, id, &s.modifier),
        }
    }
}
#[derive(Debug)]
struct BuffSetting {
    key: String,
    default: Option<String>,
    only_key: bool,
}
#[derive(Debug)]
struct CheckContainsBuffWithBlackboard {
    target: ActionTargetType,
    key: String,
    settings: Vec<BuffSetting>,
}

pub(in crate::parts) fn check_contains_buff_with_blackboard(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let settings = crate::read::every(o.get("_blackboardSettings")?.indexed()?.map(|field| {
        let mut row = field.object()?;
        let setting = BuffSetting {
            key: row.string("key")?.into(),
            default: row.nullable("valStr")?,
            only_key: row.bool("onlyCheckKeyExists")?,
        };
        row.float("val")?;
        row.bool("useValOrStrValAsDefaultVal")?;
        row.close();
        Ok(setting)
    }))?;
    Ok(Box::new(CheckContainsBuffWithBlackboard {
        target: target(o, "_targetType")?,
        key: o.string("_buffKey")?.into(),
        settings,
    }))
}
impl ActionNode for CheckContainsBuffWithBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = b.action_target(s, self.target) else {
            return false;
        };
        b.enabled_buffs(target, &self.key, By::Anyone).any(|buff| {
            let Some(values) = b.unit(buff.target).buffs.board(buff.uid) else {
                return false;
            };
            let values = b.board(Some(values));
            self.settings.iter().all(|setting| {
                if setting.only_key {
                    return values.has(&setting.key);
                }
                let expected = board
                    .and_then(|board| b.board(Some(board)).get(&setting.key))
                    .cloned()
                    .or_else(|| {
                        setting
                            .default
                            .as_ref()
                            .map(|value| BlackboardValue::String(value.clone()))
                    });
                match expected {
                    Some(BlackboardValue::String(expected)) => {
                        values.text(&setting.key) == Some(expected.as_str())
                    }
                    Some(BlackboardValue::Number(expected)) => values
                        .number(&setting.key)
                        .is_some_and(|actual| actual == expected),
                    None => values.has(&setting.key),
                }
            })
        })
    }
}

#[derive(Debug)]
struct SetEnemyBossCountDown {
    from_board: bool,
    key: String,
    time: f32,
    disable: bool,
    reset: bool,
}
pub(in crate::parts) fn set_enemy_boss_countdown(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(SetEnemyBossCountDown {
        from_board: o.bool("_loadFromBlackboard")?,
        key: o.string("_countDownKey")?.into(),
        time: o.float("_countDownTime")?,
        disable: o.bool("_disableCountDown")?,
        reset: o.bool("_resetIfAlreadyActive")?,
    }))
}
impl ActionNode for SetEnemyBossCountDown {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let _ = self.reset;
        let time = if self.from_board && !self.key.is_empty() {
            board
                .and_then(|h| b.board(Some(h)).number(&self.key))
                .unwrap_or(self.time)
        } else {
            self.time
        };
        let _ = (time, self.disable);
        true
    }
}

#[derive(Debug)]
struct AssignEnemySkillCoolDownToBB {
    owner: ActionTargetType,
    skill: String,
    active: bool,
    output: String,
    initial: bool,
}
pub(in crate::parts) fn assign_enemy_skill_cooldown(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AssignEnemySkillCoolDownToBB {
        owner: target(o, "_ownerType")?,
        skill: o.string("_skillName")?.into(),
        active: o.bool("_checkSkillActive")?,
        output: o.string("_outputKey")?.into(),
        initial: o.bool("_useInitialCooldown")?,
    }))
}
impl ActionNode for AssignEnemySkillCoolDownToBB {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.owner).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let name = board
            .and_then(|h| b.board(Some(h)).text("skill_name"))
            .unwrap_or(&self.skill);
        let Some(i) = b.find_enemy_skill(id, name, self.active) else {
            return false;
        };
        let value = if self.initial {
            Fp::from_float(b.enemy(id).skills[i].spec.initial)
        } else {
            b.enemy(id).skills[i].timer.remaining
        };
        let Some(board) = board else { return false };
        b.write(
            Some(board),
            &self.output,
            BlackboardValue::Number(value.as_float()),
        );
        true
    }
}
pub(in crate::parts) fn manager_read(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Act56State(
        target(o, "_characterType")?,
        o.bool("_isDreamkeeper")?,
    )))
}
fn call(o: &mut Object<'_>, name: &'static str, kind: CallKind) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Act56Call {
        target: target(o, name)?,
        call: Call {
            name: match kind {
                CallKind::Create => "Act56SideIter2CreateProxyForCharacter",
                CallKind::Finish => "Act56SideIter2FinishProxyForCharacter",
                CallKind::Refresh => "Act56SideIter2RefreshCharacterState",
                CallKind::Burst => "Act56SideIter2ApplySkillStartBurst",
                CallKind::Healing => "Act56SideIter2HandleHealing",
                CallKind::ProxyDamage => "Act56SideIter2HandleProxyDamage",
            },
            kind,
        },
    }))
}
pub(in crate::parts) fn iter2_create(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", CallKind::Create)
}
pub(in crate::parts) fn iter2_finish(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", CallKind::Finish)
}
pub(in crate::parts) fn iter2_refresh(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", CallKind::Refresh)
}
pub(in crate::parts) fn iter2_burst(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", CallKind::Burst)
}
pub(in crate::parts) fn iter2_heal(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    call(o, "_targetType", CallKind::Healing)
}

struct Act56State(ActionTargetType, bool);
impl fmt::Debug for Act56State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Act56SideIter2SetDreamkeeperState").finish()
    }
}
impl ActionNode for Act56State {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        if !b.is_character(id) {
            return false;
        }
        if b.env(KEY).is_none() {
            return false;
        }
        crate::parts::env::dream::set_dreamkeeper_state(b, id, self.1)
    }
}

pub(in crate::parts) fn compensation(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Noop))
}
#[derive(Debug)]
struct Noop;
impl ActionNode for Noop {
    fn allowed_source(&self) -> SourceType {
        crate::engine::action::BUFF
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        false
    }
}

pub(in crate::parts) fn check_can_use(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(CheckCanUse(target(o, "_targetType")?)))
}
#[derive(Debug)]
struct CheckCanUse(ActionTargetType);
impl ActionNode for CheckCanUse {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        b.action_target(s, self.0)
            .is_some_and(|id| b.unit(id).can_use_ability())
    }
}

pub(in crate::parts) fn assign_all(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AssignAll {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
        buff: o.word("_buffKey")?.unwrap_or_default(),
        filter_source: o.bool("_filterBuffSource")?,
        snapshot: o.bool("_writeToSnapshotBuffBlackboard")?,
        execute: o.bool("_writeToExecuteBlackboard")?,
    }))
}

pub(in crate::parts) fn split_damage(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mut config = o.get("_damageConfig")?.object()?;
    if config.string("damageType")? != "PURE" {
        return Err(config.reject("damageType", Data("require PURE")));
    }
    if config.string("sourceApplyWay")? != "MELEE" {
        return Err(config.reject("sourceApplyWay", Data("require MELEE")));
    }
    if config.string("attackType")? != "NORMAL" {
        return Err(config.reject("attackType", Data("require NORMAL")));
    }
    let source = target(&mut config, "sourceType")?;
    let target = target(&mut config, "targetType")?;
    let no_source = config.bool("isNoSourceDamage")?;
    if config.bool("useDamageFromBB")? {
        return Err(config.reject("useDamageFromBB", Data("require false")));
    }
    let ability = if config.bool("useAbilitySelector")? {
        config.string("abilityName")?.to_owned()
    } else {
        return Err(config.reject("useAbilitySelector", Data("require true")));
    };
    let hit_effect = config.string("hitEffectKey")?.to_owned();
    let index = super::damage::effect_index(o, site, &hit_effect, "_damageConfig.hitEffectKey")?;
    let mut options = config.get("targetOptions")?.object()?;
    options.ignore(
        Unused::Battle,
        &[
            "targetSide",
            "targetMotion",
            "targetCategory",
            "enableAdvancedOptions",
            "ignoreTargetFree",
            "ignoreAllyTargetFree",
            "ignoreHealFree",
            "ignoreMotionMode",
            "ignoreTargetSide",
            "excludeSomeAbnormalFlags",
            "containSomeAbnormalFlags",
            "excludeAbnormalFlag",
            "containAbnormalFlag",
            "excludedBuffKeys",
            "purposeMask",
            "professionMask",
            "checkUnitType",
            "unitTypeMask",
            "onlyIgnoreSomeOfTargetFreeCase",
            "abnormalFlag",
            "abnormalCombo",
        ],
    );
    options.close();
    config.ignore(
        Unused::Battle,
        &[
            "useAbilitySourceSide",
            "isNoSourceDamage",
            "damageKey",
            "modifierKey",
            "ignoreForSp",
            "skipModifierEvent",
            "ignoreCancelReasonMask",
            "rangeId",
            "useRadius",
            "radius",
            "excludeTarget",
            "maxTargetCountKey",
            "filterType",
            "checkTargetAlive",
            "createEffect",
            "hitEffectUseSourceFaceTo",
            "buffs",
        ],
    );
    config.close();
    Ok(Box::new(SplitDamage {
        source,
        target,
        no_source,
        ability,
        atk_scale: o.string("_atkScaleKey")?.into(),
        default_scale: o.float("_defaultAtkScale")?,
        total: o.string("_totalCntKey")?.into(),
        triggered: o.string("_triggeredCntKey")?.into(),
        ratio: o.string("_finalDamageRatioKey")?.into(),
        hit_effect,
        index,
    }))
}

#[derive(Debug)]
struct SplitDamage {
    source: ActionTargetType,
    target: ActionTargetType,
    no_source: bool,
    ability: String,
    atk_scale: String,
    default_scale: f32,
    total: String,
    triggered: String,
    ratio: String,
    hit_effect: String,
    index: Arc<Index>,
}

impl ActionNode for SplitDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        1
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let Some(target) = b.action_target(s, self.target) else {
            return false;
        };
        let total = b.board(board).int(&self.total).unwrap_or(1).max(1);
        let triggered = b.board(board).int(&self.triggered).unwrap_or(0);
        if triggered >= total {
            return false;
        }
        let total_scale = b
            .board(board)
            .number(&self.atk_scale)
            .unwrap_or(self.default_scale);
        let final_ratio = b.board(board).number(&self.ratio);
        let (scale, divisor) = if total > 1 && final_ratio.is_some() && triggered < total - 1 {
            (total_scale * (1. - final_ratio.unwrap()), total - 1)
        } else if total > 1 && final_ratio.is_some() {
            (total_scale * final_ratio.unwrap(), 1)
        } else {
            (total_scale, total)
        };
        let scale = Fp::from_float(scale / divisor as f32);
        let targets = b
            .named_ability(source, &self.ability)
            .and_then(|a| b.ability_selector(&a))
            .and_then(|selector| b.find_targets(&selector))
            .unwrap_or_else(|| vec![target]);
        for id in targets {
            let info = AttackInfo::new(b.unit(source).atk(), DamageType::Pure, scale);
            let mut hit = b.damage_by_atk((!self.no_source).then_some(source), id, info, false);
            hit.attack_type = NORMAL;
            hit.apply_way = MELEE;
            b.apply_modifier(id, &mut hit, false);
            if !self.hit_effect.is_empty() {
                super::damage::create_effect(&self.index, b, &self.hit_effect, Some(source), id);
            }
        }
        b.write(
            board,
            &self.triggered,
            BlackboardValue::Number((triggered + 1) as f32),
        );
        true
    }
}
pub(in crate::parts) fn create_to_group(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let child = o.get("_buffData")?.object()?;
    Ok(Box::new(CreateToGroup {
        group: o.string("_groupId")?.into(),
        data: super::buff::new_buff(o, child, None, site)?,
        derived: o.bool("_isDerivedBuff")?,
        finish: o.bool("_finishDerivedBuffIfParentFinish")?,
    }))
}

#[derive(Debug)]
struct CreateToGroup {
    group: String,
    data: Arc<BuffData>,
    derived: bool,
    finish: bool,
}

impl ActionNode for CreateToGroup {
    fn allowed_source(&self) -> SourceType {
        crate::engine::action::BUFF
    }

    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(parent) = s.buff else { return false };
        let source = b
            .unit(parent.target)
            .buffs
            .source(parent.uid)
            .and_then(|p| p.lock(b));
        let ability = b.buff_ability(parent);
        let given = self.data.join(b.board(board));
        let targets: Vec<_> = b
            .units()
            .filter_map(|(id, _)| {
                (b.unit(id).player_side == PlayerSide::Default
                    && b.is_character(id)
                    && b.unfinished(id)
                    && b.has_group_tag(id, std::slice::from_ref(&self.group)))
                .then_some(id)
            })
            .collect();
        for id in targets {
            let new = b.create_buff(
                (id, source),
                &self.data,
                given.clone(),
                ability.as_ref(),
                None,
            );
            if let Some(new) = new.filter(|_| self.derived) {
                b.derive(new, parent, self.finish);
            }
        }
        true
    }
}

#[derive(Debug)]
struct AssignAll {
    target: ActionTargetType,
    source: ActionTargetType,
    buff: String,
    filter_source: bool,
    snapshot: bool,
    execute: bool,
}
impl ActionNode for AssignAll {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        if self.buff.is_empty() {
            return false;
        }
        let by = if self.filter_source {
            let Some(source) = b.action_target(s, self.source) else {
                return false;
            };
            By::Only(Some(source))
        } else {
            By::Anyone
        };
        let Some(found) = b.enabled_buffs(id, &self.buff, by).next() else {
            return false;
        };
        let Some(from) = b.unit(id).buffs.board(found.uid).cloned() else {
            return false;
        };
        if self.snapshot {
            if let Some(buff) = s.buff {
                if let Some(to) = b.unit(buff.target).buffs.board(buff.uid).cloned() {
                    b.extend_board(&to, &b.board(Some(&from)).clone());
                }
            }
        }
        if self.execute {
            if let Some(to) = board {
                b.extend_board(to, &b.board(Some(&from)).clone());
            }
        }
        true
    }
}
pub(in crate::parts) fn create_uid(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = target(o, "_buffSource")?;
    let buff = o.get("_buff")?.object()?;
    Ok(Box::new(CreateUid {
        source,
        uid: o.word("_uidKey")?.unwrap_or_default(),
        string: o.bool("_getStrInsteadOfInt")?,
        enemy: o.bool("_getFromEnemy")?,
        data: super::buff::new_buff(o, buff, source, site)?,
    }))
}
#[derive(Debug)]
struct CreateUid {
    source: ActionTargetType,
    uid: String,
    string: bool,
    enemy: bool,
    data: std::sync::Arc<crate::entity::BuffData>,
}
impl ActionNode for CreateUid {
    fn allowed_source(&self) -> SourceType {
        crate::engine::action::BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let Some(board) = board else { return false };
        let uid = if self.string {
            b.board(Some(board))
                .text(&self.uid)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        } else {
            b.board(Some(board)).int(&self.uid).unwrap_or(0) as u32
        };
        if uid == 0 {
            return false;
        }
        let Some((id, _)) = b
            .units()
            .find(|&(id, _)| b.instance_uid(id) == uid && b.is_enemy(id) == self.enemy)
        else {
            return false;
        };
        let ability = s.buff.and_then(|buff| b.buff_ability(buff));
        b.new_buff_from_boards(id, Some(source), &self.data, board, None, ability.as_ref());
        // 31B3458: an immediate buff can finish inside AddBuff.
        true
    }
}

pub(in crate::parts) fn face_more(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(o, "_ownerType")?;
    let mut options = None;
    o.below("_targetOptions", &mut |f| {
        options = Some(crate::parts::target::options::target_options(f)?);
        Ok(())
    })?;
    Ok(Box::new(FaceMore {
        owner,
        options: std::sync::Arc::new(options.expect("target options")),
    }))
}
#[derive(Debug)]
struct FaceMore {
    owner: ActionTargetType,
    options: std::sync::Arc<crate::engine::OptionsData>,
}
impl ActionNode for FaceMore {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.owner) else {
            return false;
        };
        let x = b.grid(id).col;
        let options = TargetOptions::bind(self.options.clone(), b, id);
        let mut delta = 0;
        for (other, _) in b.units() {
            if options.verify(b, other) {
                delta += x.cmp(&b.grid(other).col) as i32;
            }
        }
        if delta == 0 || (delta > 0) == b.unit(id).left {
            return false;
        }
        b.set_body_and_face_direction(
            id,
            crate::math::DIRECTIONS[if delta > 0 { 3 } else { 1 }],
            false,
        );
        true
    }
}
