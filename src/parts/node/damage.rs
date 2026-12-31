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

pub(super) fn ignore_cancel(n: &mut Object<'_>) -> Result<u32> {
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
        target: Target,
        apply_scale: bool,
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
    Es {
        source: Target,
        target: Target,
        no_source: bool,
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

/// BleedingDamageIncreasingReset.Execute 32318F0.
#[derive(Debug)]
struct BleedingReset;

pub(in crate::parts) fn bleeding_reset(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(BleedingReset))
}

impl ActionNode for BleedingReset {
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
        if board.is_none() {
            return false;
        }
        b.write(board, "dynamic", BlackboardValue::Number(-1.));
        true
    }
}

/// BleedingDamagePerSec.Execute 3231AF8.
#[derive(Debug)]
struct Bleeding {
    damage: String,
    base: Option<String>,
    duration: Option<String>,
    kind: DamageType,
    attack: u8,
    ratio: bool,
    flags: u32,
    ignore_sp: bool,
}

pub(in crate::parts) fn bleeding(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    // 3231F78: the source-free ramp passes the serialized damage kind through.
    if !matches!(
        (kind, attack),
        (DamageType::Pure | DamageType::Element, _) | (DamageType::Arts, BUFF_ATTACK)
    ) {
        return Err(n.reject("_damageType", Data("require PURE, ELEMENT or MAGICAL BUFF")));
    }
    if !matches!(attack, BUFF_ATTACK | crate::entity::NORMAL) {
        return Err(n.reject("_attackType", Data("require BUFF or NORMAL")));
    }
    if n.string("_elementDamageType")? != "NONE" {
        return Err(n.reject("_elementDamageType", Data("require NONE")));
    }
    let increasing = n.bool("_isIncreasingToCap")?;
    if !increasing {
        if kind != DamageType::Element {
            return Err(n.reject(
                "_isIncreasingToCap",
                Data("require increasing PURE or MAGICAL, or flat ELEMENT damage"),
            ));
        }
        n.ignore(Unused::Native, &["_durationToIncreaseKey"]);
    }
    if n.bool("_isEnvDamage")? {
        return Err(n.reject("_isEnvDamage", Data("require false")));
    }
    let mut required = |field| {
        optional_key(n, field)?
            .ok_or_else(|| n.reject(field, Data("require a nonempty damage parameter key")))
    };
    let damage = required("_damageKey")?;
    let duration = increasing
        .then(|| required("_durationToIncreaseKey"))
        .transpose()?;
    let base = optional_key(n, "_baseDamageKey")?;
    for (field, key) in [
        ("_damageKey", Some(&damage)),
        ("_baseDamageKey", base.as_ref()),
        ("_durationToIncreaseKey", duration.as_ref()),
    ] {
        if key
            .and_then(|k| site.board.number(k))
            .is_some_and(|v| !crate::parts::buff::in_range(v))
        {
            return Err(n.reject(field, Data("require binary32 within FP range")));
        }
    }
    Ok(Box::new(Bleeding {
        damage,
        base,
        duration,
        kind,
        attack,
        ratio: n.bool("_isRatioToMaxHp")?,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?,
        ignore_sp: n.bool("_ignoreForSp")?,
    }))
}

impl ActionNode for Bleeding {
    fn allowed_source(&self) -> SourceType {
        BUFF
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
        let (Some(buff), Some(target), Some(_)) = (s.buff, s.target, board) else {
            return false;
        };
        let Some(state) = b
            .any_unit(buff.target)
            .and_then(|u| u.buffs.state(buff.uid))
        else {
            return false;
        };
        let period = state.trigger_interval();
        let mut elapsed = b.fp(board, "dynamic", -1.);
        if elapsed.near(Fp::from(-1)) {
            elapsed = Fp::from(0);
            b.write(board, "dynamic", BlackboardValue::Number(0.));
        }
        let mut damage = b.fp(board, &self.damage, 0.);
        // 3231D58: scale before the ramp, not after adding base damage.
        if self.ratio {
            damage = damage * b.unit(target).max_hp();
        }
        if let Some(duration) = &self.duration {
            elapsed = elapsed + period;
            // 4351278 rounds the saved value to float, not the current tick's ratio.
            b.write(
                board,
                "dynamic",
                BlackboardValue::Number(elapsed.as_float()),
            );
            damage = damage * (elapsed / b.fp(board, duration, 0.)).clamp(Fp::from(0), Fp::from(1));
        }
        if let Some(base) = &self.base {
            damage = damage + b.fp(board, base, 0.);
        }
        let info = AttackInfo::new(damage * period, self.kind, Fp::from(1));
        let mut hit = b.damage_by_atk(None, target, info, false);
        hit.attack_type = self.attack; // 3231F78
        hit.flags |= self.flags; // 3231FF4
        hit.ignore_for_sp = self.ignore_sp; // 3231F8C–3231F9C.
        if b.board(board)
            .truth("environment_dmage_flag")
            .unwrap_or(false)
        {
            hit.flags |= ENVIRONMENT;
        }
        b.apply_modifier(target, &mut hit, false)
    }
}

/// FetchHpToBlackboard.Execute 3236890. The board supplies the desired HP, not a destination.
#[derive(Debug)]
struct FetchHp {
    target: Target,
    key: String,
    buff: Option<String>,
    ratio: bool,
    flags: u32,
}
pub(in crate::parts) fn fetch_hp(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    n.ignore(Unused::Native, &["_damageType"]);
    Ok(Box::new(FetchHp {
        target: target(n, "_targetType")?,
        key: n.string("_blackboardStr")?.into(),
        buff: optional_key(n, "_buffNameOfBlackboard")?,
        ratio: n.bool("_isHpRatio")?,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?,
    }))
}
impl ActionNode for FetchHp {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        1 // 3236814 DAMAGE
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
        let board = match &self.buff {
            None => board,
            Some(key) => b
                .enabled_buffs(id, key, crate::engine::By::Anyone)
                .next()
                .and_then(|first| b.unit(id).buffs.board(first.uid)),
        };
        let Some(value) = b.board(board).number(&self.key).map(Fp::from_float) else {
            return false;
        };
        let change = if self.ratio {
            (value - crate::parts::target::sort::hp_ratio(b, id)) * b.unit(id).max_hp()
        } else {
            value - b.unit(id).hp
        };
        if change == Fp::default() {
            return false;
        }
        // 3236B38: preserve the event pair even when the recipient is the buff owner.
        let mut hp = Modifier::hp(change, ObjectPtr::new(b, id));
        hp.source = s.source.map(|id| ObjectPtr::new(b, id));
        hp.target = s.target.map(|id| ObjectPtr::new(b, id));
        hp.flags |= self.flags;
        b.apply_modifier(id, &mut hp, false)
    }
}

#[derive(Debug)]
struct Equalize {
    source: Target,
    target: Target,
    ratio: Option<f32>,
    skip: bool,
}
#[derive(Debug)]
struct Exchange(Target, Target, u32);

pub(in crate::parts) fn exchange(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Exchange(
        target(n, "_sourceType")?,
        target(n, "_targetType")?,
        flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?
            | flag(n, "_isSkipEvent", Modifier::SKIP_MODIFIER_EVENT)?,
    )))
}
impl ActionNode for Exchange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 33317F0: prepare both changes before the first application can fire events.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        use crate::parts::target::sort::hp_ratio;
        let Some((a, c)) = b.action_target(s, self.0).zip(b.action_target(s, self.1)) else {
            return false;
        };
        let change = |from, to| {
            let delta = (hp_ratio(b, from) - hp_ratio(b, to)) * b.unit(to).max_hp();
            let mut hp = Modifier::hp(delta, ObjectPtr::new(b, to));
            hp.source = Some(ObjectPtr::new(b, from));
            hp.flags |= self.2;
            hp
        };
        let (mut first, mut second) = (change(c, a), change(a, c));
        b.apply_modifier(a, &mut first, false);
        b.apply_modifier(c, &mut second, false);
        true
    }
}

pub(in crate::parts) fn equalize(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let ratio = if n.bool("_useSourceHpRatio")? {
        n.ignore(Unused::Native, &["_hpRatio"]);
        None
    } else {
        Some(n.float("_hpRatio")?)
    };
    Ok(Box::new(Equalize {
        source: target(n, "_source")?,
        target: target(n, "_target")?,
        ratio,
        skip: n.bool("_skipModifierEvent")?,
    }))
}
impl ActionNode for Equalize {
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
        let Some((from, to)) = b
            .action_target(s, self.source)
            .zip(b.action_target(s, self.target))
        else {
            return false;
        };
        let ratio = |id| {
            let u = b.unit(id);
            (u.hp / u.max_hp()).clamp(Fp::from(0), Fp::from(1))
        };
        let wanted = self
            .ratio
            .map_or_else(|| ratio(from), |r| b.fp(board, "hp_ratio", r));
        let mut hp = Modifier::hp(
            (wanted - ratio(to)) * b.unit(to).max_hp(),
            ObjectPtr::new(b, to),
        );
        hp.source = Some(ObjectPtr::new(b, from));
        if self.skip {
            hp.flags |= Modifier::SKIP_MODIFIER_EVENT;
        }
        b.apply_modifier(to, &mut hp, false)
    }
}

#[derive(Debug)]
struct SplitSources {
    target: Target,
    attack: u8,
    key: String,
    effect: String,
    index: std::sync::Arc<crate::parts::effect::Index>,
}

pub(in crate::parts) fn split_sources(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let effect = optional_key(n, "_hitEffectKey")?.unwrap_or_default();
    Ok(Box::new(SplitSources {
        target: target(n, "_targetType")?,
        attack: attack_type(n, "_attackType")?,
        key: n.string("_buffKey")?.into(),
        index: effect_index(n, site, &effect, "_hitEffectKey")?,
        effect,
    }))
}

impl ActionNode for SplitSources {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }

    // 322D8A4/274F708: all listed marks, including disabled ones, in first-source order.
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
        if s.modifier.is_cancelled() || !s.modifier.is_damage() || self.key.is_empty() {
            return false;
        }
        let buffs = &b.unit(id).buffs;
        let mut sources = Vec::new();
        for uid in buffs.listed() {
            let Some(ptr) = buffs.source(uid) else {
                continue;
            };
            if buffs.data(uid).is_some_and(|data| data.key == self.key) && !sources.contains(&ptr) {
                sources.push(ptr);
            }
        }
        // 322E044: recheck after each application, without changing the divisor.
        let live = |b: &BattleController, p: ObjectPtr| p.lock(b).filter(|&id| b.alive(id));
        let count = sources.iter().filter(|&&p| live(b, p).is_some()).count();
        if count == 0 {
            return false;
        }
        let resistance = b.fp(board, "damage_resistance", 1.).max(Fp::from(0));
        let share = s.modifier.value() * resistance / Fp::from(count as i32);
        for ptr in sources {
            let Some(to) = live(b, ptr) else {
                continue;
            };
            // 322E148/2BF888C: calculate against the marked owner, apply to the source.
            let info = AttackInfo::new(share, DamageType::Pure, Fp::from(1));
            let mut hit = b.damage_by_atk(None, id, info, false);
            hit.attack_type = self.attack;
            hit.flags |= Modifier::SKIP_MODIFIER_EVENT;
            b.apply_modifier(to, &mut hit, false);
            if !self.effect.is_empty() {
                create_effect(&self.index, b, &self.effect, Some(id), to);
            }
        }
        true
    }
}

#[derive(Debug)]
struct Recalculate;
pub(in crate::parts) fn recalculate(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Recalculate))
}
impl ActionNode for Recalculate {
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
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let old = &s.modifier;
        if old.is_cancelled() || !old.is_damage() {
            return false;
        }
        let Some(from) = old.source(b).filter(|&id| b.is_character(id)) else {
            return false;
        };
        let Some(to) = old.target.and_then(|t| t.lock(b)) else {
            return false;
        };
        let scale = current_attack(b, from)
            .and_then(|a| crate::parts::ability::hit::original_scale(b, &a))
            .unwrap_or(Fp::from(0));
        let info = AttackInfo::new(b.unit(from).atk(), old.damage.unwrap(), scale);
        let mut hit = b.damage_by_atk(Some(from), to, info, false);
        hit.apply_way = old.apply_way;
        hit.attack_type = old.attack_type;
        s.modifier = hit;
        true
    }
}

#[derive(Debug)]
struct MovementDamage {
    source: Target,
    target: Target,
    init: bool,
    kind: DamageType,
    attack: u8,
}
pub(in crate::parts) fn movement_damage(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    Ok(Box::new(MovementDamage {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        init: n.bool("_isInit")?,
        kind,
        attack,
    }))
}
impl ActionNode for MovementDamage {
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
        let Some(to) = b.action_target(s, self.target).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let now = b.enemy(to).travel.distance;
        let delta = (Fp::from_float(now) - b.fp(board, "dynamic", now)).max(Fp::from(0));
        let atk = delta * b.fp(board, "value", 1.);
        b.write(board, "dynamic", BlackboardValue::Number(now));
        // 3227170: jumps above four tiles advance the baseline but do not hurt.
        if self.init || delta > Fp::from(4) {
            return true;
        }
        let from = b
            .action_target(s, self.source)
            .map(|id| ObjectPtr::new(b, id));
        let info = AttackInfo::new(atk, self.kind, Fp::from(1));
        // 3227260: the calculation has no source, the resulting modifier does.
        let mut calc = info;
        let value = b.calculate_damage(None, to, &mut calc, false);
        let mut hit = Modifier::damage(value, &info, from, ObjectPtr::new(b, to));
        hit.attack_type = self.attack;
        b.apply_modifier(to, &mut hit, false)
    }
}

/// NoSourceDamage.Execute 3224604.
pub(in crate::parts) fn no_source(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    no_source_damage(n)
}
pub(in crate::parts) fn no_source_damage(n: &mut Object<'_>) -> Node {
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
            target: Target::Target,
            apply_scale: true,
            key: n.string("_damageKey")?.into(),
            custom: optional_key(n, "_modifierKey")?,
            environment: n.bool("_isEnvDamage")?,
            ignore: ignore_cancel(n)?,
            original,
        },
    }))
}

/// NoSourceDamageNew.Execute 3224C84, empty PreprocessForProjectile 3224FE4.
pub(in crate::parts) fn no_source_new(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    Ok(Box::new(Damage {
        kind,
        attack,
        way: 0,
        ignore_sp: n.bool("_ignoreForSp")?, // 3224EC4–3224EC8
        flags: flag(n, "_damageWithoutModify", 1 << 4)?
            | flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?
            | flag(n, "_instantKillLikeDamage", 1 << 13)?,
        times: multiplier(n, "_multiplierByKey")?,
        base: Base::Board {
            target: target(n, "_targetType")?,
            apply_scale: n.bool("_applyAtkScale")?,
            key: n.string("_damageKey")?.into(),
            custom: None,
            environment: n.bool("_isEnvDamage")?,
            ignore: ignore_cancel(n)?,
            original: None,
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

/// DamageViaEs.Execute 3227A4C: no source notifications and no read of _ignoreForSp.
pub(in crate::parts) fn via_es(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    n.ignore(Unused::Native, &["_ignoreForSp"]);
    Ok(Box::new(Damage {
        kind,
        attack,
        way: way(n, "_applyWay")?,
        ignore_sp: false,
        flags: flag(n, "_skipModifierEvent", Modifier::SKIP_MODIFIER_EVENT)?
            | flag(n, "_isUndeadable", Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME)?,
        times: None,
        base: Base::Es {
            source: target(n, "_sourceType")?,
            target: target(n, "_targetType")?,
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
            Base::Board {
                target,
                key,
                apply_scale,
                ..
            } => {
                let Some(id) = b.action_target(s, *target) else {
                    return false;
                };
                let scale = if *apply_scale {
                    b.fp(board, "atk_scale", 1.)
                } else {
                    Fp::from(1)
                };
                (None, id, value(key), scale)
            }
            &Base::Es {
                source,
                target,
                no_source,
            } => {
                let Some((id, by)) = b.action_target(s, target).zip(b.action_target(s, source))
                else {
                    return false;
                };
                // 3227B9C–C38: even the unattributed hit uses the selected source's ES.
                (
                    (!no_source).then_some(by),
                    id,
                    b.unit(by).es,
                    b.fp(board, "atk_scale", 1.),
                )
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
            // 3224FBC: the calculation target need not be the recipient.
            return s
                .target
                .is_some_and(|to| b.apply_modifier(to, &mut hit, false));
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
struct HealViaDamage {
    owner: Target,
    ability: String,
    scale: String,
}

pub(in crate::parts) fn heal_via_damage(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(HealViaDamage {
        owner: target(n, "_owner")?,
        ability: n.string("_healAbilityName")?.into(),
        scale: n.string("_scaleKey")?.into(),
    }))
}

impl ActionNode for HealViaDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        2
    }
    // 325FD08, 2735C0C: calculate on the owner, but cast from the snapshot source.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if s.modifier.is_cancelled() {
            return false;
        }
        let owner = b.action_target(s, self.owner);
        let Some(id) = owner.filter(|_| s.modifier.is_damage()) else {
            return true;
        };
        let atk = s.modifier.value() * b.fp(board, &self.scale, 0.);
        if atk.at_most(Fp::default()) {
            return true;
        }
        let info = AttackInfo::new(atk, DamageType::Heal, Fp::from(1));
        let value = b.unit(id).calculate(&info, None);
        if let Some(a) = s.source.and_then(|id| b.named_ability(id, &self.ability)) {
            let dest = b.ability(&a).board.clone();
            b.write(
                Some(&dest),
                "value",
                BlackboardValue::Number(value.as_float()),
            );
            b.cast_direct(&a, None, true);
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
    if !dynamic && site.preprocess.binds() {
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
    effect: Option<(std::sync::Arc<crate::parts::effect::Index>, String)>,
}

pub(in crate::parts) fn aoe_heal(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let effect = if n.bool("_createEffect")? {
        let fallback = optional_key(n, "_healEffectKey")?.unwrap_or_default();
        let key = site.board.text("effect").unwrap_or(&fallback);
        if key.is_empty() {
            return Err(n.reject("_createEffect", Data("require an indexed heal effect")));
        }
        let index = effect_index(n, site, key, "_createEffect")?;
        Some((index, fallback))
    } else {
        n.ignore(Unused::Native, &["_healEffectKey"]);
        None
    };
    if n.bool("_useAttackRange")? {
        return Err(n.reject("_useAttackRange", Data("require a named healing range")));
    }
    let sides = &[("ALLY", BattleSide::Ally), ("ENEMY", BattleSide::Enemy)];
    Ok(Box::new(AoeHeal {
        effect,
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
                    // AOEHeal is not a projectile preprocessor; its cached attack stays at -1 (325F638).
                    (Fp::from(-1), to)
                }
            };
            let info = AttackInfo::new(atk, DamageType::Heal, scale);
            let amount = b.unit(target).calculate(&info, None);
            let mut heal = Modifier::heal(amount, ptr, ObjectPtr::new(b, id));
            b.apply_modifier(id, &mut heal, self.force);
            if let Some((index, fallback)) = &self.effect {
                let key = b.board(board).text("effect").unwrap_or(fallback).to_owned();
                create_effect(index, b, &key, source, id);
            }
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

#[derive(Clone, Debug)]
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
#[derive(Clone, Debug)]
enum Power {
    Fixed {
        recipient: Target,
        key: String,
        times: Option<String>,
        hears: bool,
        no_source: bool,
    },
    Advanced {
        force: bool,
        with_source: bool,
        cache: Option<String>,
        shot: Option<crate::entity::HitRef>,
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
    let force = n.bool("_forceUseProjectileCachedAtk")?;
    let carrier = site.preprocess == super::Preprocess::Carrier;
    let shared_list = site.preprocess == super::Preprocess::Shared;
    // An own list of a projectile: its nodes keep the cache of that projectile.
    let nested = site.preprocess == super::Preprocess::Own
        || !site.t.launching.is_empty() && (site.per_target || site.names.is_empty());
    if force && site.names.is_empty() && !carrier && !shared_list && !nested {
        return Err(n.reject(
            "_forceUseProjectileCachedAtk",
            Data("require a buff template for cached attack"),
        ));
    }
    let host = n.bool("_baseOnHostAtk")?;
    let no_source = n.bool("_noSource")?;
    let only_calculate = n.bool("_onlyUseSourceOnCalculateDamage")?;
    if site.preprocess.binds() && (host || no_source) {
        return Err(n.reject(
            if host { "_baseOnHostAtk" } else { "_noSource" },
            Data("require ordinary source damage for a carrier projectile"),
        ));
    }
    let mut with_source = false;
    let cache = if force {
        let from_board = n.bool("_getCachedAtkFromBlackboard")?;
        if !from_board && !carrier && !shared_list {
            return Err(n.reject(
                "_getCachedAtkFromBlackboard",
                Data("require a blackboard cache"),
            ));
        }
        if host {
            return Err(n.reject("_baseOnHostAtk", Data("require cached attack without host")));
        }
        if no_source && !only_calculate {
            return Err(n.reject("_noSource", Data("require cached attack, not source.atk")));
        }
        with_source = n.bool("_useSourceWhenUseCachedAtk")?;
        if with_source && !shared_list && !nested {
            return Err(n.reject(
                "_useSourceWhenUseCachedAtk",
                Data("require sourceless cached damage"),
            ));
        }
        if from_board {
            if carrier {
                return Err(n.reject(
                    "_getCachedAtkFromBlackboard",
                    Data("require the carrier's handout cache"),
                ));
            }
            let key = n.string("_cachedAtkKey")?;
            if key.is_empty() {
                return Err(n.reject("_cachedAtkKey", Data("require a nonempty attack key")));
            }
            Some(key.into())
        } else {
            n.ignore(Unused::Native, &["_cachedAtkKey"]);
            None
        }
    } else {
        n.ignore(
            Unused::Native,
            &[
                "_getCachedAtkFromBlackboard",
                "_cachedAtkKey",
                "_useSourceWhenUseCachedAtk",
            ],
        );
        None
    };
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
            force,
            with_source,
            cache,
            shot: None,
            default: n.float("_defaultAtkScale")?,
            way: way(n, "_applyWay")?,
            miss: one_of(n, "_ignoreMissFlag", &MASKS, Data(MASK))?,
            host,
            emit: n.bool("_emitSourceOnCalculateDamage")?,
            no_source,
            only_calculate,
        },
    }))
}

impl ActionNode for Strike {
    fn bind_hit(
        &self,
        b: &mut BattleController,
        cache: &mut Option<crate::entity::HitRef>,
    ) -> Option<std::sync::Arc<dyn ActionNode>> {
        let mut node = self.clone();
        let Power::Advanced { shot, .. } = &mut node.power else {
            return None;
        };
        *shot = Some(cache.get_or_insert_with(|| b.make_hit(Fp::from(1))).clone());
        Some(std::sync::Arc::new(node))
    }
    fn prepare_shot(&self, b: &mut BattleController, source: Option<crate::engine::InstanceId>) {
        if let Power::Advanced { shot: Some(h), .. } = &self.power {
            b.cache_attack(h, source);
        }
    }
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        1
    }
    fn execute(
        &self,
        b: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let target = b.action_target(s, self.target);
        let (mut hit, recipient) = match &self.power {
            Power::Fixed {
                recipient,
                key,
                times,
                hears,
                no_source,
            } => {
                let Some(id) = target else { return false };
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
                force,
                with_source,
                ref cache,
                ref shot,
                default,
                way,
                miss,
                host,
                emit,
                no_source,
                only_calculate,
            } => {
                // 322426C / 322387C: a missing key retains the node's last value, even on a failed hit.
                let cached = cache.as_ref().map(|key| {
                    let value = b.board(board).number(key);
                    let slot = match shot {
                        Some(h) => &mut b.hit_states.get_mut(h).cached,
                        None => me.value(b, Fp::from(-1)),
                    };
                    if let Some(value) = value {
                        *slot = Fp::from_float(value);
                    }
                    *slot
                });
                // 3223A74: a live source wins unless the cache was explicitly requested.
                let cached = cached.or_else(|| {
                    shot.as_ref()
                        .filter(|_| force || source.is_none())
                        .map(|h| b.hit_state(h).cached)
                });
                let Some(id) = target else { return false };
                let info = |b: &BattleController, atk| {
                    AttackInfo::new(atk, self.kind, b.fp(board, &self.scale, default))
                };
                let mut hit = if let Some(atk) = cached {
                    if source.is_none() && atk < Fp::from(0) {
                        return false;
                    }
                    // 3223A4C / 3223AA4: attribution is opt-in even if the source is still present.
                    let by = source.filter(|_| with_source);
                    b.damage_by_atk(by, id, info(b, atk), by.is_some())
                } else {
                    let Some(by) = source else { return false };
                    if host {
                        let Some(atk) = b.host_attack(by) else {
                            return false;
                        };
                        b.damage_by_atk(emit.then_some(by), id, info(b, atk), emit)
                    } else {
                        let attack = info(b, b.unit(by).atk());
                        if no_source && !only_calculate {
                            b.damage_by_atk(None, id, attack, false)
                        } else {
                            super::hit::by_source(b, by, id, attack)
                        }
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

/// SplashDamage.Execute 3230C04.
#[derive(Debug)]
struct Splash {
    source: Target,
    exclude: Option<Target>,
    kind: DamageType,
    attack: u8,
    way: u8,
    scale: String,
    effects: Option<std::sync::Arc<crate::parts::effect::Index>>,
}

pub(super) fn effect_index(
    n: &Object<'_>,
    site: &Site<'_, '_>,
    key: &str,
    field: &str,
) -> Result<std::sync::Arc<crate::parts::effect::Index>> {
    let p = site.t.prefabs;
    let index = p.effects.as_ref().or(p.action_effects.as_ref());
    if !key.is_empty() && !index.is_some_and(|i| i.knows(key)) {
        return Err(n.reject(
            field,
            Data("require an effect or explicit null in effect_index.json"),
        ));
    }
    Ok(index.cloned().unwrap_or_default())
}
pub(super) fn create_effect(
    index: &crate::parts::effect::Index,
    b: &mut BattleController,
    key: &str,
    source: Option<crate::engine::InstanceId>,
    id: crate::engine::InstanceId,
) {
    if !key.is_empty() && !index.knows(key) {
        b.refuse_effect(key.to_owned());
    } else {
        index.create(b, key, source, Some(id), false);
    }
}

// Character.GetCurrentAttackOrCombatAbility 2B6E310.
pub(super) fn current_attack(
    b: &BattleController,
    source: crate::engine::InstanceId,
) -> Option<crate::entity::AbilityRef> {
    if !b.is_character(source) {
        return None;
    }
    current_unit_attack(b, source)
}

// Unit slot 182: Character 2B6E310 and Enemy 2B7F380 select the same channels.
pub(super) fn current_unit_attack(
    b: &BattleController,
    source: crate::engine::InstanceId,
) -> Option<crate::entity::AbilityRef> {
    use crate::engine::ability::Channel;
    b.any_unit(source)?;
    b.in_combat(source)
        .then(|| b.channel(source, Channel::Combat))
        .flatten()
        .or_else(|| b.channel(source, Channel::Attack))
        // 2B6E530: the chosen channel must be an AbstractBasicAttack.
        .filter(|a| {
            b.ability(a)
                .own
                .find::<crate::parts::ability::hit::BasicState>()
                .is_some()
        })
}

pub(in crate::parts) fn splash(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let (kind, attack) = damage_fields(n)?;
    let exclude = if n.bool("_excludeTarget")? {
        Some(target(n, "_excludeTargetType")?)
    } else {
        n.ignore(Unused::Native, &["_excludeTargetType"]);
        None
    };
    let effects = if n.bool("_createEffect")? {
        let key = site.board.text("effect").unwrap_or_default();
        Some(effect_index(n, site, key, "blackboard[effect]")?)
    } else {
        None
    };
    Ok(Box::new(Splash {
        source: target(n, "_sourceType")?,
        exclude,
        kind,
        attack,
        way: way(n, "_sourceApplyWay")?,
        scale: n.string("_damageScale")?.into(),
        effects,
    }))
}

impl ActionNode for Splash {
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
        use crate::parts::ability::hit::{merge_scale, original_scale};

        // 3230D78 / 32317F8: both failure exits bypass the unlock at 3231330.
        const LOCK: &str = "avoid_dup_trigger_lock";
        b.write(board, LOCK, BlackboardValue::Number(1.));
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let scale = b.fp(board, &self.scale, 1.);
        let effect = b.board(board).text("effect").unwrap_or_default().to_owned();
        let current = || {
            let ability = current_attack(b, source)?;
            Some((original_scale(b, &ability)?, b.ability_selector(&ability)?))
        };
        if let Some((original, selector)) = current() {
            let scale = merge_scale(scale, original);
            if let Some(exclude) = self.exclude {
                if !b.selector(&selector).class.can_exclude() {
                    return false;
                }
                if let Some(id) = b.action_target(s, exclude) {
                    b.exclude_target(&selector, id);
                }
            }
            for id in b.find_targets(&selector).unwrap_or_default() {
                // 3231620: one effect per target even when ApplyModifier fails.
                let info = AttackInfo::new(b.unit(source).atk(), self.kind, scale);
                let mut hit = super::hit::by_source(b, source, id, info);
                hit.apply_way = self.way;
                hit.attack_type = self.attack;
                b.apply_modifier(id, &mut hit, false);
                if let Some(index) = &self.effects {
                    create_effect(index, b, &effect, Some(source), id);
                }
            }
            if self.exclude.is_some() {
                b.clear_excluded(&selector);
            }
        }
        b.write(board, LOCK, BlackboardValue::Number(0.));
        true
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Blackboard, BuffEvent, By, ability::Channel, scheduler::MAIN};
    use crate::entity::BuffTemplate;
    use crate::parts::{
        NODES,
        buff::BuffTable,
        node::{Subject, Templates, User},
    };
    use crate::read::{LoadError, Log, Table};
    use crate::stage::{
        GameData, GridPosition, Input, Member, Operation, Run, prefab::shipped::LEVEL_INPUTS,
    };
    use std::{collections::BTreeMap, path::Path, sync::LazyLock};

    fn template(
        name: &str,
        board: &Blackboard,
        edit: impl FnOnce(&mut serde_json::Value),
    ) -> std::result::Result<BuffTemplate, LoadError> {
        const FILE: &str = "data/battle/buff_template_data.json";
        static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
        let root = Path::new("data");
        Log::load(|log| {
            let mut row = TABLE.get(log, name)?.unwrap();
            edit(&mut row["eventToActions"]);
            let raw = BTreeMap::from([(name.to_owned(), row)]);
            let buffs = BuffTable::new(root);
            let breaks = BTreeMap::new();
            let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
            t.read(
                &[(name, Subject { own: true })],
                board,
                User {
                    log,
                    file: Path::new(FILE),
                    path: name,
                },
            )?;
            Ok(t.read.remove(name).unwrap())
        })
    }

    #[test]
    fn b3_sgass_suppresses_hit_sp_only_when_requested() {
        let mut bb = Blackboard::default();
        bb.put("damage", BlackboardValue::Number(50.));
        let (mut b, _, to) = crate::engine::edited_neighbours(|_| {});
        let board = b.boards.insert(bb.clone());
        let sp = &mut b.unit_mut(to).sp;
        sp.max = 2;
        sp.kinds = crate::stage::SpSource::Hit as i32;
        let mut s = b.snapshot();
        s.target = Some(to);
        for (ignore, points) in [(true, 0), (false, 1)] {
            let row = template("enemy_sgass[damage]", &bb, |events| {
                if !ignore {
                    events["ON_BUFF_TRIGGER"][0]["_ignoreForSp"] = false.into();
                }
            })
            .unwrap();
            let list = &row.lists[&BuffEvent::BuffTrigger];
            let hp = b.unit(to).hp;
            assert!(list.node(0).execute(&mut b, Some(&board), BUFF, &mut s));
            assert!(b.unit(to).hp < hp);
            assert_eq!(b.unit(to).sp.value(), Fp::from(points));
        }
    }

    #[test]
    fn b3_sgass_scales_the_integer_count_only_when_requested() {
        let mut bb = Blackboard::default();
        for (key, value) in [("damage", 50.), ("cnt", 3.), ("atk_scale", 2.)] {
            bb.put(key, BlackboardValue::Number(value));
        }
        let (mut b, _, to) = crate::engine::edited_neighbours(|_| {});
        let board = b.boards.insert(bb.clone());
        let mut s = b.snapshot();
        s.target = Some(to);
        for scale in [true, false] {
            let row = template("enemy_sgass[damage]", &bb, |events| {
                if !scale {
                    events["ON_BUFF_TRIGGER"][0]["_applyAtkScale"] = false.into();
                }
            })
            .unwrap();
            let list = &row.lists[&BuffEvent::BuffTrigger];
            let hp = b.unit(to).hp;
            let info = AttackInfo::new(
                Fp::from(150),
                DamageType::Arts,
                Fp::from(if scale { 2 } else { 1 }),
            );
            let expected = b.unit(to).calculate(&info, None);
            assert!(list.node(0).execute(&mut b, Some(&board), BUFF, &mut s));
            assert_eq!(hp - b.unit(to).hp, expected);
        }
    }

    #[test]
    fn agbbms_finish_caches_before_target_check_and_applies_without_attribution() {
        use crate::engine::{CancelReason, edited_neighbours};
        use crate::trace::Event;
        const NAME: &str = "agbbms_t[delay_damage]";
        let empty = Blackboard::default();
        let row = template(NAME, &empty, |_| {}).unwrap();
        let list = &row.lists[&BuffEvent::BuffFinish];
        let (mut b, source, target) = edited_neighbours(|_| {});
        let h = b.boards.insert(empty.clone());
        let mut s = b.snapshot();
        s.target = Some(target);
        let start = b.trace().unwrap().len();
        assert!(!b.run_actions(list, Some(&h), BUFF, &mut s));
        s.target = None;
        b.write(Some(&h), "atk", BlackboardValue::Number(250.));
        assert!(!b.run_actions(list, Some(&h), BUFF, &mut s));
        let ran = &b.trace().unwrap()[start..];
        assert!(ran.iter().all(|r| matches!(r.event, Event::Node { .. })));
        s.target = Some(target);
        let before = b.unit(target).hp;
        let uid = b.instance_uid(target);
        let other = b.boards.insert(empty.clone());
        let mut fork = b.clone();
        fork.write(Some(&h), "atk", BlackboardValue::Number(0.));
        // 3223928 accepts cached zero; ApplyModifier rejects the zero hit (29CEF78, 27AA044).
        for board in [&h, &other] {
            let start = fork.trace().unwrap().len();
            assert!(!fork.run_actions(list, Some(board), BUFF, &mut s));
            assert_eq!(fork.unit(target).hp, before);
            let rows = &fork.trace().unwrap()[start..];
            assert!(matches!(rows, [_, node] if matches!(node.event, Event::Node { .. })));
            assert_eq!(
                rows[0].event,
                Event::Modify {
                    uid,
                    source: 0,
                    target_type: 0,
                    damage_type: DamageType::Physical as i32,
                    amount: 0,
                    real: 0,
                    applied: 0,
                    reason: CancelReason::None as i32,
                }
            );
        }
        let hit = AttackInfo::new(Fp::from(250), DamageType::Physical, Fp::from(1));
        let expected = b.unit(target).calculate(&hit, None);
        assert!(expected > Fp::from(0));
        for by in [None, Some(source)] {
            let mut b = b.clone();
            s.source = by;
            let start = b.trace().unwrap().len();
            assert!(b.run_actions(list, Some(&other), BUFF, &mut s));
            assert_eq!(before - b.unit(target).hp, expected);
            let mut rows = b.trace().unwrap()[start..].iter();
            assert!(rows.any(|r| matches!(r.event, Event::Modify { uid: to, source: 0, target_type: 0, amount, .. } if to == uid && amount == expected.raw_value())));
        }
        for (field, value) in [
            ("_getCachedAtkFromBlackboard", false.into()),
            ("_useSourceWhenUseCachedAtk", true.into()),
            ("_baseOnHostAtk", true.into()),
            ("_noSource", true.into()),
            ("_cachedAtkKey", "".into()),
        ] {
            let why = template(NAME, &empty, |events| {
                events["ON_BUFF_FINISH"][0][field] = value;
            })
            .err()
            .unwrap()
            .to_string();
            assert!(
                why.contains(field) && why.contains("buff_template_data.json"),
                "{why}"
            );
        }
    }

    #[test]
    fn bpipe_splash_uses_the_original_scale_and_rolls_only_once() {
        let data = GameData::open(Path::new("data")).unwrap();
        let input = Input {
            squad: vec![Member {
                card: 1,
                character: "char_222_bpipe".into(),
                phase: 1,
                level: 1,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            }],
            operations: vec![Operation {
                stamp: (1_f32 / 30.).to_bits(),
                op: 0,
                card: 1,
                tile: GridPosition { row: 3, col: 5 },
                direction: 3,
            }],
        };
        let mut run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
        run.initial = run.cap;
        let event = BuffEvent::CalculateDamage;
        let list = run.templates["bpipe_t_1"].lists[&event].clone();
        let mut b = BattleController::new(0);
        b.start_game(run.into());
        for _ in 0..30 {
            b.on_tick(|_, _| {});
        }
        let owner = b.operators().next().unwrap().0;
        let buff = b
            .enabled_buffs(owner, "bpipe_t_1", By::Anyone)
            .next()
            .unwrap();
        let h = b.unit(owner).buffs.board(buff.uid).unwrap().clone();
        let scale = Fp::from_float(b.board(Some(&h)).number("atk_scale").unwrap());
        assert_eq!(
            b.board(Some(&h)).text("effect"),
            Some("bpipe_attack_02_hit")
        );
        let route = b.stage().routes.level[1].clone().unwrap();
        let [main, other] = [(); 2].map(|_| {
            b.spawn_with_route(
                MAIN,
                "enemy_1000_gopro_2",
                route.clone(),
                &Default::default(),
            )
            .unwrap()
        });
        for _ in 0..2 {
            b.on_tick(|_, _| {});
        }
        let at = b.ability_position(owner);
        b.set_position(main, at);
        b.hold(owner, &[main]);
        let attack = b.channel(owner, Channel::Attack).unwrap();
        b.scale_attack(&attack, Fp::from(2), true);
        let selector = b.ability_selector(&attack).unwrap();
        let hp = b.unit(main).hp;
        let before = b.unit(other).hp;
        let hit = AttackInfo::new(b.unit(owner).atk(), DamageType::Physical, scale);
        let expected = b
            .unit(other)
            .calculate(&hit, Some(b.unit(owner)))
            .min(before);
        assert!(expected > Fp::from(0));
        for nearby in [false, true] {
            let mut b = b.clone();
            b.set_position(other, if nearby { at } else { (at.0 + 5., at.1) });
            b.write(Some(&h), "prob", BlackboardValue::Number(1.));
            let draws = b.random_imp().drawn;
            let mut info = AttackInfo::new(b.unit(owner).atk(), DamageType::Physical, Fp::from(1));
            b.raise_attack(event, owner, main, &mut info);
            assert_eq!(b.random_imp().drawn, draws + 1);
            assert_eq!(info.atk_scale, scale);
            assert_eq!(b.unit(main).hp, hp);
            assert_eq!(
                before - b.unit(other).hp,
                if nearby { expected } else { Fp::from(0) }
            );
            assert_eq!(b.board(Some(&h)).int("avoid_dup_trigger_lock"), Some(0));
            assert!(b.validates(&selector, main));
        }
        let mut s = b.snapshot();
        assert!(!list.node(3).execute(&mut b, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).int("avoid_dup_trigger_lock"), Some(1));
        let mut board = b.board(Some(&h)).clone();
        board.put("effect", BlackboardValue::String("unindexed".into()));
        let why = template("bpipe_t_1", &board, |_| {})
            .err()
            .unwrap()
            .to_string();
        assert!(
            why.contains("blackboard[effect]") && why.contains("effect_index.json"),
            "{why}"
        );
        let why = template("bpipe_t_1", b.board(Some(&h)), |events| {
            events["ON_CALCULATE_DAMAGE"][3]["_attackType"] = "INVALID".into();
        })
        .err()
        .unwrap()
        .to_string();
        assert!(
            why.contains("_attackType") && why.contains("buff_template_data.json"),
            "{why}"
        );
    }
}
