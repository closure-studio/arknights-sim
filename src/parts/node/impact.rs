//! Conditions and assignments that run inside a modifier or an elemental break.
pub(in crate::parts) mod weak;

use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController,
    BlackboardValue::Number,
    Fp, Modifier,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, AttackInfo, Snapshot},
};
use crate::entity::{DamageType, ELEMENT_NAMES, Element};
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;
#[derive(Debug)]
enum Impact {
    Record(bool),
    Clear(Target, Option<String>),
    RecoveryType {
        who: Target,
        skip: bool,
        kind: i32,
        key: Option<String>,
    },
    Recovering(Target, Option<Element>),
    ElementDamage(Option<Element>),
    ElementHeal,
    ZeroScale,
    AttackType(Option<DamageType>),
    Deadly(Target, DamageType),
    IgnoreSp,
    Hp(Target, Comparison, Fp),
    Share(u32),
    Es(Target, String),
    Value(String, bool),
    Damage {
        owner: Target,
        scale: String,
        delta: bool,
        calculate: Option<DamageType>,
    },
}

pub(in crate::parts) fn record(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::Record(
        o.bool("_filterModifierCancelled")?,
    )))
}

pub(in crate::parts) fn clear(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::Clear(
        target(o, "_targetType")?,
        optional_key(o, "_buffKey")?,
    )))
}

fn element(name: &str) -> Option<i32> {
    if name.eq_ignore_ascii_case("NONE") {
        return Some(0);
    }
    if name.eq_ignore_ascii_case("E_NUM") {
        return Some(6);
    }
    ELEMENT_NAMES
        .iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(name))
        .map(|(_, e)| *e as i32)
}
// 683A6F4 calls Enum.Parse: decimal values and comma-separated names are valid too.
fn board_element(text: &str) -> Option<i32> {
    let text = text.trim();
    text.parse().ok().or_else(|| {
        text.split(',')
            .try_fold(0, |bits, name| Some(bits | element(name.trim())?))
    })
}

pub(in crate::parts) fn recovery_type(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let who = target(o, "_target")?;
    let skip = o.bool("_skipInEPBreakRecoveryCheck")?;
    // 32E213C dereferences the target before its null check; 31D4228 guarantees TARGET inside ForEachTargetInRange,
    // 3015A8C in the list of an ability that aims.
    let guaranteed = !site.names.is_empty()
        && (who == Target::BuffOwner
            || who == Target::ModifierTarget
                && site.event == crate::engine::BuffEvent::OutputDamage)
        || who == Target::Target && site.per_target;
    if !skip && !guaranteed {
        return Err(o.reject(
            "_target",
            Data("require buff owner or output damage recipient when testing recovery"),
        ));
    }
    let kind = element(o.string("_recoveryType")?)
        .ok_or_else(|| o.reject("_recoveryType", Data("require an ElementType")))?;
    let key = if o.bool("_readTypeFromBb")? {
        Some(o.string("_bbKey")?.into())
    } else {
        o.ignore(Unused::Native, &["_bbKey"]);
        None
    };
    Ok(Box::new(Impact::RecoveryType {
        who,
        skip,
        kind,
        key,
    }))
}
fn filter(o: &mut Object<'_>, flag: &str, field: &'static str) -> Result<Option<Element>> {
    if o.bool(flag)? {
        Ok(Some(one_of(
            o,
            field,
            &ELEMENT_NAMES,
            Data("require a supported element"),
        )?))
    } else {
        o.ignore(Unused::Native, &[field]);
        Ok(None)
    }
}
pub(in crate::parts) fn recovering(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::Recovering(
        target(o, "_target")?,
        filter(o, "_checkRecoveryType", "_elementType")?,
    )))
}
pub(in crate::parts) fn filtered(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::ElementDamage(filter(
        o,
        "_filterEPType",
        "_epType",
    )?)))
}
pub(in crate::parts) fn damage(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::ElementDamage(None)))
}
pub(in crate::parts) fn heal(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::ElementHeal))
}
pub(in crate::parts) fn zero_scale(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::ZeroScale))
}
pub(in crate::parts) fn ignore_sp(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::IgnoreSp))
}
pub(in crate::parts) fn hp(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mut raw = o.get("_hpValue")?.object()?;
    let value = Fp::from_raw(raw.get("_serializedValue")?.i64()?);
    raw.close();
    Ok(Box::new(Impact::Hp(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        value,
    )))
}
pub(in crate::parts) fn share(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // SharedFlagIndex (cs 682667) is an index, not a combination of shared flags.
    let bit = one_of(
        o,
        "_sharedFlagIndex",
        &[
            ("IS_CONTINUOUS", Modifier::IS_CONTINUOUS),
            (
                "DAMAGE_IS_UNDEADABLE_THIS_TIME",
                Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME,
            ),
            ("IS_ENVIRONMENT_DAMAGE", 1 << 5),
            (
                "DAMAGE_CAN_HURT_SLEEPING_ENTITY",
                Modifier::DAMAGE_CAN_HURT_SLEEPING_ENTITY,
            ),
            ("HEAL_CAN_GENERAL_SHIELD", Modifier::HEAL_CAN_GENERAL_SHIELD),
            ("FORCE_TO_DISPLAY_CRITICAL_NUMBER", 1 << 11),
        ],
        Data("require a supported SharedFlagIndex"),
    )?;
    Ok(Box::new(Impact::Share(bit)))
}
pub(in crate::parts) fn es(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::Es(
        target(o, "_targetType")?,
        o.string("_blackboardKey")?.into(),
    )))
}
pub(in crate::parts) fn value(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::Value(
        o.string("_blackboardKey")?.into(),
        o.bool("_filterModifierCancelled")?,
    )))
}
pub(super) fn damage_type(o: &mut Object<'_>) -> Result<DamageType> {
    one_of(
        o,
        "_damageType",
        &[
            ("HEAL", DamageType::Heal),
            ("PURE", DamageType::Pure),
            ("PHYSICAL", DamageType::Physical),
            ("MAGICAL", DamageType::Arts),
            ("ELEMENT", DamageType::Element),
        ],
        Data("require a damage type"),
    )
}
pub(in crate::parts) fn deadly(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Impact::Deadly(
        target(o, "_sourceType")?,
        damage_type(o)?,
    )))
}
pub(in crate::parts) fn check_damage(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let kind = if o.bool("_checkAttackInfo")? {
        Some(damage_type(o)?)
    } else {
        o.ignore(Unused::Native, &["_damageType"]);
        None
    };
    Ok(Box::new(Impact::AttackType(kind)))
}
pub(in crate::parts) fn assign(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let calculate = if o.bool("_assignValueWithoutCalculate")? {
        o.ignore(Unused::Native, &["_damageType"]);
        None
    } else {
        Some(damage_type(o)?)
    };
    Ok(Box::new(Impact::Damage {
        owner: target(o, "_owner")?,
        scale: optional_key(o, "_scaleKey")?.unwrap_or_default(),
        delta: o.bool("_assignRealDelta")?,
        calculate,
    }))
}
impl ActionNode for Impact {
    fn allowed_source(&self) -> SourceType {
        if matches!(self, Self::Value(..) | Self::Es(..)) {
            crate::engine::action::BUFF
        } else {
            ALL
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
        let m = &s.modifier;
        match self {
            // 32787F8, 43511D0: accumulate in FP before storing a float.
            Self::Record(filter) => {
                if *filter && m.is_cancelled() || !m.is_damage() {
                    return false;
                }
                let Some(id) = m.source(b).filter(|&id| b.is_character(id)) else {
                    return false;
                };
                let key = b.instance_uid(id).to_string();
                let value = b.fp(board, &key, 0.) + m.value();
                b.write(board, &key, Number(value.as_float()));
                true
            }
            // 31BFC84, 2750FD4: retain the board handle, including for aliases.
            Self::Clear(who, fallback) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let Some(key) = b
                    .board(board)
                    .text("buff_key")
                    .filter(|s| !s.is_empty())
                    .or(fallback.as_deref())
                else {
                    return false;
                };
                let Some(buff) = b.enabled_buffs(id, key, crate::engine::By::Anyone).next() else {
                    return false;
                };
                let Some(handle) = b.unit(id).buffs.board(buff.uid).cloned() else {
                    return false;
                };
                *b.boards.get_mut(&handle) = Default::default();
                true
            }
            // 32E21B8 / 32E229C: parse failure retains the configured type; NONE never matches.
            Self::RecoveryType {
                who,
                skip,
                kind,
                key,
            } => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let want = board
                    .zip(key.as_ref())
                    .and_then(|(h, k)| b.board(Some(h)).text(k))
                    .and_then(board_element)
                    .unwrap_or(*kind);
                let ep = &b.unit(id).ep;
                (*skip || ep.recovering) && ep.element.is_some_and(|e| e as i32 == want)
            }
            // 32F69C0: a remembered type without a running recovery is insufficient.
            Self::Recovering(who, kind) => b.action_target(s, *who).is_some_and(|id| {
                let ep = &b.unit(id).ep;
                ep.recovering && (kind.is_none() || ep.element == *kind)
            }),
            // 3276108 / 32DBFD4: a zero amount doesn't change the direction of an EP modifier.
            Self::ElementDamage(kind) => {
                m.is_element_damage() && (kind.is_none() || m.element == *kind)
            }
            // 3276364: check the direction, even for an amount of zero.
            Self::ElementHeal => m.is_element_heal(),
            // 32DC1B8: disabling the check does not switch it to the modifier.
            // 322940C: no minimum damage or other steps of the regular damage calculation.
            Self::Deadly(who, kind) => {
                let Some(a) = super::unit::parent_ability(b, s) else {
                    return false;
                };
                let Some(hit) = b.damage_node(&a) else {
                    return false;
                };
                let targets = &b.ability(&a).cast.targets;
                if targets.is_empty() || *kind != DamageType::Physical {
                    return false;
                }
                let Some(source) = b.action_target(s, *who) else {
                    return false;
                };
                let damage = b.unit(source).atk() * b.hit_state(&hit).scale;
                targets.iter().filter_map(|p| p.lock(b)).any(|id| {
                    let unit = b.unit(id);
                    damage - unit.get(crate::engine::Attribute::Def) >= unit.hp
                })
            }
            // 3232F94 / 99EA090: MathUtil.Equals, not raw FP equality.
            Self::ZeroScale => s.atk_info.atk_scale.near(Fp::from(0)),
            Self::AttackType(kind) => kind.is_none() || s.atk_info.damage == *kind,
            // 3276440: independent of cancellation.
            Self::IgnoreSp => m.ignore_for_sp,
            // 32F60E8: compare absolute HP at the event, not the modifier's real delta.
            Self::Hp(who, compare, fallback) => b.action_target(s, *who).is_some_and(|id| {
                compare.test(
                    b.unit(id).hp,
                    b.board(board)
                        .number("hp")
                        .map_or(*fallback, Fp::from_float),
                )
            }),
            // 32782E4 / 29D0A1C: even a cancelled modifier retains its other bits.
            Self::Share(bit) => {
                s.modifier.flags |= *bit;
                true
            }
            // 319D0A0 / 4351278: Blackboard.Assign converts current ES to float.
            Self::Es(who, key) => b.action_target(s, *who).is_some_and(|id| {
                b.write(board, key, Number(b.unit(id).es.as_float()));
                true
            }),
            // 3198334: this is the current value, even before a real delta exists.
            Self::Value(key, filter) => {
                if *filter && m.is_cancelled() {
                    return false;
                }
                b.write(board, key, Number(m.value().as_float()));
                true
            }
            // 31988B0 / 27355F8: only the target hears this recalculation. It applies no damage.
            Self::Damage {
                owner,
                scale,
                delta,
                calculate,
            } => {
                let Some(id) = b.action_target(s, *owner) else {
                    return false;
                };
                if m.is_cancelled() {
                    return false;
                }
                let factor = b.fp(board, scale, 1.);
                let mut value = if *delta {
                    m.real_delta.max(-m.real_delta)
                } else {
                    m.value()
                } * factor;
                if let Some(kind) = calculate {
                    let mut info = AttackInfo::new(value, *kind, Fp::from(1));
                    value = b.calculate_damage(None, id, &mut info, false);
                }
                if value.at_most(Fp::from(0)) {
                    return false;
                }
                b.write(board, "value", Number(value.as_float()));
                true
            }
        }
    }
}
