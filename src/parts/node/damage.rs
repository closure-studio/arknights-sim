use super::modifier::{MASK, MASKS, attack_type, damage_fields, way, within};
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, AttackInfo, Snapshot};
use crate::engine::{BattleController, Fp, Modifier, ObjectPtr};
use crate::entity::DamageType;
use crate::read::{Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;

// Modifier.SharedFlagIndex (cs 682667) and CancelReasonMask (cs 682735).
const ENVIRONMENT: u32 = 1 << 5;
fn shared(n: &mut Object<'_>, field: &str) -> Result<u32> {
    one_of(
        n,
        field,
        &[
            ("IS_CONTINUOUS", Modifier::IS_CONTINUOUS),
            ("IS_ENVIRONMENT_DAMAGE", ENVIRONMENT),
            (
                "DAMAGE_CAN_HURT_SLEEPING_ENTITY",
                Modifier::DAMAGE_CAN_HURT_SLEEPING_ENTITY,
            ),
        ],
        Data("require a supported shared modifier flag"),
    )
}

fn ignore_cancel(n: &mut Object<'_>) -> Result<u32> {
    let field = n.get("_ignoreCancelReasonMask")?;
    field.string()?.split(',').try_fold(0, |mask, part| {
        let bit = match part.trim() {
            "NONE" => 0,
            "UNHURTABLE" => 2,
            "MISS" => 4,
            "BLOCKED" => 8,
            "BLOCKED_WITH_DAMAGE_NUMBER" => 16,
            "INTERRUPT" => 32,
            "HIT_FAILED" => 64,
            "MINUS_HEALTH" => 128,
            _ => return Err(field.reject(Data("require a CancelReasonMask"))),
        };
        Ok(mask | bit)
    })
}

fn flag(n: &mut Object<'_>, field: &str, bit: u32) -> Result<u32> {
    Ok(if n.bool(field)? { bit } else { 0 })
}

fn multiplier(n: &mut Object<'_>, switch: &str) -> Result<Option<String>> {
    if n.bool(switch)? {
        Ok(Some(n.string("_multiplierKey")?.into()))
    } else {
        n.ignore(Unused::Native, &["_multiplierKey"]);
        Ok(None)
    }
}

#[derive(Debug)]
struct Damage {
    kind: DamageType,
    attack: u8,
    way: u8,
    ignore_sp: bool,
    flags: u32,
    times: Option<String>,
    base: Base,
}
#[derive(Debug)]
enum Base {
    Board {
        key: String,
        custom: Option<String>,
        environment: bool,
        ignore: u32,
        original: Option<Target>,
    },
    MaxHp {
        target: Target,
        from_source: bool,
        no_source: bool,
    },
}

/// NoSourceDamage.Execute 3224604.
pub(in crate::parts) fn no_source(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    let original = if n.bool("_setOriginalSource")? {
        Some(target(n, "_originalSourceType")?)
    } else {
        n.ignore(Unused::Native, &["_originalSourceType"]);
        None
    };
    Ok(Box::new(Damage {
        kind,
        attack,
        way: 0,
        ignore_sp: n.bool("_ignoreForSp")?,
        flags: flag(n, "_damageWithoutModify", 1 << 4)?
            | flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?
            | flag(n, "_instantKillLikeDamage", 1 << 13)?
            | flag(
                n,
                "_isNotChangeableValue",
                Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER,
            )?,
        times: multiplier(n, "_multiplierByKey")?,
        base: Base::Board {
            key: n.string("_damageKey")?.into(),
            custom: optional_key(n, "_modifierKey")?,
            environment: n.bool("_isEnvDamage")?,
            ignore: ignore_cancel(n)?,
            original,
        },
    }))
}

/// DamageViaMaxHpRatio.Execute 32262B4. The true branch reads snapshot.source (322640C).
pub(in crate::parts) fn max_hp(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    Ok(Box::new(Damage {
        kind,
        attack,
        way: way(n, "_applyWay")?,
        ignore_sp: n.bool("_ignoreForSp")?,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?
            | flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?,
        times: multiplier(n, "_multiplyByKey")?,
        base: Base::MaxHp {
            target: target(n, "_targetType")?,
            from_source: n.bool("_getMaxHpFromTarget")?,
            no_source: n.bool("_noSourceDamage")?,
        },
    }))
}

impl ActionNode for Damage {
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
        let value = |key| {
            let base = b.fp(board, key, 0.);
            self.times.as_ref().map_or(base, |k| {
                base * Fp::from(b.board(board).int(k).unwrap_or(1))
            })
        };
        let (source, target, atk, scale) = match &self.base {
            Base::Board { key, .. } => {
                let Some(id) = s.target else { return false };
                (None, id, value(key), b.fp(board, "atk_scale", 1.))
            }
            &Base::MaxHp {
                target,
                from_source,
                no_source,
            } => {
                let Some(id) = b.action_target(s, target) else {
                    return false;
                };
                let Some(by) = (if from_source { s.source } else { Some(id) }) else {
                    return false;
                };
                (
                    s.source.filter(|_| !no_source),
                    id,
                    value("hp_ratio") * b.unit(by).max_hp(),
                    Fp::from(1),
                )
            }
        };
        let info = AttackInfo::new(atk, self.kind, scale);
        let mut hit = b.damage_by_atk(source, target, info, false);
        hit.attack_type = self.attack;
        hit.apply_way = self.way;
        hit.ignore_for_sp = self.ignore_sp;
        hit.flags |= self.flags;
        if let Base::Board {
            custom,
            environment,
            ignore,
            original,
            ..
        } = &self.base
        {
            if let Some(key) = custom {
                hit.add_key(key);
            }
            if b.board(board)
                .truth("environment_dmage_flag")
                .unwrap_or(*environment)
            {
                hit.flags |= ENVIRONMENT;
            }
            hit.ignore_cancel = *ignore;
            hit.original_source = original
                .and_then(|t| b.action_target(s, t))
                .map(|id| ObjectPtr::new(b, id));
        }
        b.apply_modifier(target, &mut hit, false)
    }
}

#[derive(Debug)]
enum Source {
    Id(String),
    Unit(Target),
}

#[derive(Debug)]
struct Filter {
    cancel: bool,
    attack: u8,
    way: Option<u8>,
    damage: Option<u32>,
    shared: Option<u32>,
    source: Option<Source>,
    absent: Option<bool>,
}

/// FilterDamageModifer.Execute 32DBB60.
pub(in crate::parts) fn filter(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = if !n.bool("_filterModifierSource")? {
        n.ignore(
            Unused::Native,
            &["_filterBySourceId", "_sourceId", "_source"],
        );
        None
    } else if n.bool("_filterBySourceId")? {
        n.ignore(Unused::Native, &["_source"]);
        Some(Source::Id(n.string("_sourceId")?.into()))
    } else {
        n.ignore(Unused::Native, &["_sourceId"]);
        Some(Source::Unit(target(n, "_source")?))
    };
    let attack = if n.bool("_filterAttackType")? {
        attack_type(n, "_attackTypeFilter")?
    } else {
        n.ignore(Unused::Native, &["_attackTypeFilter"]);
        0
    };
    let way = if n.bool("_filterApplyWay")? {
        Some(way(n, "_applyWay")?)
    } else {
        n.ignore(Unused::Native, &["_applyWay"]);
        None
    };
    let damage = if n.bool("_filterDamageType")? {
        Some(one_of(n, "_damageMask", &MASKS, Data(MASK))?)
    } else {
        n.ignore(Unused::Native, &["_damageMask"]);
        None
    };
    let shared = if n.bool("_filterSharedMask")? {
        Some(shared(n, "_sharedFlag")?)
    } else {
        n.ignore(Unused::Native, &["_sharedFlag"]);
        None
    };
    let absent = if n.bool("_checkHasScource")? {
        Some(n.bool("_isNoSource")?)
    } else {
        n.ignore(Unused::Native, &["_isNoSource"]);
        None
    };
    Ok(Box::new(Filter {
        cancel: n.bool("_filterModifierCancelled")?,
        attack,
        way,
        damage,
        shared,
        source,
        absent,
    }))
}

impl ActionNode for Filter {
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
        let m = &s.modifier;
        if !m.is_damage()
            || self.cancel && m.is_cancelled()
            || m.attack_type & self.attack != self.attack
            || self
                .way
                .is_some_and(|mask| m.apply_way == 0 || m.apply_way & !mask != 0)
            || self.damage.is_some_and(|mask| !within(mask, m.damage))
            || self.shared.is_some_and(|flag| !m.has(flag))
        {
            return false;
        }
        let source = m.source(b);
        if let Some(check) = &self.source {
            let Some(id) = source else { return false };
            let matches = match check {
                Source::Id(key) => {
                    let actual = if b.is_enemy(id) {
                        b.enemy(id).prefab_key()
                    } else {
                        &b.character_data(id).member.character
                    };
                    actual == key
                }
                Source::Unit(target) => b.action_target(s, *target) == Some(id),
            };
            if !matches {
                return false;
            }
        }
        self.absent.is_none_or(|absent| source.is_none() == absent)
    }
}
