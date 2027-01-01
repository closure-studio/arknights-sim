//! Actions used by dream enemies.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, AttackInfo, Snapshot};
use crate::engine::{BattleController, BlackboardValue, By, Fp, PlayerSide};
use crate::entity::{BuffData, DamageType, MELEE, NORMAL};
use crate::parts::effect::Index;
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use std::sync::Arc;

pub(in crate::parts) fn assign_all(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AssignAll {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
        buff: o.word("_buffKey")?.unwrap_or_default().into(),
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
