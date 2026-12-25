//! Nodes that change a hit or a heal, or make one.
use super::flow::TargetOptions;
use super::{Site, key, one_of, optional_key, require, target, wants, written_key};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Modification, Snapshot};
use crate::engine::{BattleController, BlackboardValue, BuffEvent, BuffId, Fp};
use crate::entity::{
    Base, Cancel, Content, DamageType, Flag, Limit, Order, Rules, Selector, TargetSide,
};
use crate::parts::target::tiles;
use crate::read::Rule::{Attributes, Data, Projectiles, Targets};
use crate::read::{Object, Result, Unused};
use std::sync::Arc;

/// DamageTypeMask (cs 426162).
const MASKS: [(&str, u32); 9] = [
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
const MASK: &str = "require a member of DamageTypeMask";

/// Whether the DamageType (cs 426126) of a modifier is in `mask`.
fn within(mask: u32, damage: Option<DamageType>) -> bool {
    let bit = match damage {
        None => 0,
        Some(DamageType::Physical) => 1,
        Some(DamageType::Arts) => 2,
        Some(DamageType::Heal) => 4,
    };
    mask & (1 << bit) != 0
}

/// Evade 31D8BF4: a share of the damage of these types misses.
#[derive(Debug)]
struct Evade {
    mask: u32,
}

pub(in crate::parts) fn evade(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    // A hit does not know its applyWay.
    require(node, Targets, wants! { "_applyWayFilter": "\"ALL\"" });
    Ok(Box::new(Evade { mask: mask? }))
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
        // One of the DamageType NONE is no damage (31D8F8C).
        let Modification::Hp(mut hit) = snapshot.modifier else {
            return false;
        };
        // It draws nothing for a hit that is cancelled (31D8CDC) or of another type (31D8CFC).
        let heals = hit.damage == DamageType::Heal;
        if hit.is_cancelled() || heals || !within(self.mask, Some(hit.damage)) {
            return false;
        }
        let share = battle.fp(board, "prob", 0.);
        if !battle.dice(share.as_float(), "evade") {
            return false;
        }
        hit.cancelled = Some(Cancel::Miss);
        // 31D8EAC.
        if let Some(target) = snapshot.target {
            battle.raise_hit(BuffEvent::EvadeDamage, target, &mut hit);
        }
        snapshot.modifier = Modification::Hp(hit);
        true
    }
}

/// AtkScaleUp 32285D8.
#[derive(Debug)]
struct AtkScaleUp {
    /// Without one it does nothing (3228680).
    key: Option<String>,
    absent: f32,
    /// `_cancelIfAtkScaleZero`.
    cancels: bool,
    /// `_overwriteAtkScale`.
    overwrites: bool,
}

pub(in crate::parts) fn atk_scale_up(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    require(node, Targets, wants! { "_filterApplyWay": "false" });
    require(node, Projectiles, wants! { "_filterProjectileKey": "\"\"" });
    // Only under `_filterApplyWay`.
    node.ignore(Unused::Native, &["_applyWay", "_filterNoneApplyWay"]);
    let (key, absent) = (
        optional_key(node, "_atkScaleKey"),
        node.float("_defaultValue"),
    );
    let (cancels, overwrites) = (
        node.bool("_cancelIfAtkScaleZero"),
        node.bool("_overwriteAtkScale"),
    );
    Ok(Box::new(AtkScaleUp {
        key: key?,
        absent: absent?,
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

/// DamageScale 322C0B4.
#[derive(Debug)]
struct DamageScale {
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
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    let mask = match node.bool("_filterDamageType")? {
        true => Some(mask?),
        false => None,
    };
    // A hit knows neither its applyWay nor a key.
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterModifierKey": "false",
    };
    require(node, Targets, wants);
    // Each only under its flag above.
    node.ignore(Unused::Native, &["_applyWayFilter", "_modifierKey"]);
    let stacks = node.bool("_isStackable");
    let valid = node.bool("_isValidStackCnt");
    let one_minus = node.bool("_isOneMinus");
    let (key, cached) = (
        optional_key(node, "_customKey"),
        written_key(node, "_cachedDeltaValueToBBKey"),
    );
    Ok(Box::new(DamageScale {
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
        let damage = hit.damage();
        // 322C1DC-1FC: one that is cancelled goes on if it is no damage (29CF1B4).
        let damages = matches!(damage, Some(DamageType::Physical | DamageType::Arts));
        let gone = hit.is_cancelled() && damages;
        if gone || self.mask.is_some_and(|mask| !within(mask, damage)) {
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
        let own = if self.one_minus { ONE_MINUS } else { SCALE };
        let by = battle.fp(board, self.key.as_deref().unwrap_or(own), 1.);
        let (zero, one, count) = (Fp::from(0), Fp::from(1), Fp::from(count));
        let scale = match self.valid {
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
        let Modification::ZeroHp(attempt) = &mut snapshot.modifier else {
            return false;
        };
        if attempt.is_cancelled() || self.spares && undeadable {
            return false;
        }
        attempt.delta = if self.blocks {
            Fp::from(0)
        } else {
            attempt.change()
        };
        attempt.cancelled = true;
        true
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

/// HealViaMaxHpRatio 3260210.
#[derive(Debug)]
struct HealViaMaxHpRatio {
    target: ActionTargetType,
    /// `_getMaxHpFromTarget`: the share is one of the maximum of the source of the list (3260338).
    of_source: bool,
    /// `_skipModifierEvent`: no buff hears of it.
    silent: bool,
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
    let forced = node.get("_ignoreHealFree")?;
    let silent = silent?;
    // The flag never counts for one without events (27AA080-90).
    let rule = Attributes("require false with the events of a heal");
    forced.check(silent || !forced.bool()?, rule);
    Ok(Box::new(HealViaMaxHpRatio {
        target: target?,
        of_source: of_source?,
        silent,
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
        battle.heal(snapshot.source, target, amount, self.silent)
    }
}

/// AOEDamage 322E594: a hit of the operator on every enemy on the ground in the box around itself
/// (322EE34).
#[derive(Debug)]
struct AoeDamage {
    selector: Selector,
    /// `_damageScale`.
    key: String,
}

pub(in crate::parts) fn aoe_damage(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // The box turns with the operator that is being read (322EDAC).
    if !site.to.own {
        node.reject("$type", Targets("require a buff on the operator itself"));
    }
    let wants = wants! {
        "_useAbilitySourceSide": "true",
        "_sourceType": "\"BUFF_SOURCE\"",
        "_targetType": "\"BUFF_OWNER\"",
        "_damageType": "\"MAGICAL\"",
        "_sourceApplyWay": "\"MELEE\"",
        "_excludeTarget": "false",
        "_useRadius": "false",
        "_useAbilitySelector": "false",
        "_buffs": "[]",
        "_attackType": "\"NORMAL\"",
        "_useDamageFromBB": "false",
        "_isNoSourceDamage": "false",
        "_checkTargetAlive": "false",
        "_modifierKey": "\"\"",
        "_maxTargetCountKey": "\"\"",
        "_filterType": "\"ALL\"",
    };
    require(node, Targets, wants);
    // Each only under its flag above.
    let unused = &[
        "_abilityName",
        "_damageKey",
        "_radius",
        "_useDynamicTreeForRadius",
    ];
    node.ignore(Unused::Native, unused);
    let effects = &[
        "_createEffect",
        "_hitEffectKey",
        "_hitEffectUseSourceFaceTo",
    ];
    node.ignore(Unused::Battle, effects);
    let options = TargetOptions::read(node).and_then(|options| {
        let known = matches!(options.side, TargetSide::Opposite) && options.motion == (true, false);
        let rule = Targets("require ENEMY and WALK_ONLY");
        node.judge(|f| {
            f.check(known, "_targetOptions", rule);
            Ok(())
        })
    });
    let reach = key(node, "_rangeId").and_then(|range| {
        let rule = Data("require a range with grids");
        tiles(site.t.ranges, range).ok_or_else(|| node.reject("_rangeId", rule))
    });
    let key = key(node, "_damageScale");
    // One of its keys replaces the range (322ED98), whose name is not known.
    for (key, value) in site.board.entries() {
        if let BlackboardValue::String(_) = value {
            let rule = Targets("require only numbers");
            node.reject(&format!("blackboard[{key}]"), rule);
        }
    }
    options?;
    let rules = Rules {
        blocked_first: false,
        side: TargetSide::Opposite,
        ground_only: true,
        first: None,
        order: Order::Oldest,
        limit: Limit::Most(128),
    };
    Ok(Box::new(AoeDamage {
        selector: Selector {
            rules,
            reach: reach?,
        },
        key: key?.to_owned(),
    }))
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
        let source = battle.action_target(snapshot, ActionTargetType::BuffSource);
        let around = battle.action_target(snapshot, ActionTargetType::BuffOwner);
        let Some((source, around)) = source.zip(around) else {
            return false;
        };
        let content = Content {
            damage: DamageType::Arts,
            base: Base::Current,
            scale: battle.fp(board, &self.key, 1.),
            buffs: Arc::new([]),
        };
        for target in battle.select(around, &self.selector) {
            if battle.valid_target(target) {
                let atk = battle.unit(source).atk();
                battle.deal(Some(source), target, atk, &content);
            }
        }
        true
    }
}
