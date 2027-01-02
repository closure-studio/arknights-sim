//! Nodes that change a hit or a heal, or make one.
use super::buff::new_buff;
use super::flow::options;
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, AttackInfo, Snapshot};
use crate::engine::{
    BattleController, BlackboardValue, BuffEvent, BuffId, CancelReason, Fp, InstanceId, Modifier,
    ObjectPtr, OptionsData, Sort, TargetOptions, TargetType,
};
use crate::entity::{
    ADDITION, AbilityBuff, BUFF_ATTACK, BuffData, DamageType, Flag, MELEE, NORMAL, RANGED, SPLASH,
};
use crate::parts::target::Comparison;
use crate::read::Rule::{Abilities, Data};
use crate::read::{Object, Result, Unused, every};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum OnModifier {
    Ensure(Option<String>),
    Cancel(CancelReason),
    IgnoreCancel(u32),
    IgnoreMiss(u32),
    HpScale(Fp),
    ZeroScale(Option<u8>),
    AttackAddition(Option<String>, Option<DamageType>, f32),
    CancelledBy(CancelReason),
    Cancellation(bool, Vec<CancelReason>),
    HpFloor,
    IsDamage,
    Resistance { mask: Option<u32>, fixed: f32 },
    Delta(TargetType, i32),
    AssignDelta(TargetType, String),
}

pub(in crate::parts) fn is_damage(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::IsDamage))
}

fn modifier_target(n: &mut Object<'_>) -> Result<TargetType> {
    use TargetType::*;
    one_of(
        n,
        "_modifierTargetType",
        &[
            ("HP", Hp),
            ("SP", Sp),
            ("EP", Ep),
            ("COST", Cost),
            ("LIFE_POINT", LifePoint),
        ],
        Data("require HP, SP, EP, COST or LIFE_POINT"),
    )
}

pub(in crate::parts) fn assign_delta(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::AssignDelta(
        modifier_target(n)?,
        n.string("_blackboardKey")?.into(),
    )))
}

pub(in crate::parts) fn real_delta(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let target = modifier_target(n)?;
    let op = crate::parts::target::tile::compare_type(n, "_condType")?;
    Ok(Box::new(OnModifier::Delta(target, op)))
}

pub(in crate::parts) fn ensure(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::Ensure(optional_key(n, "_key")?)))
}

const REASONS: &[(&str, CancelReason)] = {
    use CancelReason::*;
    &[
        ("NONE", None),
        ("UNHURTABLE", Unhurtable),
        ("MISS", Miss),
        ("BLOCKED", Blocked),
        ("BLOCKED_WITH_DAMAGE_NUMBER", BlockedWithDamageNumber),
        ("INTERRUPT", Interrupt),
        ("HIT_FAILED", HitFailed),
        ("MINUS_HEALTH", MinusHealth),
    ]
};

fn cancel_reason(n: &mut Object<'_>) -> Result<CancelReason> {
    one_of(n, "_reason", REASONS, Data("require a CancelReason"))
}

pub(in crate::parts) fn cancellation(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let field = n.get("_allowedCancelReasons")?;
    let reasons = if field.value.is_null() {
        Vec::new()
    } else {
        every(field.indexed()?.map(|item| {
            super::find(REASONS, item.string()?)
                .ok_or_else(|| item.reject(Data("require a CancelReason")))
        }))?
    };
    Ok(Box::new(OnModifier::Cancellation(
        n.bool("_acceptUncancelled")?,
        reasons,
    )))
}

pub(in crate::parts) fn cancel(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::Cancel(cancel_reason(n)?)))
}

pub(in crate::parts) fn ignore_cancel(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::IgnoreCancel(
        super::damage::ignore_cancel(n)?,
    )))
}

pub(in crate::parts) fn ignore_miss(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mask = one_of(n, "_ignoreMissFlag", &MASKS, Data(MASK))?;
    Ok(Box::new(OnModifier::IgnoreMiss(mask)))
}

pub(in crate::parts) fn zero_scale(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let required = if n.bool("_filterApplyWay")? {
        Some(way(n, "_applyWay")?)
    } else {
        n.ignore(Unused::Native, &["_applyWay"]);
        None
    };
    Ok(Box::new(OnModifier::ZeroScale(required)))
}

pub(in crate::parts) fn atk_addition(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let damage = if n.bool("_filterDamageType")? {
        Some(super::impact::damage_type(n)?)
    } else {
        n.ignore(Unused::Native, &["_damageType"]);
        None
    };
    Ok(Box::new(OnModifier::AttackAddition(
        optional_key(n, "_atkAdditionKey")?,
        damage,
        n.float("_defaultValue")?,
    )))
}

pub(in crate::parts) fn hp_scale(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let start = Fp::from_float(n.float("_startHpRatio")?);
    Ok(Box::new(OnModifier::HpScale(start)))
}

pub(in crate::parts) fn cancelled_by(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::CancelledBy(cancel_reason(n)?)))
}

pub(in crate::parts) fn hp_floor(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnModifier::HpFloor))
}

pub(in crate::parts) fn resistance(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mask = if n.bool("_filterDamageType")? {
        Some(one_of(n, "_damageMask", &MASKS, Data(MASK))?)
    } else {
        n.ignore(Unused::Native, &["_damageMask"]);
        None
    };
    Ok(Box::new(OnModifier::Resistance {
        mask,
        fixed: n.float("_fixedValue")?,
    }))
}

impl ActionNode for OnModifier {
    fn allowed_source(&self) -> SourceType {
        match self {
            Self::Resistance { .. } => BUFF,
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
        let m = &mut s.modifier;
        match self {
            // 3275DD0: cancellation doesn't change the damage type.
            Self::IsDamage => return m.is_damage(),
            Self::CancelledBy(reason) => return m.is_cancelled() && m.cancel_reason() == *reason,
            // 32DB254, allowedSource 32DB1EC.
            Self::Cancellation(accept, reasons) => {
                return m.is_damage()
                    && if m.is_cancelled() {
                        reasons.contains(&m.cancel_reason())
                    } else {
                        *accept
                    };
            }
            // DamageFixedValueResistance 322D500: the resistance is already signed.
            Self::Resistance { mask, fixed } => {
                if m.is_cancelled() || !m.is_damage() || mask.is_some_and(|v| !within(v, m.damage))
                {
                    return false;
                }
                let delta = b.fp(board, "damage_resistance", *fixed);
                m.set_value((m.value() + delta).max(Fp::from(0)));
            }
            // 3279324
            Self::AssignDelta(target, key) => {
                if m.is_cancelled() || m.target_type() != *target || board.is_none() {
                    return false;
                }
                b.write(board, key, BlackboardValue::Number(m.real_delta.as_float()));
            }
            // 32790EC: the recorded change includes shields and HP clamping.
            Self::Delta(target, op) => {
                return m.target_type() == *target
                    && crate::parts::target::tile::compare(m.real_delta, *op, Fp::default());
            }
            // 327854C / 29D1138: isOr is false even with an existing flag.
            Self::IgnoreMiss(mask) => m.ignore_miss = *mask,
            // 323316C: clear the attack scale, not the modifier or its cancellation flag.
            Self::ZeroScale(mask) => {
                if mask
                    .is_some_and(|mask| s.target.is_none_or(|id| mask & !b.all_apply_way(id) != 0))
                {
                    return false;
                }
                s.atk_info.atk_scale = Fp::from(0);
            }
            // 3228D30: filter the attack snapshot, not the modifier.
            Self::AttackAddition(key, damage, fallback) => {
                let Some(key) = key else { return false };
                if damage.is_some() && *damage != s.atk_info.damage {
                    return false;
                }
                s.atk_info.addition = s.atk_info.addition + b.fp(board, key, *fallback);
            }
            // 32195F8: the two MathUtil.LE guards skip the increase, not subsequent nodes.
            Self::HpScale(start) => {
                let Some(ratio) = super::condition::hp_ratio(b, s, ActionTargetType::Target) else {
                    return false;
                };
                let gap = *start - ratio;
                let step = b.fp(board, "hp_ratio_drop", 0.);
                let up = b.fp(board, "atk_scale_up", 0.);
                if !gap.at_most(Fp::default()) && !step.at_most(Fp::default()) {
                    s.atk_info.atk_scale = s.atk_info.atk_scale + gap * up / step;
                }
            }
            // 3278648, 29D1150: NONE leaves the existing mask intact and still succeeds.
            Self::IgnoreCancel(mask) => m.ignore_cancel |= mask,
            // 3278BC0: the next node still runs if cancellation was ignored.
            Self::Cancel(reason) => {
                m.cancel(*reason);
            }
            // 32769B0: the attack belongs to the modifier, not the buff.
            Self::Ensure(key) => {
                if m.is_cancelled() {
                    return false;
                }
                let Some(source) = m.source(b) else {
                    return false;
                };
                let default = if m.is_damage() {
                    "atk_scale"
                } else if m.is_heal() {
                    "heal_scale"
                } else {
                    return false;
                };
                let scale = b.fp(board, key.as_deref().unwrap_or(default), 1.);
                m.set_value(m.value().max(b.unit(source).atk() * scale));
            }
            // 3277AB0: the HP floor alone can change an immutable value.
            Self::HpFloor => {
                if m.is_cancelled() {
                    return false;
                }
                let Some(target) = s.target else { return false };
                let u = b.unit(target);
                let floor = u.max_hp() * b.fp(board, "min_hp_ratio", 0.);
                if u.hp - m.value() >= floor {
                    return false;
                }
                let flags = m.flags;
                m.flags &= !Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER;
                m.set_value((u.hp - floor).max(Fp::default()));
                m.flags = flags;
            }
        }
        true
    }
}

/// CompareModifierValueWithTargetType 3277E98.
#[derive(Debug)]
struct AgainstHp {
    target: ActionTargetType,
    op: Comparison,
    /// `_ignoreEs`: the shield does not count.
    bare: bool,
    /// `_ratio` of the maximum instead.
    ratio: Option<f32>,
}

pub(in crate::parts) fn against_hp(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let rule = Data("require HP: no buff of the game compares life points");
    one_of(n, "_targetType", &[("HP", ())], rule)?;
    let ratio = if n.bool("_useMaxRatio")? {
        n.ignore(Unused::Native, &["_ignoreEs"]);
        Some(n.float("_ratio")?)
    } else {
        n.ignore(Unused::Native, &["_ratio"]);
        None
    };
    Ok(Box::new(AgainstHp {
        target: target(n, "_modifierTarget")?,
        op: Comparison::read(n, "_condType")?,
        bare: ratio.is_none() && n.bool("_ignoreEs")?,
        ratio,
    }))
}

impl ActionNode for AgainstHp {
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
        if s.modifier.is_cancelled() {
            return false;
        }
        let unit = b.unit(id);
        let hp = match self.ratio {
            Some(ratio) => unit.max_hp() * b.fp(board, "ratio", ratio),
            None if self.bare => unit.hp,
            None => unit.es + unit.hp,
        };
        self.op.test(s.modifier.value(), hp)
    }
}

/// DamageTypeMask (cs 426162).
pub(super) const MASKS: [(&str, u32); 9] = [
    ("NONE", 0),
    ("PHYSICAL", 2),
    ("MAGICAL", 4),
    ("PHYSICAL_AND_MAGICAL", 6),
    ("PURE", 8),
    ("ANY_ATTACK_EXCEPT_ELEMENT", 14),
    ("HEAL", 16),
    ("ELEMENT", 32),
    ("ANY_ATTACK", 46),
];
pub(super) const MASK: &str = "require a member of DamageTypeMask";

/// Whether the DamageType of a modifier is in `mask`.
pub(super) fn within(mask: u32, damage: Option<DamageType>) -> bool {
    mask & DamageType::mask(damage) != 0
}

pub(super) fn way(node: &mut Object<'_>, name: &str) -> Result<u8> {
    one_of(
        node,
        name,
        &[
            ("NONE", 0),
            ("MELEE", MELEE),
            ("RANGED", RANGED),
            ("ALL", MELEE | RANGED),
        ],
        Data("require a SourceApplyWay"),
    )
}
pub(super) fn way_mask(node: &mut Object<'_>) -> Result<u8> {
    if node.bool("_filterApplyWay")? {
        way(node, "_applyWayFilter")
    } else {
        node.ignore(Unused::Native, &["_applyWayFilter"]);
        Ok(u8::MAX)
    }
}

/// Evade 31D8BF4: a share of the damage of these types misses.
#[derive(Debug)]
struct Evade {
    ways: u8,
    mask: u32,
}

pub(in crate::parts) fn evade(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    Ok(Box::new(Evade {
        ways: way(node, "_applyWayFilter")?,
        mask: mask?,
    }))
}

impl ActionNode for Evade {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let hit = &mut snapshot.modifier;
        // It draws nothing for one that is cancelled (31D8CDC), no damage or of another type (31D8CFC).
        if hit.is_cancelled()
            || !hit.is_damage()
            || !within(self.mask, hit.damage)
            || hit.apply_way & !self.ways != 0
        {
            return false;
        }
        let share = battle.fp(board, "prob", 0.);
        if !battle.dice(share.as_float()) {
            return false;
        }
        // 31D8E68: a hit that ignores its misses goes on, and nobody hears of one.
        if !hit.cancel(CancelReason::Miss) {
            return false;
        }
        if let Some(target) = snapshot.target {
            battle.raise_modifier(BuffEvent::EvadeDamage, target, hit);
        }
        true
    }
}

/// AtkScaleUp 32285D8.
#[derive(Debug)]
struct AtkScaleUp {
    way: Option<(u8, bool)>,
    /// Without one it does nothing (3228680).
    key: Option<String>,
    absent: f32,
    /// `_filterProjectileKey`.
    projectile: Option<String>,
    /// `_cancelIfAtkScaleZero`.
    cancels: bool,
    /// `_overwriteAtkScale`.
    overwrites: bool,
}

pub(in crate::parts) fn atk_scale_up(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let projectile = optional_key(node, "_filterProjectileKey");
    let way = if node.bool("_filterApplyWay")? {
        Some((way(node, "_applyWay")?, node.bool("_filterNoneApplyWay")?))
    } else {
        node.ignore(Unused::Native, &["_applyWay", "_filterNoneApplyWay"]);
        None
    };
    let (key, absent) = (
        optional_key(node, "_atkScaleKey"),
        node.float("_defaultValue"),
    );
    let (cancels, overwrites) = (
        node.bool("_cancelIfAtkScaleZero"),
        node.bool("_overwriteAtkScale"),
    );
    Ok(Box::new(AtkScaleUp {
        way,
        key: key?,
        absent: absent?,
        projectile: projectile?,
        cancels: cancels?,
        overwrites: overwrites?,
    }))
}

impl ActionNode for AtkScaleUp {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(key) = &self.key else {
            return false;
        };
        if let Some((required, none)) = self.way {
            let Some(target) = snapshot.target else {
                return false;
            };
            let actual = battle.all_apply_way(target);
            if if none {
                actual != 0
            } else {
                required & !actual != 0
            } {
                return false;
            }
        }
        // 32287DC–3228824
        if self.projectile.as_ref().is_some_and(|key| {
            let shot = snapshot.projectile;
            shot.is_none_or(|id| *battle.shot(id).data.key != **key)
        }) {
            return false;
        }
        let info = &mut snapshot.atk_info;
        if self.cancels && info.atk_scale == Fp::from(0) {
            return false;
        }
        let by = battle.fp(board, key, self.absent);
        info.atk_scale = if self.overwrites {
            by
        } else {
            // BattleUtil.MergeScale 2BF7F8C.
            (info.atk_scale * by).max(Fp::from(0))
        };
        true
    }
}

pub(super) fn damage_mask(node: &mut Object<'_>) -> Result<Option<u32>> {
    if node.bool("_filterDamageType")? {
        Ok(Some(one_of(node, "_damageMask", &MASKS, Data(MASK))?))
    } else {
        node.ignore(Unused::Native, &["_damageMask"]);
        Ok(None)
    }
}

#[derive(Debug)]
struct DistanceScale {
    source: ActionTargetType,
    target: ActionTargetType,
    mask: Option<u32>,
    ways: u8,
    min: f32,
    scale: f32,
    reverse: bool,
}
pub(in crate::parts) fn distance_scale(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(DistanceScale {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        mask: damage_mask(n)?,
        ways: way_mask(n)?,
        min: n.float("_minTriggerDistance")?,
        scale: n.float("_maxScale")?,
        reverse: n.bool("_reverseDistance")?,
    }))
}
impl ActionNode for DistanceScale {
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
        let m = &mut s.modifier;
        if m.is_cancelled() && m.is_damage()
            || self.mask.is_some_and(|mask| !within(mask, m.damage))
            || m.apply_way & !self.ways != 0
        {
            return false;
        }
        let min = b.fp(board, "min_dist", self.min);
        let max = b.fp(board, "max_dist", 100.); // MAP_MAX_MAGNITUDE 26860B0
        let scale = b.fp(board, SCALE, self.scale);
        let [a, z] = [from, to].map(|id| b.root_position(id));
        let (x, y) = (a[0] - z[0], a[1] - z[1]);
        let mut d = Fp::from_float((x * x + y * y).sqrt()).min(max);
        if self.reverse {
            d = (max - d).max(Fp::from(0));
        }
        m.set_value(m.value() * (Fp::from(1) + scale * (d - min).max(Fp::from(0)) / (max - min)));
        true
    }
}

/// DamageScale 322C0B4.
#[derive(Debug)]
struct DamageScale {
    ep: bool,
    element: Option<crate::entity::Element>,
    ways: u8,
    modifier: Option<String>,
    /// `_damageMask`, if it filters.
    mask: Option<u32>,
    one_minus: bool,
    /// `_isValidStackCnt` of one with `_isStackable`, which counts as often as the stack of its buff says.
    valid: Option<bool>,
    key: Option<String>,
    /// `_cachedDeltaValueToBBKey`: the entry that adds up what it has changed.
    cached: Option<String>,
}

pub(in crate::parts) fn damage_scale(
    node: &mut Object<'_>,
    ep: bool,
) -> Result<Box<dyn ActionNode>> {
    let mask = if ep { None } else { damage_mask(node)? };
    let element = if ep && node.bool("_filterElementType")? {
        Some(one_of(
            node,
            "_elementType",
            &crate::entity::ELEMENT_NAMES,
            Data("require an ElementType"),
        )?)
    } else {
        if ep {
            node.ignore(Unused::Native, &["_elementType"]);
        }
        None
    };
    let ways = way_mask(node)?;
    let modifier = if ep {
        None
    } else if node.bool("_filterModifierKey")? {
        Some(node.get("_modifierKey")?.string()?.to_owned())
    } else {
        node.ignore(Unused::Native, &["_modifierKey"]);
        None
    };
    let stacks = node.bool("_isStackable");
    let valid = node.bool("_isValidStackCnt");
    let one_minus = node.bool("_isOneMinus");
    let (key, cached) = (
        optional_key(node, "_customKey"),
        if ep {
            Ok(None)
        } else {
            optional_key(node, "_cachedDeltaValueToBBKey")
        },
    );
    Ok(Box::new(DamageScale {
        ep,
        element,
        ways,
        modifier,
        mask,
        one_minus: one_minus?,
        valid: if stacks? { Some(valid?) } else { None },
        key: key?,
        cached: cached?,
    }))
}

impl ActionNode for DamageScale {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let hit = &mut snapshot.modifier;
        // 322C1DC-1FC: one that is cancelled goes on if it is no damage.
        let gone = hit.is_cancelled() && (self.ep || hit.is_damage());
        if gone
            || self.element.is_some_and(|kind| hit.element != Some(kind))
            || self.mask.is_some_and(|mask| !within(mask, hit.damage))
            || hit.apply_way & !self.ways != 0
            || self.modifier.as_ref().is_some_and(|key| !hit.has_key(key))
        {
            return false;
        }
        let stack = |valid: bool| {
            let BuffId { target, uid } = snapshot.buff?;
            battle.unit(target).buffs.stack(uid, valid)
        };
        let count = match self.valid.map(stack) {
            None => 1,
            Some(Some(count)) => count,
            // 322C2BC.
            Some(None) => return false,
        };
        let own = match (self.ep, self.one_minus) {
            (true, true) => "ep_damage_resistance",
            (true, false) => "ep_damage_scale",
            (false, true) => ONE_MINUS,
            (false, false) => SCALE,
        };
        let by = battle.fp(board, self.key.as_deref().unwrap_or(own), 1.);
        let (zero, one, count) = (Fp::from(0), Fp::from(1), Fp::from(count));
        let scale = match self.valid {
            _ if self.ep && self.one_minus => (one - by).max(zero),
            _ if self.one_minus => (one - by * count).max(zero),
            Some(_) => by.max(zero) * count + one,
            None => by,
        };
        let before = hit.value();
        hit.set_value(before * scale);
        if let Some(key) = &self.cached {
            let sum = hit.value() - before + battle.fp(board, key, 0.);
            battle.write(board, key, BlackboardValue::Number(sum.as_float()));
        }
        true
    }
}

/// The entries that DamageScale reads without `_customKey` (322C360).
const SCALE: &str = "damage_scale";
const ONE_MINUS: &str = "damage_resistance";

/// BlockDamage 322A580: takes a hit away, or what a shield has left of it.
#[derive(Debug)]
struct BlockDamage {
    shield: Option<u32>,
    ways: u8,
    /// `_damageMask`, if it filters.
    mask: Option<u32>,
    /// The entry that says how much it can take: `dynamic` with `_useDynamicVar`, or `value` with
    /// `_useFixedValue`. It takes everything without either.
    most: Option<&'static str>,
    /// `_allowNegativeDynamicVar`: what it could not take also counts as used.
    below_zero: bool,
    /// By `_showDamageNumber`.
    reason: CancelReason,
}

/// The entry of what a shield has left, which one with a `value` writes as well (322A9B4).
const DYNAMIC: &str = "dynamic";

pub(in crate::parts) fn block_damage(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    let filters = node.bool("_filterDamageType");
    let ways = way_mask(node)?;
    // An effect and where it starts.
    let shown = &["_specifyBlockEffect", "_useSource", "_sourceType"];
    node.ignore(Unused::Battle, shown);
    let visible = node.bool("_showShieldUI")?;
    let (dynamic, fixed) = (node.bool("_useDynamicVar"), node.bool("_useFixedValue"));
    let below_zero = node.bool("_allowNegativeDynamicVar");
    let numbered = node.bool("_showDamageNumber");
    let (mask, dynamic, fixed) = (mask?, dynamic?, fixed?);
    Ok(Box::new(BlockDamage {
        shield: visible.then_some(mask),
        ways,
        mask: filters?.then_some(mask),
        most: match () {
            () if dynamic => Some(DYNAMIC),
            () if fixed => Some("value"),
            () => None,
        },
        below_zero: below_zero?,
        reason: match numbered? {
            true => CancelReason::BlockedWithDamageNumber,
            false => CancelReason::Blocked,
        },
    }))
}

impl ActionNode for BlockDamage {
    fn shield_mask(&self) -> Option<u32> {
        self.shield
    }
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let hit = &mut snapshot.modifier;
        let other = |mask| !within(mask, hit.damage);
        if hit.is_cancelled()
            || !hit.is_damage()
            || self.mask.is_some_and(other)
            || hit.apply_way & !self.ways != 0
            || hit.ignores(self.reason)
        {
            return false;
        }
        let zero = Fp::from(0);
        let mut taken = hit.value().max(zero);
        if let Some(key) = self.most {
            let most = battle.fp(board, key, 0.);
            taken = taken.min(most);
            let used = if self.below_zero { hit.value() } else { taken };
            let left = BlackboardValue::Number((most - used).as_float());
            battle.write(board, DYNAMIC, left);
        }
        let mut rest = hit.value() - taken;
        if rest.at_most(zero) {
            rest = zero;
            // 322AB0C and 322AB84. Only the buffs hear of it (27C206C).
            let target = hit.target.and_then(|target| target.lock(battle));
            let target = target.filter(|_| hit.cancel(self.reason));
            if let Some(target) = target {
                battle.raise_modifier(BuffEvent::BlockDamage, target, hit);
            }
        }
        hit.set_value(rest);
        true
    }
}

/// BlockElementDamage 322A00C: the shield belongs to the selected buff, not the action list.
#[derive(Debug)]
struct BlockElement {
    other: Option<(ActionTargetType, String)>,
    key: String,
}

pub(in crate::parts) fn block_element(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let external = n.bool("_shieldByAnotherSource")?;
    let key = optional_key(n, "_sourceBuffKey")?;
    let source = target(n, "_shieldSource")?;
    Ok(Box::new(BlockElement {
        other: key.filter(|_| external).map(|key| (source, key)),
        key: n.string("_shieldBlackboardKey")?.into(),
    }))
}

impl ActionNode for BlockElement {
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
        if s.modifier.is_cancelled() || !s.modifier.is_element_damage() {
            return false;
        }
        let shield = match &self.other {
            None => s.buff,
            Some((who, key)) => b
                .action_target(s, *who)
                .filter(|&id| b.instance_uid(id) != 0 && b.alive(id))
                .and_then(|id| b.enabled_buffs(id, key, crate::engine::By::Anyone).next()),
        };
        let board = shield.and_then(|buff| b.unit(buff.target).buffs.board(buff.uid));
        let Some(board) = board
            .filter(|h| !b.board(Some(h)).entries().is_empty())
            .cloned()
        else {
            return false;
        };
        let zero = Fp::from(0);
        let left = b.fp(Some(&board), &self.key, 0.) - s.modifier.value().max(zero);
        b.write(
            Some(&board),
            &self.key,
            BlackboardValue::Number(left.max(zero).as_float()),
        );
        s.modifier.set_value(-left.min(zero));
        true
    }
}

/// ConsumeTrySetHpZeroModifier 3279838.
#[derive(Debug)]
struct ConsumeTrySetHpZeroModifier {
    /// `_blockThisHpSet`: the HP stay as they are.
    blocks: bool,
    /// `_dontConsumeWhenUndeadable`.
    spares: bool,
}

pub(in crate::parts) fn consume(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (blocks, spares) = (
        node.bool("_blockThisHpSet"),
        node.bool("_dontConsumeWhenUndeadable"),
    );
    Ok(Box::new(ConsumeTrySetHpZeroModifier {
        blocks: blocks?,
        spares: spares?,
    }))
}

impl ActionNode for ConsumeTrySetHpZeroModifier {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let owner = battle.action_target(snapshot, ActionTargetType::BuffOwner);
        let undeadable = owner.is_some_and(|id| battle.unit(id).has(Flag::Undeadable));
        let attempt = &mut snapshot.modifier;
        if attempt.target_type() != TargetType::TrySetHpZero
            || attempt.is_cancelled()
            || self.spares && undeadable
        {
            return false;
        }
        attempt.real_delta = if self.blocks {
            Fp::from(0)
        } else {
            attempt.final_delta()
        };
        attempt.cancel(CancelReason::None)
    }
}

/// IsConsumerOfTrySetHpZeroModifier 32796BC.
#[derive(Debug)]
struct IsConsumer;

pub(in crate::parts) fn is_consumer(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(IsConsumer))
}

impl ActionNode for IsConsumer {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        snapshot.buff.is_some() && snapshot.main_buff == snapshot.buff
    }
}

/// HealToken 3260C24; PreprocessForProjectile 3261310 does nothing.
#[derive(Debug)]
struct HealToken {
    source: ActionTargetType,
    forced: bool,
    ratio: bool,
    modes: Option<Vec<i32>>,
    effect: Option<Arc<crate::parts::effect::Index>>,
}

pub(in crate::parts) fn heal_token(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let modes = if n.bool("_filterTokenMode")? {
        Some(every(n.get("_tokenModes")?.indexed()?.map(|m| m.int()))?)
    } else {
        n.ignore(Unused::Native, &["_tokenModes"]);
        None
    };
    let effect = if n.bool("_createEffect")? {
        let key = site.board.text("effect").unwrap_or_default();
        Some(super::damage::effect_index(
            n,
            site,
            key,
            "blackboard[effect]",
        )?)
    } else {
        None
    };
    Ok(Box::new(HealToken {
        source: target(n, "_sourceTarget")?,
        forced: n.bool("_ignoreHealFree")?,
        ratio: n.bool("_healByRatio")?,
        modes,
        effect,
    }))
}

impl ActionNode for HealToken {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        OptionsData::HEAL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.operator(s, self.source) else {
            return false;
        };
        let scale = b.fp(board, "heal_scale", 1.);
        let ratio = b.fp(board, "hp_ratio", 1.);
        let effect = self.effect.as_ref().map(|index| {
            (
                index,
                b.board(board).text("effect").unwrap_or_default().to_owned(),
            )
        });
        let tokens: Vec<_> = b.token_or_host(source).take(128).collect();
        // 3260F50–70 guards the entire list, not just the current modifier's target.
        if s.modifier
            .target
            .and_then(|p| p.lock(b))
            .is_some_and(|id| tokens.contains(&id))
        {
            return false;
        }
        let mut applied = false;
        for id in tokens {
            if self
                .modes
                .as_ref()
                .is_some_and(|modes| !modes.contains(&(b.unit(id).mode as i32)))
            {
                continue;
            }
            let amount = if self.ratio {
                b.unit(id).max_hp() * ratio
            } else {
                b.unit(source).atk() * scale
            };
            let mut heal = Modifier::heal(
                amount,
                Some(ObjectPtr::new(b, source)),
                ObjectPtr::new(b, id),
            );
            applied |= b.apply_modifier(id, &mut heal, self.forced);
            if let Some((index, key)) = &effect {
                super::damage::create_effect(index, b, key, Some(source), id);
            }
        }
        applied
    }
}

/// HealViaMaxHpRatio 3260210.
#[derive(Debug)]
struct HealViaMaxHpRatio {
    target: ActionTargetType,
    /// `_getMaxHpFromTarget`: the share is one of the maximum of the source of the list (3260338).
    of_source: bool,
    /// `_skipModifierEvent`.
    silent: bool,
    /// `_ignoreHealFree`.
    forced: bool,
}

pub(in crate::parts) fn heal(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_healTarget");
    let (of_source, silent) = (
        node.bool("_getMaxHpFromTarget"),
        node.bool("_skipModifierEvent"),
    );
    let forced = node.bool("_ignoreHealFree");
    Ok(Box::new(HealViaMaxHpRatio {
        target: target?,
        of_source: of_source?,
        silent: silent?,
        forced: forced?,
    }))
}

impl ActionNode for HealViaMaxHpRatio {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let of = if self.of_source {
            snapshot.source
        } else {
            Some(target)
        };
        let Some(of) = of else {
            return false;
        };
        let amount = battle.fp(board, "hp_ratio", 0.) * battle.unit(of).max_hp();
        let source = snapshot.source.map(|id| ObjectPtr::new(battle, id));
        let mut heal = Modifier::heal(amount, source, ObjectPtr::new(battle, target));
        if self.silent {
            heal.flags |= Modifier::SKIP_MODIFIER_EVENT;
        }
        battle.apply_modifier(target, &mut heal, self.forced)
    }
}

/// CheckModifierContainsKey 3279518.
#[derive(Debug)]
struct CheckModifierContainsKey(String);

pub(in crate::parts) fn check_key(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = node.get("_customKey")?.string()?.to_owned();
    Ok(Box::new(CheckModifierContainsKey(key)))
}

impl ActionNode for CheckModifierContainsKey {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        snapshot.modifier.has_key(&self.0)
    }
}

/// Gives a modifier the key of its node, then that of the board (BattleUtil.AddCustomKeyFromBlackboard
/// 2BF900C).
pub(super) fn add_keys(
    modifier: &mut Modifier,
    own: Option<&str>,
    battle: &BattleController,
    board: Option<&BoardRef>,
) {
    let written = battle.board(board).text("modifier_custom_key");
    let keys = own.into_iter().chain(written);
    keys.filter(|key| !key.is_empty())
        .for_each(|key| modifier.add_key(key));
}

/// SpType (cs 1043748).
const SP_TYPES: [(&str, i32); 6] = [
    ("NONE", 0),
    ("INCREASE_WITH_TIME", 1),
    ("INCREASE_WHEN_ATTACK", 2),
    ("INCREASE_WHEN_TAKEN_DAMAGE", 4),
    ("ATTACK_OR_DAMAGE", 6),
    ("ALL", 7),
];

/// What a [`ModifySp`] changes the SP by, in the order in which it asks (31D6898-AF8).
#[derive(Clone, Copy, Debug)]
enum SpAmount {
    /// `_modifyByRatio`: `_modifyRatio` of the maximum.
    OfMax(f32),
    /// `_modifyByRatioBasedOnCurSP`: a share of what there is.
    OfCurrent,
    /// `_modifyBySpCost`: the cost of the skill, whatever the board has.
    Cost,
    /// `_modifyValue`.
    Fixed(i32),
}

/// ModifySp 31D6738.
#[derive(Debug)]
struct ModifySp {
    target: ActionTargetType,
    amount: SpAmount,
    /// `_spString`: the entry that comes before the amount of the node.
    key: Option<String>,
    /// `_spMask`, which a unit has to meet unless `_dontCheckSpType`.
    kinds: Option<i32>,
    /// `_isMinis`.
    minus: bool,
    /// `_forceFlag`, unless the board has another.
    force: bool,
    /// `_dontShowSpUI`.
    hidden: bool,
    /// `_customModifierKey`.
    custom: Option<String>,
}

pub(in crate::parts) fn modify_sp(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let (of_max, of_current, cost) = (
        node.bool("_modifyByRatio"),
        node.bool("_modifyByRatioBasedOnCurSP"),
        node.bool("_modifyBySpCost"),
    );
    let (ratio, fixed) = (node.float("_modifyRatio"), node.int("_modifyValue"));
    let any = node.bool("_dontCheckSpType");
    let rule = Data("require a member of SpType");
    let kinds = one_of(node, "_spMask", &SP_TYPES, rule);
    let (key, custom) = (
        optional_key(node, "_spString"),
        optional_key(node, "_customModifierKey"),
    );
    let (minus, force) = (node.bool("_isMinis"), node.bool("_forceFlag"));
    let hidden = node.bool("_dontShowSpUI");
    let (of_max, of_current, cost) = (of_max?, of_current?, cost?);
    let (ratio, fixed) = (ratio?, fixed?);
    let kinds = kinds?;
    Ok(Box::new(ModifySp {
        target: target?,
        amount: match () {
            () if of_max => SpAmount::OfMax(ratio),
            () if of_current => SpAmount::OfCurrent,
            () if cost => SpAmount::Cost,
            () => SpAmount::Fixed(fixed),
        },
        key: key?,
        kinds: (!any?).then_some(kinds),
        minus: minus?,
        force: force?,
        hidden: hidden?,
        custom: custom?,
    }))
}

impl ActionNode for ModifySp {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let sp = &battle.unit(id).sp;
        if self.kinds.is_some_and(|kinds| kinds & sp.kinds == 0) {
            return false;
        }
        let entries = battle.board(board);
        let share = |whole: Fp, absent| {
            let written = self.key.as_ref().and_then(|key| entries.number(key));
            (whole * Fp::from_float(written.unwrap_or(absent)))
                .round()
                .as_int()
        };
        let amount = match self.amount {
            SpAmount::OfMax(ratio) => share(Fp::from(sp.max), ratio),
            SpAmount::OfCurrent => share(sp.value(), 0.),
            SpAmount::Cost => sp.cost,
            SpAmount::Fixed(fixed) => {
                let written = self.key.as_ref().and_then(|key| entries.int(key));
                written.unwrap_or(fixed)
            }
        };
        let force = entries.truth("force_flag").unwrap_or(self.force);
        let change = Fp::from(if self.minus { -amount } else { amount });
        let source = snapshot.source.map(|id| ObjectPtr::new(battle, id));
        let mut modifier = Modifier::sp(change, source, ObjectPtr::new(battle, id));
        if self.hidden {
            modifier.flags |= Modifier::FORCE_NOT_TO_DISPLAY_SP;
        }
        add_keys(&mut modifier, self.custom.as_deref(), battle, board);
        battle.apply_modifier(id, &mut modifier, force)
    }
}

/// Area searches used by AOEDamage (322E9F8) and CreateBuffInRange (31B5F50).
#[derive(Debug)]
pub(super) enum Area {
    Global,
    /// The board's `range_radius` or this one, by where they stand, through the dynamic trees if so.
    Radius(f32, bool),
    /// On the tiles of the board's `range_id` or this one, which turns with the target (322EDBC).
    Range(Option<String>),
}

/// AOEDamage 322E594: a hit and buffs for everyone in an area.
#[derive(Debug)]
enum Search {
    Area(Area),
    /// `_abilityName`: the selector of the first such ability of the source, around the target.
    Ability(Option<String>),
}
#[derive(Debug)]
struct AoeDamage {
    /// `_useAbilitySourceSide`: the sides are seen from the source of the snapshot.
    ability_side: bool,
    source: ActionTargetType,
    target: ActionTargetType,
    damage: DamageType,
    attack: u8,
    way: u8,
    damage_key: Option<String>,
    /// `_isNoSourceDamage`.
    nameless: bool,
    options: Arc<OptionsData>,
    area: Search,
    /// `_excludeTarget` and `_checkTargetAlive`.
    others: bool,
    alive: bool,
    /// `_maxTargetCountKey` with `_filterType`.
    most: Option<(String, &'static Sort)>,
    buffs: Vec<Arc<BuffData>>,
    /// `_damageScale`.
    key: Option<String>,
    /// `_modifierKey`.
    custom: Option<String>,
}

#[derive(Debug)]
struct FilterShield {
    who: ActionTargetType,
    source: Option<(ActionTargetType, bool, bool)>,
    compare: [bool; 3],
    key: String,
    value: f32,
}
pub(in crate::parts) fn shield(
    v: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = if v.bool("_enableFilterSource")? {
        Some((
            target(v, "_filterSource")?,
            v.bool("_filterHostOrToken")?,
            v.bool("_passIfNoSource")?,
        ))
    } else {
        v.ignore(
            Unused::Native,
            &["_filterSource", "_filterHostOrToken", "_passIfNoSource"],
        );
        None
    };
    Ok(Box::new(FilterShield {
        who: target(v, "_targetType")?,
        source,
        compare: one_of(
            v,
            "_condType",
            &super::query::COMPARE,
            Data("require a CompareType"),
        )?,
        key: v.string("_shieldKey")?.into(),
        value: v.float("_shieldValue")?,
    }))
}
impl ActionNode for FilterShield {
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
        let Some(id) = b.action_target(s, self.who) else {
            return false;
        };
        let mut source = None;
        if let Some((from, linked, pass)) = self.source {
            source = b.action_target(s, from);
            if linked {
                source = source.filter(|&x| b.is_character(x)).and_then(|x| {
                    let uid = b.character_data(x).linked;
                    if uid == 0 {
                        None
                    } else {
                        b.first_character(uid)
                    }
                });
            }
            if source.is_none() {
                return pass;
            }
        }
        let buffs = &b.unit(id).buffs;
        let mut sum = Fp::default();
        for uid in buffs.listed().filter(|&uid| buffs.acts(uid)) {
            if buffs.state(uid).is_some_and(|f| f.shield_mask.is_some())
                && source.is_none_or(|x| buffs.source(uid).and_then(|p| p.lock(b)) == Some(x))
            {
                sum = sum + b.fp(buffs.board(uid), DYNAMIC, 0.);
            }
        }
        let limit = b.fp(board, &self.key, self.value);
        self.compare[if sum.near(limit) {
            1
        } else if sum < limit {
            0
        } else {
            2
        }]
    }
}

#[derive(Debug)]
struct CachedDamage {
    key: String,
    kind: DamageType,
    way: u8,
    attack: u8,
    counted: Option<Counted>,
}
#[derive(Debug)]
struct Counted {
    count: String,
    max: String,
    display: bool,
}

pub(in crate::parts) fn counted_damage(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let counted = Counted {
        count: v.string("_buffCnt")?.into(),
        max: v.string("_buffMaxCnt")?.into(),
        display: v.bool("_forceDisplayDamageNum")?,
    };
    cached(v, Some(counted))
}

pub(in crate::parts) fn cached_damage(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    cached(v, None)
}

fn cached(v: &mut Object<'_>, counted: Option<Counted>) -> Node {
    v.ignore(Unused::Native, &["_useDynamicAttackType", "_modifierKey"]);
    let (kind, attack) = damage_fields(v)?;
    Ok(Box::new(CachedDamage {
        counted,
        key: v.string("_damageScaleKey")?.into(),
        kind,
        way: way(v, "_applyWay")?,
        attack,
    }))
}
impl ActionNode for CachedDamage {
    fn purpose(&self) -> u8 {
        u8::from(self.counted.is_some())
    }
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = s.target else {
            return false;
        };
        let Some(atk) = s.buff.and_then(|f| {
            b.any_unit(f.target)?
                .buffs
                .state(f.uid)?
                .saved
                .get(crate::entity::Attribute::Atk)
        }) else {
            return false;
        };
        // 3223220: max is a display threshold, not a cap on the multiplier.
        let scale = b.fp(board, &self.key, 0.);
        let (source, scale, display) = if let Some(keys) = &self.counted {
            let count = b.fp(board, &keys.count, 0.);
            let max = b.fp(board, &keys.max, 0.);
            let display = keys.display && max != Fp::default() && count > max - Fp::EN5;
            (s.source, scale * count, display)
        } else {
            (None, scale, false)
        };
        let info = AttackInfo::new(atk.max(Fp::default()), self.kind, scale);
        let mut hit = b.damage_by_atk(source, target, info, false);
        if display {
            hit.flags |= 1 << 11; // 3223518
        }
        hit.attack_type = self.attack;
        hit.apply_way = self.way;
        b.apply_modifier(target, &mut hit, false)
    }
}

pub(super) fn attack_type(node: &mut Object<'_>, name: &str) -> Result<u8> {
    one_of(
        node,
        name,
        &[
            ("NONE", 0),
            ("NORMAL", NORMAL),
            ("SPLASH", SPLASH),
            ("BUFF", BUFF_ATTACK),
            ("ADDITION", ADDITION),
        ],
        Data("require a SourceAttackType"),
    )
}

pub(super) fn damage_fields(node: &mut Object<'_>) -> Result<(DamageType, u8)> {
    let attack = attack_type(node, "_attackType")?;
    let kinds = &[
        ("PHYSICAL", DamageType::Physical),
        ("MAGICAL", DamageType::Arts),
        ("PURE", DamageType::Pure),
        ("ELEMENT", DamageType::Element),
    ];
    let rule = Data("require PHYSICAL, MAGICAL, PURE or ELEMENT");
    Ok((one_of(node, "_damageType", kinds, rule)?, attack))
}

pub(in crate::parts) fn aoe_damage(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (damage, attack) = damage_fields(node)?;
    let way = way(node, "_sourceApplyWay")?;
    let damage_key = if node.bool("_useDamageFromBB")? {
        Some(node.get("_damageKey")?.string()?.to_owned())
    } else {
        node.ignore(Unused::Native, &["_damageKey"]);
        None
    };
    // 322EB94, 322EC4C.
    let area = if node.bool("_useRadius")? {
        let others = ["_rangeId", "_useAbilitySelector", "_abilityName"];
        node.ignore(Unused::Native, &others);
        let radius = node.get("_radius")?.float()?;
        Search::Area(Area::Radius(radius, node.bool("_useDynamicTreeForRadius")?))
    } else {
        node.ignore(Unused::Native, &["_radius", "_useDynamicTreeForRadius"]);
        if node.bool("_useAbilitySelector")? {
            node.ignore(Unused::Native, &["_rangeId"]);
            Search::Ability(optional_key(node, "_abilityName")?)
        } else {
            node.ignore(Unused::Native, &["_abilityName"]);
            Search::Area(Area::Range(optional_key(node, "_rangeId")?))
        }
    };
    let most = optional_key(node, "_maxTargetCountKey")?;
    let most = if let Some(key) = most {
        let known = &[("ALL", 0), ("HATRED_DES", 4), ("RANDOM", 14)];
        let rule = Abilities("require another FilterType");
        let sort = one_of(node, "_filterType", known, rule)?;
        Some((key, crate::parts::sorts(sort).expect("it is in the table")))
    } else {
        node.ignore(Unused::Native, &["_filterType"]);
        None
    };
    let buffs = node.get("_buffs")?;
    let buffs = if buffs.value.is_null() {
        Vec::new()
    } else {
        let found = ActionTargetType::ModifierTarget;
        every(
            buffs
                .indexed()?
                .map(|own| new_buff(node, own.object()?, found, site)),
        )?
    };
    let effects = &[
        "_createEffect",
        "_hitEffectKey",
        "_hitEffectUseSourceFaceTo",
    ];
    node.ignore(Unused::Battle, effects);
    let options = options(node);
    let key = optional_key(node, "_damageScale");
    let custom = optional_key(node, "_modifierKey");
    Ok(Box::new(AoeDamage {
        ability_side: node.bool("_useAbilitySourceSide")?,
        source: target(node, "_sourceType")?,
        target: target(node, "_targetType")?,
        damage,
        attack,
        way,
        damage_key,
        nameless: node.bool("_isNoSourceDamage")?,
        options: options?,
        area,
        others: node.bool("_excludeTarget")?,
        alive: node.bool("_checkTargetAlive")?,
        most,
        buffs,
        key: key?,
        custom: custom?,
    }))
}

impl Area {
    pub(super) fn find(
        &self,
        battle: &BattleController,
        board: Option<&BoardRef>,
        around: InstanceId,
        options: &TargetOptions,
    ) -> Option<Vec<InstanceId>> {
        let board = battle.board(board);
        Some(match self {
            // FindTargetsFromAllUnits_DISPOSE 2AAC154, in side and then table order.
            Area::Global => options
                .sides()
                .flat_map(|side| battle.tables().of_side(side))
                .copied()
                .filter(|&id| options.verify_any_side(battle, id))
                .collect(),
            &Area::Radius(radius, tree) => {
                let radius = board.number("range_radius").unwrap_or(radius);
                battle.find_in_circle(battle.root_position(around), radius, tree, options)
            }
            Area::Range(own) => {
                let range = board
                    .text("range_id")
                    .or(own.as_deref())
                    .filter(|id| !id.is_empty())?;
                let (at, direction) = (battle.grid(around), battle.unit(around).direction);
                battle.find_on_tiles(range, at, direction, options)
            }
        })
    }
}

impl AoeDamage {
    /// _GetModifier 322F464.
    fn hit(
        &self,
        battle: &mut BattleController,
        board: Option<&BoardRef>,
        source: Option<InstanceId>,
        target: InstanceId,
        scale: Fp,
    ) -> Modifier {
        let given = self
            .damage_key
            .as_ref()
            .map(|key| battle.fp(board, key, 0.));
        let atk = given.unwrap_or_else(|| {
            let source = source.expect("a hit by the attack has a source");
            battle.unit(source).atk()
        });
        let info = |scale| AttackInfo::new(atk, self.damage, scale);
        let source = source.filter(|_| !self.nameless);
        let hears = given.is_none() && !self.nameless;
        let mut hit = battle.damage_by_atk(source, target, info(scale), hears);
        if hears {
            // 2BF87F8: once more without the scale.
            let mut bare = info(Fp::from(1));
            battle.raise_attack(BuffEvent::BeingCalculateDamage, target, target, &mut bare);
        }
        hit.attack_type = self.attack;
        hit.apply_way = self.way;
        hit
    }
}

impl ActionNode for AoeDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let source = battle.action_target(snapshot, self.source);
        let sees = if self.ability_side {
            snapshot.source
        } else {
            source
        };
        let Some(sees) = sees else {
            return false;
        };
        // Without one it is done (322E868).
        let Some(around) = battle.action_target(snapshot, self.target) else {
            return true;
        };
        let found = match &self.area {
            Search::Area(area) => {
                let options = TargetOptions::bind(Arc::clone(&self.options), battle, sees);
                area.find(battle, board, around, &options)
            }
            Search::Ability(name) => {
                let selector = name.as_ref().zip(source).and_then(|(name, id)| {
                    let ability = battle.named_ability(id, name)?;
                    battle.ability_selector(&ability)
                });
                // 322ED04 → 322E754.
                let Some(selector) = selector else {
                    return false;
                };
                let [x, y, _] = battle.root_position(around);
                battle.find_targets_at(&selector, (x, y), None)
            }
        };
        let mut found = found.unwrap_or_default();
        // 322F5CC and 2BF8654 read the attack of the source, which throws without one.
        if source.is_none() && self.damage_key.is_none() && !found.is_empty() {
            return false;
        }
        let scale = self.key.as_ref();
        let scale = scale.map_or(Fp::from(1), |key| battle.fp(board, key, 1.));
        if let Some((key, sort)) = &self.most {
            let most = battle.board(board).int(key).unwrap_or(i32::MAX).max(0);
            let by = battle.reference(source.unwrap_or(sees));
            battle.rank(&mut found, sort, &by, most as usize);
        }
        let ability = snapshot.buff.and_then(|buff| battle.buff_ability(buff));
        for target in found {
            if self.others && target == around || self.alive && !battle.alive(target) {
                continue;
            }
            for data in &self.buffs {
                let given = AbilityBuff {
                    data: Arc::clone(data),
                    board: battle.board(board).clone().into(),
                };
                battle.new_buff(target, source, &given, ability.as_ref());
            }
            let mut hit = self.hit(battle, board, source, target, scale);
            // 322F34C, then 322F360.
            add_keys(&mut hit, self.custom.as_deref(), battle, board);
            battle.apply_modifier(target, &mut hit, false);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Blackboard, By, edited_neighbours};
    use crate::entity::{Attribute, Operation};
    use crate::parts::{
        NODES,
        buff::BuffTable,
        node::{Subject, Templates, User},
    };
    use crate::read::{Field, Log, Table};
    use crate::stage::prefab::shipped::LEVEL_INPUTS;
    use std::{collections::BTreeMap, path::Path};

    fn talent_buff(
        character: &str,
        key: &str,
        event: BuffEvent,
        invalid: &str,
    ) -> (BattleController, InstanceId, InstanceId) {
        let root = Path::new("data/gamedata");
        let file = Path::new("data/gamedata/battle/buff_template_data.json");
        let chars = Path::new("data/gamedata/excel/character_table.json");
        let (data, board, mut template) = Log::load(|log| {
            let row = Table::new(chars.into()).get(log, character)?.unwrap();
            let field = &row["talents"][0]["candidates"][0]["blackboard"];
            let board = Blackboard::read(&Field::root(log, chars, field))?;
            let user = User {
                log,
                file,
                path: key,
            };
            let data = BuffTable::new(root).entry(user, key, &Blackboard::default(), |_, _| {})?;
            let raw = Table::new(file.into())
                .get(log, data.template.as_ref().unwrap())?
                .unwrap();
            Ok((data, board, raw))
        })
        .unwrap();
        let name = data.template.as_deref().unwrap();
        let read = |raw| {
            Log::load(|log| {
                let buffs = BuffTable::new(root);
                let breaks = BTreeMap::new();
                let raw = BTreeMap::from([(name.to_owned(), raw)]);
                let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
                t.read(
                    &[(name, Subject { own: true })],
                    &data.join(&board),
                    User {
                        log,
                        file,
                        path: key,
                    },
                )?;
                Ok(t.read)
            })
        };
        let loaded = read(template.clone()).unwrap();
        template["eventToActions"][event.row().name][0][invalid] = "UNKNOWN".into();
        let why = read(template).err().unwrap().to_string();
        assert!(
            why.contains(invalid) && why.contains("buff_template_data.json"),
            "{why}"
        );
        let (mut b, source, target) = edited_neighbours(|run| run.templates.extend(loaded));
        b.new_buff(
            target,
            Some(source),
            &AbilityBuff {
                data,
                board: board.into(),
            },
            None,
        )
        .unwrap();
        (b, source, target)
    }

    #[test]
    fn frston_resistance_adds_the_signed_value_after_filtering() {
        let key = "damage_reduce_physical[limit]";
        let (mut b, from, to) = talent_buff(
            "char_4093_frston",
            key,
            BuffEvent::TakeDamage,
            "_damageMask",
        );
        for (kind, amount, flags, expected) in [
            (DamageType::Physical, 100, 0, 50),
            (DamageType::Arts, 100, 0, 100),
            (DamageType::Physical, 30, 0, 0),
            (
                DamageType::Physical,
                100,
                Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER,
                100,
            ),
        ] {
            let value = Fp::from(amount);
            let mut hit = Modifier::damage(
                value,
                &AttackInfo::new(value, kind, Fp::from(1)),
                Some(ObjectPtr::new(&b, from)),
                ObjectPtr::new(&b, to),
            );
            hit.flags = flags;
            b.raise_modifier(BuffEvent::TakeDamage, to, &mut hit);
            assert_eq!(hit.value(), Fp::from(expected));
        }
    }

    #[test]
    fn helage_ratio_replaces_all_terms_and_resamples_the_source() {
        let key = "limit_bonus[attack_speed]";
        let (mut b, from, to) = talent_buff(
            "char_188_helage",
            key,
            BuffEvent::BuffTrigger,
            "_attributeType",
        );
        let attr = Attribute::AttackSpeed;
        let base = b.unit(to).get(attr);
        let buff = b.enabled_buffs(to, key, By::Anyone).next().unwrap();
        b.update_terms(buff, attr, |terms| {
            *terms.of(Operation::Multiplier) = Fp::from(1)
        });
        let full = b.unit(from).max_hp();
        for (quarter, bonus) in [(3, 25), (2, 50), (1, 50), (4, 0), (3, 25)] {
            b.unit_mut(from).hp = full * Fp::from(quarter) / Fp::from(4);
            assert!(b.trigger_buffs(to, &[key.into()], None, (false, true)));
            assert_eq!(b.unit(to).get(attr), base + Fp::from(bonus));
        }
        assert!(b.remove_buff_by_key(to, key));
        assert_eq!(b.unit(to).get(attr), base);
    }
}
