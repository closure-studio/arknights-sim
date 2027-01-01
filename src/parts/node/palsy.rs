//! The attack interrupt and the nodes used to consume and expire its stacks.
use super::{Site, flag, one_of, target};
use crate::engine::{
    Attribute, BattleController, By, Flag, Fp,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::FinishReason;
use crate::read::{Object, Result, Rule::Data};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Action {
    FinishReason(FinishReason, bool),
    Ignores(bool, bool),
    /// The key, and whether the main buff has it rather than the buff.
    Key(String, bool),
    BlockFlags(Vec<Flag>),
    Resistance(Target, Flag, Fp),
    BuffResistance(bool, Flag, Fp),
    Dice(Target, String, String, bool),
    TriggerBuff(bool, bool),
    Add(Target),
    Trigger(Target),
    Limit(Target, bool),
    Decay(Target, String, Fp),
}

pub(in crate::parts) fn finish_reason(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let buff = n.bool("_useBuffAbility")?;
    Ok(Box::new(Action::FinishReason(
        one_of(
            n,
            "_finishReason",
            &[
                ("NORMAL_EXIT", FinishReason::Normal),
                ("INTERRUPTED", FinishReason::Interrupted),
                ("OWNER_DEAD", FinishReason::OwnerDead),
                ("TARGET_DEAD", FinishReason::TargetDead),
                ("PALSY", FinishReason::Palsy),
            ],
            Data("require an Ability.FinishReason"),
        )?,
        buff,
    )))
}

pub(in crate::parts) fn ignores_palsy(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Ignores(
        n.bool("_unset")?,
        n.bool("_skipUnitCheck")?,
    )))
}

pub(in crate::parts) fn block_flags(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let flags = crate::parts::target::options::abnormal_flags(n)?;
    Ok(Box::new(Action::BlockFlags(flags)))
}

pub(in crate::parts) fn main_buff(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Key(n.string("_idToFilter")?.into(), true)))
}

/// FilterBuffKeyInSnapshot.Execute 3265028.
pub(in crate::parts) fn buff_key(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Key(
        n.string("_key")?.into(),
        n.bool("_mainBuff")?,
    )))
}

pub(in crate::parts) fn resistance(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Resistance(
        target(n, "_targetType")?,
        flag(n)?,
        Fp::from_float(n.float("_threshold")?),
    )))
}

pub(in crate::parts) fn buff_resistance(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let main = one_of(
        n,
        "_buffType",
        &[("MAIN_BUFF", true), ("BUFF", false)],
        Data("require MAIN_BUFF or BUFF"),
    )?;
    Ok(Box::new(Action::BuffResistance(
        main,
        flag(n)?,
        Fp::from_float(n.float("_threshold")?),
    )))
}

pub(in crate::parts) fn dice(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Dice(
        target(n, "_targetType")?,
        n.string("_buffKey")?.into(),
        n.string("_probKey")?.into(),
        n.bool("_isReverseProb")?,
    )))
}

pub(in crate::parts) fn trigger_buff(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::TriggerBuff(
        n.bool("_force")?,
        n.bool("_triggerDerivedBuffs")?,
    )))
}

pub(in crate::parts) fn add(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Add(target(n, "_targetType")?)))
}

pub(in crate::parts) fn trigger(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Trigger(target(n, "_target")?)))
}

pub(in crate::parts) fn decay(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Decay(
        target(n, "_targetType")?,
        n.string("_baseIntervalKey")?.into(),
        Fp::from_float(n.float("_minInterval")?),
    )))
}

pub(in crate::parts) fn max_cnt_update(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Limit(
        target(n, "_targetType")?,
        n.bool("_isLimitAppend")?,
    )))
}

impl ActionNode for Action {
    fn allowed_source(&self) -> SourceType {
        match self {
            Self::BlockFlags(_) | Self::TriggerBuff(..) | Self::Add(_) | Self::Decay(..) => BUFF,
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
            // 32CDE70–32CDEDC: the getter defaults to NORMAL_EXIT until OnCastEnd (2692EFC).
            Self::FinishReason(reason, buff) => {
                let a = if *buff {
                    super::unit::parent_ability(b, s)
                } else {
                    s.ability.clone()
                };
                a.is_some_and(|a| {
                    b.ability(&a).cast.reason.unwrap_or(FinishReason::Normal) == *reason
                })
            }
            // 32CE0B8-32CE13C.
            Self::Ignores(unset, skip) => s.ability.as_ref().is_some_and(|a| {
                let ignores = if *skip {
                    b.ignores_palsy(a)
                } else {
                    !b.palsy_interrupts(a)
                };
                ignores != *unset
            }),
            // CheckAndBlockBuffByAbnormalFlags 3215F5C / 3216084.
            Self::BlockFlags(flags) => s.main_buff.is_some_and(|own| {
                let mask = b.unit(own.target).buffs.masks(own.uid).flags;
                if !flags.iter().any(|flag| mask & flag.bit() != 0) {
                    return false;
                }
                b.mark_finish(own, true);
                true
            }),
            // 32D82A0, 32650C0.
            Self::Key(key, main) => {
                let own = if *main { s.main_buff } else { s.buff };
                own.and_then(|own| b.unit(own.target).buffs.data(own.uid))
                    .is_some_and(|data| data.key == *key)
            }
            // 32CF310 / 32CF558: strict FP operator, not MathUtil.GT.
            Self::Resistance(who, flag, threshold) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).buffs.resistance(*flag) > *threshold),
            Self::BuffResistance(main, flag, threshold) => {
                let own = if *main { s.main_buff } else { s.buff };
                own.and_then(|own| b.unit(own.target).buffs.state(own.uid))
                    .and_then(|buff| buff.resistance(*flag))
                    .is_some_and(|value| value > *threshold)
            }
            // 32864E0, 2757D68-2757DD4: skip nonpositive values before inversion.
            Self::Dice(who, key, prob, reverse) => {
                let Some(id) = b.action_target(s, *who).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let chance = b
                    .enabled_buffs(id, key, By::Anyone)
                    .map(|own| b.fp(b.unit(id).buffs.board(own.uid), prob, 1.))
                    .filter(|&p| p > Fp::from(0))
                    .map(|p| if *reverse { Fp::from(1) - p } else { p })
                    .reduce(|a, p| a * p);
                chance.is_some_and(|p| b.dice(p.as_float()))
            }
            // 31BD154–31BD224: capture the count before triggering; OR does not short circuit.
            Self::TriggerBuff(force, derived) => s.buff.is_some_and(|own| {
                let trigger = |b: &mut BattleController, id: crate::engine::BuffId| {
                    if !b.has_buff(id) || !b.unit(id.target).buffs.can_trigger(id.uid, *force) {
                        return false;
                    }
                    b.trigger_buff(id);
                    true
                };
                if !derived {
                    return trigger(b, own);
                }
                let buffs = &b.unit(own.target).buffs;
                let count = (0..).map_while(|i| buffs.derived(own.uid, i)).count();
                let mut any = false;
                for i in 0..count {
                    if let Some(id) = b.unit(own.target).buffs.derived(own.uid, i) {
                        any |= trigger(b, id);
                    }
                }
                any
            }),
            // 31C75D8, 2BD3870.
            Self::Add(who) => {
                let Some(count) = s
                    .buff
                    .and_then(|own| b.unit(own.target).buffs.stack(own.uid, false))
                else {
                    return false;
                };
                b.action_target(s, *who).is_some_and(|id| {
                    b.overflow_palsy(id, count);
                    true
                })
            }
            // 33057BC: 27C4840 does nothing; only 2B8E020 changes state.
            Self::Trigger(who) => b.action_target(s, *who).is_some_and(|id| {
                if b.is_enemy(id) {
                    b.trigger_palsy(id);
                }
                true
            }),
            Self::Limit(who, append) => {
                let (Some(buff), Some(id)) = (s.buff, b.action_target(s, *who)) else {
                    return false;
                };
                b.limit_palsy(id, buff, *append);
                true
            }
            // 333ABD8-333ACFC resets the period and waits a whole interval.
            Self::Decay(who, key, min) => {
                let (Some(own), Some(id)) = (s.buff, b.action_target(s, *who)) else {
                    return false;
                };
                let unit = b.unit(id);
                let rest = Fp::from(1) - unit.buffs.resistance(Flag::Palsy);
                let scale = unit.get(Attribute::OneMinusStatusResistance) * rest;
                let base = b.fp(board, key, 0.);
                let period = base.min((*min).max(base * scale.max(Fp::from_float(0.001))));
                b.unit_mut(own.target).buffs.restart_timer(own.uid, period);
                true
            }
        }
    }
}
