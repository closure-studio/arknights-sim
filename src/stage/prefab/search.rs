use super::combat::{Class, Problem, awakes};
use super::*;
use crate::entity::{Order, Rules, TargetSide};
use crate::math::EPS;

const ADVANCED: &str = "Torappu.Battle.AdvancedSelector";
const BLOCKED_OR_ADVANCED: &str = "Torappu.Battle.BlockedOrAdvancedSelector";
const SECONDARY_FILTER: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";

/// The trigger and the rules of its selector. Not checked are the fields that native reads only
/// under one that must be zero here: `_abnormalFlag` and `_abnormalCombo` (2B256B8),
/// `_professionMask`, `_excludeAbnormalFlag` (2B25754) and `_unitTypeMask` (2B25610), and with
/// `_secondaryFilter` 0 also `_filterTag`, `_buffKey` and `_buffKeyPairs` (2B19BE4).
/// Native lets any ability have any side and order; here a heal needs those of a heal and an
/// attack those of an attack.
pub(super) fn search(
    h: &Hierarchy<'_>,
    mode: &UnitMode,
    character: bool,
    class: Class,
) -> std::result::Result<(i64, Rules), Problem> {
    let trigger = mode
        .trigger
        .as_ref()
        .filter(|t| t.class == "Torappu.Battle.SelectorTrigger")
        .ok_or(("class", "require SelectorTrigger"))?;
    let component = |id: i64| &h.components[&h.ids[&id]];
    // It searches on below the object of a mode that is off, once it has awoken.
    awakes(h, component(trigger.path_id).owner)?;
    component(trigger.path_id).data.flags(&[
        ("_keepTarget", 0),
        ("_minTargetNum", 1),
        ("_overrideSearchTargetTick", -1),
    ])?;
    let classes = [ADVANCED, BLOCKED_OR_ADVANCED, SECONDARY_FILTER];
    let selector = trigger.selector.as_ref();
    let selector = selector.filter(|s| classes.contains(&&*s.class)).ok_or((
        "selector",
        "require AdvancedSelector, BlockedOrAdvancedSelector or SecondaryFilterAdvancedSelector",
    ))?;
    let selector = component(selector.path_id);
    let d = &selector.data;
    let (side, target_side, order, post_filter) = match class {
        Class::RangedHeal => (TargetSide::Same, 1, Order::LowestHpRatio, 3),
        Class::MeleeAttack | Class::RangedAttack | Class::EmptyAnimatedAbility => {
            (TargetSide::Opposite, 2, Order::Hatred, 4)
        }
    };
    d.flags(&[
        ("_targetSide", target_side),
        ("_targetCategory", 1),
        ("_postFilter", post_filter),
        ("_limitTargetNum", 1),
        ("_maxNum", 1),
        ("_ignoreTargetFree", 0),
        ("_onlyIgnoreSomeOfTargetFreeCase", 0),
        ("_ignoreMotionMode", 0),
        ("_ignoreHitRange", 0),
        ("_forceIgnoreCamouflage", 0),
        ("_sortByTauntAtLast", 0),
        ("_ignoreAllyTargetFree", 0),
        ("_ignoreHealFree", 0),
        ("_needProfessionMask", 0),
        ("_excludeSomeAbnormalFlags", 0),
        ("_checkUnitType", 0),
        ("_excludeOwner", 0),
        ("_abilityInputTargetAsSortSource", 0),
    ])?;
    let motion = d.value("_targetMotion");
    if !motion.is_some_and(|m| *m == 1 || *m == 3) {
        return Err(("_targetMotion", "require ground (1) or all (3)"));
    }
    // The board that may hold another number under this key is empty (2AB6D24).
    d.text("_maxTargetKey", "max_target", "require max_target")?;
    d.text("_maxTargetExtraKey", "", "require an empty string")?;
    let hooked = d.value("_targetOptionHookedKeys").and_then(Value::as_array);
    if !hooked.is_some_and(Vec::is_empty) {
        return Err(("_targetOptionHookedKeys", "require an empty list"));
    }
    let blocked_first = selector.name == BLOCKED_OR_ADVANCED;
    if blocked_first {
        d.flags(&[
            ("_limitedMaxTargetNumToBlockedCnt", 0),
            ("_allowZeroBlockCntLimit", 0),
        ])?;
    }
    let air_first = selector.name == SECONDARY_FILTER;
    if air_first {
        d.flags(&[
            ("_secondaryFilter", 0),
            ("_withoutThisBuff", 0),
            ("_filterBuffSource", 0),
        ])?;
        let tile = "_excludeEnemyInRootTileAtFirst";
        d.text(tile, "", "require an empty string")?;
    }
    range(h, selector.owner, character)?;
    let rules = Rules {
        blocked_first,
        side,
        ground_only: motion.is_some_and(|m| *m == 1),
        air_first,
        order,
    };
    Ok((trigger.path_id, rules))
}

/// The range that a selector binds on its own GameObject (RangeSelector.Awake 2B18FF4) must be the
/// one whose size comes from the tables: an operator's from `rangeId`, an enemy's from
/// `rangeRadius`. The search takes that size as it is, so nothing else may shape it.
fn range(h: &Hierarchy<'_>, owner: usize, character: bool) -> std::result::Result<(), Problem> {
    let (class, rule) = if character {
        let rule = "require AutoLoadBoxRange and no other range";
        ("Torappu.Battle.AutoLoadBoxRange", rule)
    } else {
        let rule = "require CircleRange and no other range";
        ("Torappu.Battle.CircleRange", rule)
    };
    let components = || h.components.values();
    let mut ranges = components().filter(|c| c.owner == owner && modes::is_range(c.name));
    let d = match (ranges.next(), ranges.next()) {
        (Some(c), None) if c.name == class => &c.data,
        _ => return Err(("range", rule)),
    };
    d.flags(&[("_useBlackboardRangeId", 0), ("_extendable", 0)])?;
    // The colliders are measured in world space (2A99C1C-CAC, 2A9AB60-ABB0).
    if h.chain(owner)
        .any(|n| h.nodes[n].scale != [1f32.to_bits(); 3])
    {
        let rule = "require scale 1 on the object of the range and on those above it";
        return Err(("m_LocalScale", rule));
    }
    // PhysicsRange.FetchColliders 2AB1124 takes those on the object and below it.
    let below =
        |c: &&Component<'_>| c.name.ends_with("Collider2D") && h.chain(c.owner).any(|n| n == owner);
    let mut colliders = components().filter(below);
    if character {
        if colliders.next().is_some() {
            let rule = "require none on or below AutoLoadBoxRange, which adds its own boxes";
            return Err(("Collider2D", rule));
        }
        let turned = |n: usize| {
            let [x, y, z, _] = h.nodes[n].rotation.map(f32::from_bits);
            [x, y, z].iter().any(|v| v.abs() > EPS)
        };
        if h.chain(owner).any(turned) {
            let rule = "require no rotation of the object of the range and of those above it";
            return Err(("m_LocalRotation", rule));
        }
        return Ok(());
    }
    let radius = match (colliders.next(), colliders.next()) {
        (Some(c), None) if c.owner == owner => match c.kind {
            Kind::CircleCollider2D { radius, .. } => Some(radius),
            _ => None,
        },
        _ => None,
    };
    let rule = "require one on the object of the range and no other collider on or below it";
    let radius = radius.ok_or(("CircleCollider2D", rule))?;
    // The flag makes `rangeRadius` a factor of the collider's radius (2A9BBAC-C10).
    let factor = d.flags(&[("_scaleble", 1)]).is_ok() && radius == 1f32.to_bits();
    if !factor && d.flags(&[("_scaleble", 0)]).is_err() {
        return Err(("_scaleble", "require 0, or 1 with a collider radius of 1"));
    }
    Ok(())
}
