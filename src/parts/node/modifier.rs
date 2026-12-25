//! Nodes that change a hit or a heal, or make one.
use super::flow::target_options;
use super::{Site, admit, key, require, wants};
use crate::engine::{BlackboardValue, Fp};
use crate::entity::{
    Base, BuffEvent, Content, DamageType, Limit, Node, Order, Rules, Selector, TargetSide,
};
use crate::parts::target::tiles;
use crate::read::Rule::{Data, Nodes};
use crate::read::{Object, Result, Unused};
use std::sync::Arc;

/// Evade 31D8BF4.
pub(in crate::parts) fn evade(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let admitted = site.event == BuffEvent::TakeDamage;
    admit(node, admitted, "require ON_TAKE_DAMAGE");
    require(node, wants! { "_applyWayFilter": "\"ALL\"" });
    let mask = node.get("_damageMask")?;
    let probability = site.entry(node, "prob", 0.);
    let (physical, arts) = match mask.string()? {
        "PHYSICAL" => (true, false),
        "MAGICAL" => (false, true),
        "PHYSICAL_AND_MAGICAL" => (true, true),
        _ => {
            let rule = "require PHYSICAL, MAGICAL or PHYSICAL_AND_MAGICAL";
            return Err(mask.reject(Nodes(rule)));
        }
    };
    Ok(Node::Evade {
        physical,
        arts,
        probability: probability?,
    })
}

/// AtkScaleUp 32285D8.
pub(in crate::parts) fn atk_scale_up(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::CalculateDamage;
    admit(node, admitted, "require ON_CALCULATE_DAMAGE");
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterProjectileKey": "\"\"",
        "_cancelIfAtkScaleZero": "false",
        "_overwriteAtkScale": "false",
    };
    require(node, wants);
    // Only under `_filterApplyWay`.
    node.ignore(Unused::Native, &["_applyWay", "_filterNoneApplyWay"]);
    let (key, absent) = (key(node, "_atkScaleKey"), node.float("_defaultValue"));
    Ok(Node::AtkScaleUp(site.entry(node, key?, absent?)?))
}

/// DamageScale 322C0B4. A smaller scale could leave a change that native takes for none, after the
/// events that come before one.
pub(in crate::parts) fn damage_scale(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::OutputDamage;
    admit(node, admitted, "require ON_OUTPUT_DAMAGE");
    let wants = wants! {
        "_filterDamageType": "true",
        "_damageMask": "\"ANY_ATTACK_EXCEPT_ELEMENT\"",
        "_filterApplyWay": "false",
        "_filterModifierKey": "false",
        "_isOneMinus": "false",
        "_isStackable": "false",
        "_cachedDeltaValueToBBKey": "\"\"",
        "_customKey": "\"\"",
    };
    require(node, wants);
    // Each only under its flag above.
    let unused = &["_applyWayFilter", "_modifierKey", "_isValidStackCnt"];
    node.ignore(Unused::Native, unused);
    let scale = site.entry(node, "damage_scale", 1.)?;
    if scale < Fp::from(1) {
        let rule = Nodes("require at least 1");
        return Err(node.reject("blackboard[damage_scale]", rule));
    }
    Ok(Node::DamageScale(scale))
}

/// ConsumeTrySetHpZeroModifier 3279838.
pub(in crate::parts) fn consume(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let admitted = site.event == BuffEvent::BeforeTrySetHpZero;
    admit(node, admitted, "require ON_BEFORE_TRY_SET_HP_ZERO");
    let wants = wants! {
        "_blockThisHpSet": "false",
        "_dontConsumeWhenUndeadable": "true",
    };
    require(node, wants);
    Ok(Node::ConsumeTrySetHpZeroModifier)
}

/// HealViaMaxHpRatio 3260210. Without `_skipModifierEvent` the heal would have the events of any
/// other.
pub(in crate::parts) fn heal(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let rule = "require the start of a buff that an ability or a node gives";
    admit(node, site.brought(), rule);
    let wants = wants! {
        "_healTarget": "\"BUFF_OWNER\"",
        "_getMaxHpFromTarget": "false",
        "_ignoreHealFree": "false",
        "_skipModifierEvent": "true",
    };
    require(node, wants);
    let share = site.entry(node, "hp_ratio", 0.)?;
    if share < Fp::from(0) {
        let rule = Data("require a nonnegative number");
        return Err(node.reject("blackboard[hp_ratio]", rule));
    }
    Ok(Node::HealViaMaxHpRatio(share))
}

/// AOEDamage 322E594: a hit of the operator on every enemy on the ground in the box around itself
/// (322EE34).
pub(in crate::parts) fn aoe_damage(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let rule = "require the start or the end of a buff on the operator itself";
    admit(node, site.own() && site.edge(), rule);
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
    require(node, wants);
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
    let options = target_options(node, wants! { "targetMotion": "\"WALK_ONLY\"" });
    let reach = key(node, "_rangeId").and_then(|range| {
        let rule = Data("require a range with grids");
        tiles(site.t.ranges, range).ok_or_else(|| node.reject("_rangeId", rule))
    });
    let scale = key(node, "_damageScale").and_then(|key| {
        if site.board.number(key).is_none() {
            let rule = Nodes("require the scale");
            return Err(node.reject(&format!("blackboard[{key}]"), rule));
        }
        site.entry(node, key, 0.)
    });
    // One of its keys replaces the range (322ED98), whose name is not known.
    for (key, value) in site.board.entries() {
        if let BlackboardValue::String(_) = value {
            let rule = Nodes("require only numbers");
            node.reject(&format!("blackboard[{key}]"), rule);
        }
    }
    options?;
    let selector = Selector {
        rules: Rules {
            blocked_first: false,
            side: TargetSide::Opposite,
            ground_only: true,
            first: None,
            order: Order::Oldest,
            limit: Limit::Most(128),
        },
        reach: reach?,
    };
    let content = Content {
        damage: DamageType::Arts,
        base: Base::Current,
        scale: scale?,
        buffs: Arc::new([]),
    };
    Ok(Node::AoeDamage(Box::new((selector, content))))
}
