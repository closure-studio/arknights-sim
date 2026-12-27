use super::modifier::{MASK, MASKS, attack_type, damage_fields, way, within};
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, AttackInfo, Snapshot};
use crate::engine::{
    BattleController, BlackboardValue, Fp, Modifier, ObjectPtr, OptionsData, TargetOptions,
};
use crate::entity::{Attribute, BUFF_ATTACK, BattleSide, DamageType};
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
    CurrentHp {
        target: Target,
        ceil: bool,
        floor: Option<String>,
        hears: bool,
        custom: Option<String>,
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

/// DamageViaCurHpRatio.Execute 3226840.
pub(in crate::parts) fn current_hp(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    let floor = if n.bool("_damageNoLessThanValueBasedOnSourceAtk")? {
        Some(n.string("_atkScaleKey")?.into())
    } else {
        n.ignore(Unused::Native, &["_atkScaleKey"]);
        None
    };
    Ok(Box::new(Damage {
        kind,
        attack,
        way: way(n, "_applyWay")?,
        ignore_sp: n.bool("_ignoreForSp")?,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?
            | flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?,
        times: None,
        base: Base::CurrentHp {
            target: target(n, "_targetType")?,
            ceil: n.bool("_ceilingDamageToInt")?,
            floor,
            hears: n.bool("_triggerOnCalculateDamage")?,
            custom: optional_key(n, "_modifierKey")?,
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
            Base::CurrentHp {
                target,
                ceil,
                floor,
                ..
            } => {
                let Some(id) = b.action_target(s, *target) else {
                    return false;
                };
                let mut atk = value("hp_ratio") * b.unit(id).hp;
                // FP.Ceiling 99EE840, before the optional attack floor.
                if *ceil && atk.raw_value() as u32 != 0 {
                    atk = Fp::from(atk.as_int()) + Fp::from(1);
                }
                if let (Some(key), Some(by)) = (floor, s.source) {
                    atk = atk.max(b.unit(by).atk() * b.fp(board, key, 0.));
                }
                (s.source, id, atk, Fp::from(1))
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
        let hears = matches!(self.base, Base::CurrentHp { hears: true, .. });
        let mut hit = b.damage_by_atk(source, target, info, hears);
        if let Base::CurrentHp {
            custom: Some(key), ..
        } = &self.base
        {
            hit.add_key(key);
        }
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
struct CopyHealth {
    source: Target,
    target: Target,
    ratio: bool,
    flags: u32,
}

pub(in crate::parts) fn copy_health(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(CopyHealth {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        ratio: n.bool("_copyByRatio")?,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?,
    }))
}

impl ActionNode for CopyHealth {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    // 321AC84 subtracts the missing health, even if the recipient was already hurt.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(by), Some(to)) = (
            b.action_target(s, self.source),
            b.action_target(s, self.target),
        ) else {
            return false;
        };
        let unit = b.unit(by);
        let lost = if self.ratio {
            b.unit(to).max_hp() * (Fp::from(1) - unit.hp / unit.max_hp())
        } else {
            unit.max_hp() - unit.hp
        };
        let info = AttackInfo::new(lost, DamageType::Pure, Fp::from(1));
        let mut hit = b.damage_by_atk(None, to, info, false);
        hit.attack_type = BUFF_ATTACK;
        hit.flags |= self.flags;
        b.apply_modifier(to, &mut hit, false);
        true
    }
}

#[derive(Debug)]
struct Side {
    source: Target,
    target: Target,
    mask: u8,
}

fn side_mask(n: &mut Object<'_>) -> Result<u8> {
    one_of(
        n,
        "_sideMask",
        crate::parts::target::options::SIDES,
        Data("require a SideType"),
    )
    .map(|m| m as u8)
}

pub(in crate::parts) fn side(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Side {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        mask: side_mask(n)?,
    }))
}

impl ActionNode for Side {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32E32E8 doesn't require a damage modifier.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(by), Some(to)) = (
            b.action_target(s, self.source),
            b.action_target(s, self.target),
        ) else {
            return false;
        };
        b.unit(by).side.convert(self.mask) & b.unit(to).side.bit() != 0
    }
}

#[derive(Debug)]
struct Inverse {
    source: Target,
    mask: u8,
    kind: DamageType,
    attack: u8,
    has_source: bool,
    skip: bool,
    fixed: Option<String>,
    flags: u32,
    filter: bool,
}

pub(in crate::parts) fn inverse(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if optional_key(n, "_damageTypeKey")?.is_some() {
        return Err(n.reject(
            "_damageTypeKey",
            Data("require a static inverse damage type"),
        ));
    }
    let (kind, attack) = damage_fields(n)?;
    let fixed = if n.bool("_fixValue")? {
        Some(n.string("_damageValueKey")?.into())
    } else {
        n.ignore(Unused::Native, &["_damageValueKey"]);
        None
    };
    Ok(Box::new(Inverse {
        source: target(n, "_sourceType")?,
        mask: side_mask(n)?,
        kind,
        attack,
        has_source: n.bool("_hasSource")?,
        skip: n.bool("_skipSourceEvent")?,
        fixed,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?,
        filter: n.bool("_filterModifierCancelled")?,
    }))
}

impl ActionNode for Inverse {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        1
    }
    // 3227F18 tests the reflector's side relative to the original attacker.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let m = &s.modifier;
        if !m.is_damage()
            || self.filter && m.is_cancelled()
            || b.action_target(s, Target::ModifierTarget).is_none()
        {
            return false;
        }
        let (Some(to), Some(by)) = (m.source(b), b.action_target(s, self.source)) else {
            return false;
        };
        if b.unit(to).side.convert(self.mask) & b.unit(by).side.bit() == 0 {
            return false;
        }
        let atk = match &self.fixed {
            Some(key) => b.fp(board, key, 0.),
            None if self.has_source => b.unit(by).atk(),
            None => m.value(),
        };
        let info = AttackInfo::new(atk, self.kind, b.fp(board, "atk_scale", 1.));
        let mut hit = if self.has_source && !self.skip && self.fixed.is_none() {
            super::hit::by_source(b, by, to, info)
        } else {
            b.damage_by_atk(self.has_source.then_some(by), to, info, false)
        };
        hit.attack_type = self.attack;
        hit.apply_way = m.apply_way;
        hit.flags |= self.flags;
        b.apply_modifier(to, &mut hit, false)
    }
}

#[derive(Debug)]
struct Vampire {
    filter: bool,
    fixed: bool,
}

pub(in crate::parts) fn vampire(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Vampire {
        filter: n.bool("_filterModifierCancelled")?,
        fixed: one_of(
            n,
            "_healType",
            &[("DAMAGE_SCALE", false), ("FIXED", true)],
            Data("require DAMAGE_SCALE or FIXED"),
        )?,
    }))
}

impl ActionNode for Vampire {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        2
    }
    // 325F7F4 heals from value, not the HP change, and ignores refusal.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if self.filter && s.modifier.is_cancelled() {
            return false;
        }
        if !s.modifier.is_damage() {
            return true;
        }
        let amount = if self.fixed {
            b.fp(board, "value", 0.)
        } else {
            s.modifier.value() * b.fp(board, "heal_scale", 0.)
        };
        if !amount.at_most(Fp::default()) {
            let Some(id) = s.source else { return false };
            let ptr = ObjectPtr::new(b, id);
            let mut heal = Modifier::heal(amount, Some(ptr), ptr);
            b.apply_modifier(id, &mut heal, false);
        }
        true
    }
}

#[derive(Debug)]
struct AdvancedHeal {
    source: Target,
    target: Target,
    scale: String,
    dynamic: bool,
    threshold: bool,
    merge: Option<String>,
    custom: String,
    input: bool,
    force: bool,
}

pub(in crate::parts) fn advanced_heal(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let dynamic = n.bool("_useDynamicVar")?;
    if !dynamic && site.preprocess {
        return Err(n.reject(
            "_useDynamicVar",
            Data("projectile heals require dynamic attack without a node cache"),
        ));
    }
    Ok(Box::new(AdvancedHeal {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        scale: n.string("_healScaleKey")?.into(),
        dynamic,
        threshold: n.bool("_scaleUpIfUnderHpRatio")?,
        merge: optional_key(n, "_scaleUpByBlackboardKey")?,
        custom: n.string("_customModifierKey")?.into(),
        input: n.bool("_useInputTargetAsHealTarget")?,
        force: n.bool("_ignoreHealFree")?,
    }))
}

impl ActionNode for AdvancedHeal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        2
    }
    // 325E534: test HP on the input, then choose the actual recipient independently.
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
        let mut scale = b.fp(board, &self.scale, 1.);
        if self.threshold
            && crate::parts::target::sort::hp_ratio(b, id).at_most(b.fp(board, "hp_ratio", 1.))
        {
            scale = b.fp(board, "heal_scale_2", 1.);
        }
        if let Some(key) = &self.merge {
            scale = crate::parts::ability::hit::merge_scale(b.fp(board, key, 1.), scale);
        }
        let source = b.action_target(s, self.source);
        let atk = if self.dynamic {
            b.fp(board, "dynamic", 0.)
        } else if let Some(by) = source {
            b.unit(by).atk()
        } else {
            return false;
        };
        let info = AttackInfo::new(atk, DamageType::Heal, scale);
        let amount = b.unit(id).calculate(&info, None);
        let Some(to) = (if self.input { Some(id) } else { s.target }) else {
            return false;
        };
        let mut heal = Modifier::heal(
            amount,
            source.map(|by| ObjectPtr::new(b, by)),
            ObjectPtr::new(b, to),
        );
        heal.add_key(&self.custom);
        super::modifier::add_keys(&mut heal, None, b, board);
        b.apply_modifier(to, &mut heal, self.force)
    }
}

#[derive(Debug)]
struct AoeHeal {
    source: Target,
    target: Target,
    side: BattleSide,
    area: super::modifier::Area,
    options: std::sync::Arc<OptionsData>,
    exclude: bool,
    scale: String,
    force: bool,
}

pub(in crate::parts) fn aoe_heal(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if n.bool("_createEffect")? {
        return Err(n.reject(
            "_createEffect",
            Data("require a heal without an unindexed effect"),
        ));
    }
    n.ignore(Unused::Native, &["_healEffectKey"]);
    if n.bool("_useAttackRange")? {
        return Err(n.reject("_useAttackRange", Data("require a named healing range")));
    }
    let sides = &[("ALLY", BattleSide::Ally), ("ENEMY", BattleSide::Enemy)];
    Ok(Box::new(AoeHeal {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        side: one_of(n, "_sourceSideType", sides, Data("require ALLY or ENEMY"))?,
        area: super::modifier::Area::Range(optional_key(n, "_rangeId")?),
        options: super::flow::options(n)?,
        exclude: n.bool("_excludeTarget")?,
        scale: n.string("_healScale")?.into(),
        force: n.bool("_ignoreHealFree")?,
    }))
}

impl ActionNode for AoeHeal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 325EC30 and 325F678: the configured side binds the search, not the live source's side.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(anchor) = b.action_target(s, self.target) else {
            return false;
        };
        let source = b.action_target(s, self.source);
        let ptr = source.map(|by| ObjectPtr::new(b, by));
        let options = TargetOptions::bind_from(
            self.options.clone(),
            b,
            self.side,
            ptr.unwrap_or(ObjectPtr::NULL),
        );
        let scale = b.fp(board, &self.scale, 1.);
        let mut found = self
            .area
            .find(b, board, anchor, &options)
            .unwrap_or_default();
        if let Some(by) = source {
            found.retain(|&id| b.unit(by).map_layer == b.unit(id).map_layer);
        }
        for id in found {
            if self.exclude && id == anchor {
                continue;
            }
            let (atk, target) = match source {
                Some(by) => (b.unit(by).atk(), id),
                None => {
                    let Some(to) = s.target else { return false };
                    (Fp::from(-1), to)
                }
            };
            let info = AttackInfo::new(atk, DamageType::Heal, scale);
            let amount = b.unit(target).calculate(&info, None);
            let mut heal = Modifier::heal(amount, ptr, ObjectPtr::new(b, id));
            b.apply_modifier(id, &mut heal, self.force);
        }
        true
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
    if site.preprocess {
        return Err(n.reject(
            "$type",
            Data("require AdvancedApplyDamage without projectile preprocessing"),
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
