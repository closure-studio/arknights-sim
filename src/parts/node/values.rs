//! Assignments between event, buff and ability boards and the terms of a running buff.
use super::{
    Site,
    buff::{attribute, replace_terms},
    one_of, optional_key, target,
};
use crate::engine::{
    Attribute, BattleController as Battle, BlackboardValue as Value, By, Fp,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::Operation;
use crate::parts::buff::OPERATIONS;
use crate::read::{Object, Result, Rule::Data, Unused, every};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Clone, Copy, Debug)]
enum Rounding {
    Floor,
    Ceil,
    Nearest,
}

#[derive(Debug)]
enum Assign {
    Existing(String),
    Funnel {
        reset: bool,
    },
    MaxEs(Target, String),
    RoundBuff {
        target: Target,
        key: String,
        buff: Option<String>,
        how: Rounding,
    },
    Decay,
    Dynamic(Target, Attribute, Option<String>),
    RandomValue(String, String, String),
    Random {
        key: String,
        min: String,
        max: String,
        integer: bool,
    },
    Defaults(Vec<(String, Value, bool)>),
    UiScale(Target),
    Remaining {
        attr: Attribute,
        op: Operation,
        inverse: bool,
        end: f32,
    },
    Progress {
        target: Target,
        attr: Attribute,
        op: Operation,
        min: Option<String>,
        max: Option<String>,
    },
}

pub(in crate::parts) fn existing(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::Existing(
        o.string("_extraDurationKey")?.into(),
    )))
}
pub(in crate::parts) fn funnel(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::Funnel {
        reset: o.bool("_resetToOne")?,
    }))
}
pub(in crate::parts) fn decay(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::Decay))
}
pub(in crate::parts) fn dynamic(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::Dynamic(
        target(o, "_targetType")?,
        attribute(o)?,
        optional_key(o, "_scaleVar")?,
    )))
}
pub(in crate::parts) fn max_es(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::MaxEs(
        target(o, "_targetType")?,
        o.string("_blackboardKey")?.into(),
    )))
}
pub(in crate::parts) fn round_buff(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::RoundBuff {
        target: target(o, "_targetType")?,
        key: optional_key(o, "_blackboardKey")?.unwrap_or_default(),
        buff: optional_key(o, "_buffKey")?,
        how: one_of(
            o,
            "_roundType",
            &[
                ("Floor", Rounding::Floor),
                ("Ceil", Rounding::Ceil),
                ("Round", Rounding::Nearest),
            ],
            Data("require Floor, Ceil or Round"),
        )?,
    }))
}
pub(in crate::parts) fn random_value(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::RandomValue(
        optional_key(o, "_targetKey")?.unwrap_or_default(),
        optional_key(o, "_minValueKey")?.unwrap_or_default(),
        optional_key(o, "_maxValueKey")?.unwrap_or_default(),
    )))
}
pub(in crate::parts) fn random(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = optional_key(o, "_targetKey")?.unwrap_or_default();
    Ok(Box::new(Assign::Random {
        min: format!("{key}_min"),
        max: format!("{key}_max"),
        key,
        integer: o.bool("_convertToInt")?,
    }))
}
pub(in crate::parts) fn defaults(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let settings = o.get("_defaultSettings")?;
    if settings.value.is_null() {
        return Ok(Box::new(Assign::Defaults(vec![])));
    }
    let entries = every(settings.indexed()?.map(|entry| {
        let mut d = entry.object()?;
        let key = optional_key(&mut d, "key")?.unwrap_or_default();
        let value = if let Some(text) = optional_key(&mut d, "valStr")? {
            d.ignore(Unused::Native, &["val"]);
            Value::String(text)
        } else {
            Value::Number(d.float("val")?)
        };
        let overwrite = d.bool("overrideIfExists")?;
        d.close();
        Ok((key, value, overwrite))
    }))?;
    Ok(Box::new(Assign::Defaults(entries)))
}
// 3255BA4–C20: only a UI transform changes, and even a missing mount succeeds.
pub(in crate::parts) fn ui_scale(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    one_of(
        o,
        "_mountPointType",
        &[("UI", ())],
        Data("require the UI mount"),
    )?;
    o.float("_minScale")?;
    o.float("_maxScale")?;
    Ok(Box::new(Assign::UiScale(target(o, "_ownerType")?)))
}
pub(in crate::parts) fn remaining(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::Remaining {
        attr: attribute(o)?,
        op: one_of(
            o,
            "_formulaType",
            &OPERATIONS,
            Data("require an attribute operation"),
        )?,
        inverse: o.bool("_isInversed")?,
        end: o.float("_endTime")?,
    }))
}
pub(in crate::parts) fn progress(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign::Progress {
        target: target(o, "_targetType")?,
        attr: attribute(o)?,
        op: if o.bool("_isFinalScale")? {
            Operation::FinalScaler
        } else {
            Operation::Multiplier
        },
        min: o
            .get("_guaranteedPercentageString")?
            .nullable_string()?
            .map(str::to_owned),
        max: o
            .get("_maxPercentageString")?
            .nullable_string()?
            .map(str::to_owned),
    }))
}

impl ActionNode for Assign {
    fn allowed_source(&self) -> SourceType {
        if matches!(
            self,
            Self::Remaining { .. } | Self::Existing(_) | Self::MaxEs(..)
        ) {
            BUFF
        } else {
            ALL
        }
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let zero = Fp::from(0);
        let one = Fp::from(1);
        match self {
            // 3197F80 / 273DBCC / 4351278: accumulated time, including on finish.
            Self::Existing(key) => {
                let Some(own) = s.buff else { return false };
                let Some(buff) = b.unit(own.target).buffs.state(own.uid) else {
                    return false;
                };
                b.write(board, key, Value::Number(buff.existing.as_float()));
            }
            // 332E760: only the source's MultiFunnelTrait qualifies.
            Self::Funnel { reset } => {
                use crate::parts::ability::funnel;
                let Some(a) = s.source.and_then(|id| funnel::remote::talent(b, id)) else {
                    return false;
                };
                let scale = if *reset {
                    1.
                } else {
                    b.board(board).number("scale").unwrap_or(1.)
                };
                funnel::update_max(b, &a, scale);
            }
            // 3255AEC–B74: both the buff and the unit must exist.
            Self::UiScale(who) => {
                return s.buff.is_some()
                    && b.action_target(s, *who)
                        .and_then(|id| b.any_unit(id))
                        .is_some();
            }
            // 31BEB44 / 273DD44: the interval, not the initial delay or frame delta.
            Self::Decay => {
                let (Some(own), Some(_)) = (s.buff, board) else {
                    return false;
                };
                let Some(speed) = b.board(board).number("dynamic_spd") else {
                    return false;
                };
                let Some(buff) = b.unit(own.target).buffs.state(own.uid) else {
                    return false;
                };
                let value =
                    b.fp(board, "dynamic", 0.) - Fp::from_float(speed) * buff.trigger_interval();
                b.write(board, "dynamic", Value::Number(value.max(zero).as_float()));
            }
            // 31A0884 samples the effective attribute only at the assignment.
            Self::Dynamic(who, attr, scale) => {
                let (Some(id), Some(_)) = (b.action_target(s, *who), board) else {
                    return false;
                };
                let value =
                    b.unit(id).get(*attr) * scale.as_ref().map_or(one, |key| b.fp(board, key, 1.));
                b.write(board, "dynamic", Value::Number(value.as_float()));
            }
            // 319DC74/319DC78/2B5AD8C: the raw ratio, not the HP-scaled shield limit.
            Self::MaxEs(who, key) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_character(id)) else {
                    return false;
                };
                let ratio = b.unit(id).max_es_ratio;
                b.write(board, key, Value::Number(ratio.as_float()));
            }
            // 319A960, 2750FD4: use the first enabled match, not the event board.
            Self::RoundBuff {
                target,
                key,
                buff,
                how,
            } => {
                let Some(id) = b.action_target(s, *target).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let found = match buff {
                    Some(name) => b.enabled_buffs(id, name, By::Anyone).next(),
                    None => s.buff,
                };
                let Some(own) = found else { return false };
                let Some(h) = b.unit(own.target).buffs.board(own.uid).cloned() else {
                    return false;
                };
                let value = b.fp(Some(&h), key, 0.);
                let floor = Fp::from(value.as_int());
                let rounded = match how {
                    Rounding::Nearest => value.round(),
                    Rounding::Ceil if value != floor => floor + one,
                    _ => floor,
                };
                b.write(Some(&h), key, Value::Number(rounded.as_float()));
            }
            // 31AAF08: missing bounds are zero; only missing names suppress the draw.
            Self::RandomValue(key, min, max) => {
                if key.is_empty() || min.is_empty() || max.is_empty() {
                    return false;
                }
                let (lo, hi) = (b.fp(board, min, 0.), b.fp(board, max, 0.));
                let value = b.random_imp().range_fp(lo, hi);
                b.write(board, key, Value::Number(value.as_float()));
            }
            // 3286920: equal bounds still draw; missing bounds never do.
            Self::Random {
                key,
                min,
                max,
                integer,
            } => {
                if key.is_empty() {
                    return false;
                }
                let bb = b.board(board);
                let Some(lo) = bb.number(min) else {
                    return false;
                };
                let Some(hi) = bb.number(max) else {
                    return false;
                };
                let value = b
                    .random_imp()
                    .range_fp(Fp::from_float(lo), Fp::from_float(hi));
                b.write(
                    board,
                    key,
                    Value::Number(if *integer {
                        value.as_int() as f32
                    } else {
                        value.as_float()
                    }),
                );
            }
            // 31A9190: a repeated key sees the assignments preceding it.
            Self::Defaults(entries) => {
                if board.is_none() || entries.is_empty() {
                    return false;
                }
                for (key, value, overwrite) in entries {
                    if !key.is_empty() && (!b.board(board).has(key) || *overwrite) {
                        b.write(board, key, value.clone());
                    }
                }
            }
            // 31BE0F8 / 273DC44: only the explicit end-time branch clamps the ratio.
            Self::Remaining {
                attr,
                op,
                inverse,
                end,
            } => {
                let Some(own) = s.buff else { return false };
                let buffs = &b.unit(own.target).buffs;
                let Some(buff) = buffs.state(own.uid) else {
                    return false;
                };
                let Some(base) = b.board(buffs.board(own.uid)).number(attr.row().name) else {
                    return false;
                };
                let base = Fp::from_float(base);
                let ratio = if *end > crate::math::EPS {
                    let end = Fp::from_float(*end);
                    let span = buff.lifetime - end;
                    if span.above(zero) {
                        ((buff.remaining - end) / span).clamp(zero, one)
                    } else {
                        one
                    }
                } else if buff.remaining < zero {
                    one
                } else {
                    buff.remaining / buff.lifetime
                };
                let value = if *inverse {
                    base + ratio * (-base)
                } else {
                    ratio * base
                };
                replace_terms(b, own, *attr, *op, value);
            }
            // 3330634 / 333084C: float, not CheckCurrentLevelProgressRatio's FP, and 100% bypasses the cap.
            Self::Progress {
                target,
                attr,
                op,
                min,
                max,
            } => {
                let (Some(own), Some(_)) = (s.buff, b.action_target(s, *target)) else {
                    return false;
                };
                let scheduler = b.scheduler(b.current_sid());
                if scheduler.total == 0 {
                    return false;
                }
                let ratio = scheduler.counts.finished as f32 / scheduler.total as f32;
                let read = |key: &String| b.board(board).number(key);
                let lo = min.as_ref().and_then(read).unwrap_or(0.1);
                let hi = max.as_ref().and_then(read).unwrap_or(0.8);
                let mut value = ratio.max(lo);
                if value != 1. {
                    value = value.min(hi);
                }
                replace_terms(b, own, *attr, *op, Fp::from_float(value - 1.));
            }
        }
        true
    }
}

#[derive(Debug)]
enum Ability {
    Other(Target, String),
    Snapshot,
    Buff,
}
impl Ability {
    fn resolve(
        &self,
        b: &Battle,
        board: Option<&BoardRef>,
        s: &Snapshot,
    ) -> Option<crate::entity::AbilityRef> {
        match self {
            Self::Other(who, literal) => {
                let id = b.action_target(s, *who)?;
                let name = b.board(board).text(super::ABILITY).unwrap_or(literal);
                if name.is_empty() {
                    return None;
                }
                b.named_ability(id, name)
            }
            Self::Snapshot => s.ability.clone(),
            Self::Buff => super::unit::parent_ability(b, s),
        }
    }
}

/// ResetAbilityAtkScale 3228FF0.
#[derive(Debug)]
struct ResetScale {
    ability: Ability,
    key: String,
    fallback: f32,
    overwrite: bool,
}
pub(in crate::parts) fn reset_scale(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let ability = if o.bool("_useBuffAbility")? {
        o.ignore(Unused::Native, &["_targetType", "_abilityName"]);
        Ability::Buff
    } else {
        Ability::Other(
            target(o, "_targetType")?,
            optional_key(o, "_abilityName")?.unwrap_or_default(),
        )
    };
    let scale = o.float("_defaultAtkScale")?;
    Ok(Box::new(ResetScale {
        ability,
        key: optional_key(o, "_atkScale")?.unwrap_or_default(),
        fallback: if scale > crate::math::EPS { scale } else { 0. },
        overwrite: o.bool("_overwriteAtkScale")?,
    }))
}
impl ActionNode for ResetScale {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(a) = self
            .ability
            .resolve(b, board, s)
            .filter(|a| b.damage_node(a).is_some())
        else {
            return false;
        };
        let scale = b.fp(board, &self.key, self.fallback);
        b.scale_attack(&a, scale, self.overwrite);
        true
    }
}

#[derive(Debug)]
enum FromBoard {
    Ability,
    Buff(String),
    Event,
}
#[derive(Debug)]
struct Modify {
    ability: Ability,
    key: String,
    from: FromBoard,
    read: Option<String>,
    fallback: Value,
    refresh: bool,
}

pub(in crate::parts) fn modify(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let ability = if o.bool("_useOtherAbility")? {
        o.ignore(Unused::Native, &["_useSnapshotAbility"]);
        Ability::Other(
            target(o, "_abilityOwnerType")?,
            optional_key(o, "_abilityName")?.unwrap_or_default(),
        )
    } else {
        o.ignore(Unused::Native, &["_abilityOwnerType", "_abilityName"]);
        if o.bool("_useSnapshotAbility")? {
            Ability::Snapshot
        } else {
            Ability::Buff
        }
    };
    let from = if o.bool("fromAbilityBlackBoard")? {
        o.ignore(Unused::Native, &["_fromBuffBlackboard", "_buffKey"]);
        FromBoard::Ability
    } else if o.bool("_fromBuffBlackboard")? {
        optional_key(o, "_buffKey")?.map_or(FromBoard::Event, FromBoard::Buff)
    } else {
        o.ignore(Unused::Native, &["_buffKey"]);
        FromBoard::Event
    };
    let fallback = if o.bool("_assignString")? {
        o.ignore(Unused::Native, &["_value"]);
        Value::String(optional_key(o, "_stringValue")?.unwrap_or_default())
    } else {
        o.ignore(Unused::Native, &["_stringValue"]);
        Value::Number(o.float("_value")?)
    };
    let key = optional_key(o, "_blackboardKeys")?.unwrap_or_default();
    let read = optional_key(o, "_fromBlackboardKeys")?;
    // 30203A4: the skill buff, not the receiving talent, owns the alternate projectile key.
    if key.eq_ignore_ascii_case("next_projectile_key") {
        if let Value::String(default) = &fallback {
            if !matches!(from, FromBoard::Event) {
                return Err(o.reject(
                    "_fromBlackboardKeys",
                    Data("require the event board for a projectile key"),
                ));
            }
            let given = read.as_deref().and_then(|k| site.board.text(k));
            for (field, value) in [
                ("_stringValue", default.as_str()),
                ("_fromBlackboardKeys", given.unwrap_or_default()),
            ] {
                if !value.is_empty() {
                    let path = o.path(field);
                    site.t.projectile(
                        value,
                        site.board,
                        super::User {
                            path: &path,
                            ..site.user
                        },
                    )?;
                }
            }
        }
    }
    Ok(Box::new(Modify {
        ability,
        key,
        from,
        read,
        fallback,
        refresh: o.bool("_isUpdateSelector")?,
    }))
}

impl ActionNode for Modify {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32FF7F0: assign one key directly; the selector may re-enter and read it immediately.
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let ability = self.ability.resolve(b, board, s);
        let Some(a) = ability.filter(|_| !self.key.is_empty()) else {
            return false;
        };
        let dest = b.ability(&a).board.clone();
        let source = match &self.from {
            FromBoard::Ability => Some(&dest),
            FromBoard::Event => board,
            FromBoard::Buff(key) => {
                let Some(own) = s.buff else { return false };
                let Some(found) = b.enabled_buffs(own.target, key, By::Anyone).next() else {
                    return false;
                };
                b.unit(found.target).buffs.board(found.uid)
            }
        };
        let value = source
            .zip(self.read.as_deref())
            .and_then(|(h, key)| {
                let bb = b.board(Some(h));
                match self.fallback {
                    Value::Number(_) => bb
                        .number(key)
                        .map(|v| Value::Number(Fp::from_float(v).as_float())),
                    Value::String(_) => bb.text(key).map(|v| Value::String(v.into())),
                }
            })
            .unwrap_or_else(|| match &self.fallback {
                // 435129C / 4351CA0 / 4352154: a null or empty text pair reads back as numeric zero.
                Value::String(text) if text.is_empty() => Value::Number(0.),
                value => value.clone(),
            });
        b.write(Some(&dest), &self.key, value);
        if self.refresh {
            b.update_selector(&a);
        }
        true
    }
}
