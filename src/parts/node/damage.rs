use super::modifier::{MASK, MASKS, attack_type, damage_fields, way, within};
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, AttackInfo, Snapshot};
use crate::engine::{BattleController, BlackboardValue, Fp, Modifier, ObjectPtr};
use crate::entity::{Attribute, DamageType};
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
    Attribute {
        source: Target,
        target: Target,
        from_source: bool,
        attribute: Attribute,
        scale: String,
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

/// DamageViaAttr.Execute 3227500. True selects the source (3227648), as for max HP.
pub(in crate::parts) fn via_attr(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    Ok(Box::new(Damage {
        kind,
        attack,
        way: way(n, "_applyWay")?,
        ignore_sp: n.bool("_ignoreForSp")?,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?
            | flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?,
        times: multiplier(n, "_multiplierByKey")?,
        base: Base::Attribute {
            source: target(n, "_sourceType")?,
            target: target(n, "_targetType")?,
            attribute: super::buff::attribute(n)?,
            from_source: n.bool("_getAttrFromTarget")?,
            scale: n.string("_blackboardKey")?.into(),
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
            Base::Attribute {
                source,
                target,
                from_source,
                attribute,
                scale,
            } => {
                let Some(id) = b.action_target(s, *target) else {
                    return false;
                };
                let source = b.action_target(s, *source);
                let Some(by) = (if *from_source { source } else { Some(id) }) else {
                    return false;
                };
                let mut atk = b.unit(by).get(*attribute);
                if let Some(key) = &self.times {
                    atk = atk * b.fp(board, key, 1.);
                }
                (source, id, atk, b.fp(board, scale, 0.))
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

/// FixedValueHeal.Execute 325E118.
#[derive(Debug)]
struct FixedHeal {
    source: Target,
    target: Target,
    key: String,
    force: bool,
}
pub(in crate::parts) fn fixed_heal(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(FixedHeal {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        key: n.string("_healValueKey")?.into(),
        force: n.bool("_ignoreHealFree")?,
    }))
}
impl ActionNode for FixedHeal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        2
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
        let by = b
            .action_target(s, self.source)
            .map(|who| ObjectPtr::new(b, who));
        let amount = b.fp(board, &self.key, 0.) * b.fp(board, "heal_scale", 1.);
        let mut heal = Modifier::heal(amount, by, ObjectPtr::new(b, id));
        b.apply_modifier(id, &mut heal, self.force)
    }
}

#[derive(Debug)]
struct Strike {
    source: Target,
    target: Target,
    kind: DamageType,
    attack: u8,
    ignore_sp: bool,
    flags: u32,
    ignore: u32,
    custom: String,
    scale: String,
    real: bool,
    final_value: bool,
    power: Power,
}
#[derive(Debug)]
enum Power {
    Fixed {
        recipient: Target,
        key: String,
        times: Option<String>,
        hears: bool,
        no_source: bool,
    },
    Advanced {
        default: f32,
        way: u8,
        miss: u32,
        host: bool,
        emit: bool,
        no_source: bool,
        only_calculate: bool,
    },
}

/// FixedValueDamage.Execute 3225980.
pub(in crate::parts) fn fixed(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if n.bool("_devideDamageFromAbilityCnt")? {
        return Err(n.reject(
            "_devideDamageFromAbilityCnt",
            Data("require no AbilityStandard cast-target division"),
        ));
    }
    let (kind, attack) = damage_fields(n)?;
    let mut flags = flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?
        | flag(n, "_isEnvDamage", ENVIRONMENT)?
        | flag(n, "_forceDisplayDamageNum", 1 << 11)?
        | flag(n, "_undeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?;
    if flags & Modifier::SKIP_MODIFIER_EVENT != 0 {
        flags |= flag(
            n,
            "_considerUnhurtable",
            Modifier::SKIP_MODIFIER_CONSIDER_UNHURTABLE,
        )?;
    } else {
        n.ignore(Unused::Native, &["_considerUnhurtable"]);
    }
    Ok(Box::new(Strike {
        source: target(n, "_damageSourceType")?,
        target: target(n, "_targetType")?,
        kind,
        attack,
        flags,
        ignore_sp: n.bool("_ignoreForSp")?,
        ignore: ignore_cancel(n)?,
        custom: n.string("_modifierKey")?.into(),
        scale: n.string("_atkScaleKey")?.into(),
        real: n.bool("_assignRealDamageToBB")?,
        final_value: n.bool("_assignFinalDamageToBB")?,
        power: Power::Fixed {
            recipient: target(n, "_damageTargetType")?,
            key: n.string("_damageKey")?.into(),
            times: multiplier(n, "_multiplierByKey")?,
            hears: n.bool("_triggerOnCalculateDamage")?,
            no_source: n.bool("_noSourceDamage")?,
        },
    }))
}

/// AdvancedApplyDamage.Execute 322372C. PreprocessForProjectile 3224070 can also supply a lost source.
pub(in crate::parts) fn advanced(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if n.bool("_forceUseProjectileCachedAtk")? {
        return Err(n.reject(
            "_forceUseProjectileCachedAtk",
            Data("require live attack without projectile cache"),
        ));
    }
    let direct = site.names.last().is_some_and(|(key, _)| {
        site.t.raw[*key]["eventToActions"][site.event.row().name]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|v| std::ptr::eq(v, n.field.value)))
    });
    if !direct {
        return Err(n.reject(
            "$type",
            Data("require a direct buff action with no projectile preprocessing"),
        ));
    }
    n.ignore(
        Unused::Native,
        &[
            "_getCachedAtkFromBlackboard",
            "_cachedAtkKey",
            "_useSourceWhenUseCachedAtk",
        ],
    );
    let (kind, attack) = damage_fields(n)?;
    let mut flags = flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?;
    if n.bool("_setSharedFlag")? {
        flags |= shared(n, "_sharedFlagIndex")?;
    } else {
        n.ignore(Unused::Native, &["_sharedFlagIndex"]);
    }
    Ok(Box::new(Strike {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        kind,
        attack,
        flags,
        ignore_sp: n.bool("_ignoreForSp")?,
        ignore: ignore_cancel(n)?,
        custom: n.string("_modifierKey")?.into(),
        scale: n.string("_atkScaleVar")?.into(),
        real: n.bool("_assignRealDamageToBB")?,
        final_value: n.bool("_assignFinalDamageToBB")?,
        power: Power::Advanced {
            default: n.float("_defaultAtkScale")?,
            way: way(n, "_applyWay")?,
            miss: one_of(n, "_ignoreMissFlag", &MASKS, Data(MASK))?,
            host: n.bool("_baseOnHostAtk")?,
            emit: n.bool("_emitSourceOnCalculateDamage")?,
            no_source: n.bool("_noSource")?,
            only_calculate: n.bool("_onlyUseSourceOnCalculateDamage")?,
        },
    }))
}

impl ActionNode for Strike {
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
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        let source = b.action_target(s, self.source);
        let (mut hit, recipient) = match &self.power {
            Power::Fixed {
                recipient,
                key,
                times,
                hears,
                no_source,
            } => {
                let Some(to) = b.action_target(s, *recipient) else {
                    return false;
                };
                let mut atk = b.fp(board, key, 0.);
                if let Some(key) = times {
                    atk = atk * b.fp(board, key, 1.);
                }
                let info = AttackInfo::new(atk, self.kind, b.fp(board, &self.scale, 1.));
                (
                    b.damage_by_atk(source.filter(|_| !*no_source), id, info, *hears),
                    to,
                )
            }
            &Power::Advanced {
                default,
                way,
                miss,
                host,
                emit,
                no_source,
                only_calculate,
            } => {
                let Some(by) = source else { return false };
                let scale = b.fp(board, &self.scale, default);
                let info = |atk| AttackInfo::new(atk, self.kind, scale);
                let mut hit = if host {
                    let Some(atk) = b.host_attack(by) else {
                        return false;
                    };
                    b.damage_by_atk(emit.then_some(by), id, info(atk), emit)
                } else {
                    let attack = info(b.unit(by).atk());
                    if no_source && !only_calculate {
                        b.damage_by_atk(None, id, attack, false)
                    } else {
                        super::hit::by_source(b, by, id, attack)
                    }
                };
                if !host && no_source && only_calculate {
                    hit.source = None;
                }
                hit.apply_way = way;
                hit.ignore_miss |= miss;
                (hit, id)
            }
        };
        hit.attack_type = self.attack;
        hit.ignore_for_sp = self.ignore_sp;
        hit.flags |= self.flags;
        hit.ignore_cancel = self.ignore;
        // 3223C50 and 3225ED8 add even the empty literal before the board key.
        hit.add_key(&self.custom);
        super::modifier::add_keys(&mut hit, None, b, board);
        let applied = b.apply_modifier(recipient, &mut hit, false);
        if self.real || self.final_value {
            let delta = if self.final_value {
                hit.final_delta()
            } else {
                hit.real_delta
            };
            b.write(
                board,
                "value",
                BlackboardValue::Number(delta.as_float().abs()),
            );
        }
        applied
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
