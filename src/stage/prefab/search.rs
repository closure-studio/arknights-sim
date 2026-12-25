use super::combat::{Class, awakes};
use super::*;
use crate::entity::{Limit, Order, Preference, Rules, TargetSide};
use crate::math::EPS;
use crate::read::Rule::Targets;

const ADVANCED: &str = "Torappu.Battle.AdvancedSelector";
const BLOCKED_OR_ADVANCED: &str = "Torappu.Battle.BlockedOrAdvancedSelector";
const SECONDARY_FILTER: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";

/// The trigger and the rules of its selector, which must be the `own` one of an ability that chooses
/// its targets itself: it searches again as it is cast (2693EAC), and finds the same.
pub(super) fn search(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    trigger: Option<&Trigger>,
    character: bool,
    class: Class,
    own: Option<i64>,
) -> Checked<(i64, Rules)> {
    let trigger = trigger
        .filter(|t| t.class == "Torappu.Battle.SelectorTrigger")
        .ok_or_else(|| f.reject("class", Targets("require SelectorTrigger")))?;
    let component = |id: i64| &h.components[&h.ids[&id]];
    // It searches on below the object of a mode that is off, once it has awoken.
    awakes(f, h, component(trigger.path_id).owner);
    let flags = &[
        ("_keepTarget", 0),
        ("_minTargetNum", 1),
        ("_overrideSearchTargetTick", -1),
    ];
    component(trigger.path_id).data.flags(f, Targets, flags);
    let selector = trigger.selector.as_ref().map(|s| s.path_id);
    if own.is_some() && own != selector {
        let rule = Targets("require the _selector of the ability");
        return Err(f.reject("selector", rule));
    }
    Ok((
        trigger.path_id,
        rules(f, h, selector, character, class, own.is_some())?,
    ))
}

/// The rules of the selector `path_id`. Only an ability with a selector of its own takes `many`
/// targets; another one takes the first (2694688). Not checked are the fields that native reads only
/// under one that must be zero here: `_abnormalFlag` and `_abnormalCombo` (2B256B8),
/// `_professionMask`, `_excludeAbnormalFlag` (2B25754) and `_unitTypeMask` (2B25610), and with
/// `_secondaryFilter` 0 through 2 also `_buffKey` and `_buffKeyPairs`, and `_filterTag` but for 2
/// (2B19BE4).
/// Native lets any ability have any side and order; here a heal needs those of a heal and an
/// attack those of an attack.
pub(super) fn rules(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    path_id: Option<i64>,
    character: bool,
    class: Class,
    many: bool,
) -> Checked<Rules> {
    let classes = [ADVANCED, BLOCKED_OR_ADVANCED, SECONDARY_FILTER];
    let selector = path_id.and_then(|id| h.components.get(h.ids.get(&id)?));
    let selector = selector.filter(|s| classes.contains(&s.name));
    let selector = selector.ok_or_else(|| {
        let rule = "require AdvancedSelector, BlockedOrAdvancedSelector or SecondaryFilterAdvancedSelector";
        f.reject("selector", Targets(rule))
    })?;
    awakes(f, h, selector.owner);
    let d = &selector.data;
    let (side, target_side, order) = if matches!(class, Class::RangedHeal | Class::Heal) {
        d.flags(f, Targets, &[("_postFilter", 3)]);
        (TargetSide::Same, 1, Ok(Order::LowestHpRatio))
    } else {
        let filter = d.value("_postFilter").and_then(Value::as_i64);
        let order = match filter {
            Some(0) if character => Ok(Order::Oldest),
            Some(6) if character => Ok(Order::FlyerThenHatred),
            Some(8) if character => Ok(Order::DefenceThenHatred),
            Some(27) if character => Ok(Order::MassThenHatred),
            Some(4) => Ok(Order::Hatred),
            _ => {
                let rule = "require hatred (4), or on an operator the oldest (0), flyers (6), DEF (8) or mass (27) first";
                Err(f.reject("_postFilter", Targets(rule)))
            }
        };
        (TargetSide::Opposite, 2, order)
    };
    let flags = &[
        ("_targetSide", target_side),
        ("_targetCategory", 1),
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
    ];
    d.flags(f, Targets, flags);
    let motion = d.value("_targetMotion");
    let known = motion.is_some_and(|m| *m == 1 || *m == 3);
    let rule = Targets("require ground (1) or all (3)");
    f.check(known, "_targetMotion", rule);
    // No board has another number under this key (2AB6D48-60): that of a slot is empty, and that of
    // a skill has only the entries that its attack and its buffs read.
    let rule = Targets("require max_target");
    d.text(f, "_maxTargetKey", "max_target", rule);
    let rule = Targets("require an empty string");
    d.text(f, "_maxTargetExtraKey", "", rule);
    let hooked = d.value("_targetOptionHookedKeys").and_then(Value::as_array);
    let rule = Targets("require an empty list");
    let unhooked = hooked.is_some_and(Vec::is_empty);
    f.check(unhooked, "_targetOptionHookedKeys", rule);
    let blocked_first = selector.name == BLOCKED_OR_ADVANCED;
    let limited = "_limitedMaxTargetNumToBlockedCnt";
    if blocked_first {
        d.flags(f, Targets, &[("_allowZeroBlockCntLimit", 0)]);
    }
    let limit = if !many {
        d.flags(f, Targets, &[("_limitTargetNum", 1), ("_maxNum", 1)]);
        if blocked_first {
            d.flags(f, Targets, &[(limited, 0)]);
        }
        Ok(Limit::Most(1))
    } else if blocked_first && !d.is(limited, 0) {
        // The lower of the two counts.
        d.flags(f, Targets, &[("_limitTargetNum", 0), (limited, 1)]);
        Ok(Limit::Blocks)
    } else if d.is("_limitTargetNum", 0) {
        Ok(Limit::Most(128))
    } else {
        d.flags(f, Targets, &[("_limitTargetNum", 1)]);
        let most = d.value("_maxNum").and_then(Value::as_u64);
        let most = most.filter(|most| (1..=128).contains(most));
        let missing = || f.reject("_maxNum", Targets("require 1 through 128"));
        let most = most.ok_or_else(missing);
        most.map(|most| Limit::Most(most as usize))
    };
    let mut first = Ok(None);
    if selector.name == SECONDARY_FILTER {
        let enemies = character && target_side == 2;
        first = match d.value("_secondaryFilter") {
            Some(filter) if *filter == 0 => Ok(Some(Preference::Flyer)),
            Some(filter) if *filter == 1 && enemies => Ok(Some(Preference::Ranged)),
            Some(filter) if *filter == 2 && enemies => {
                let tag = d.value("_filterTag").and_then(Value::as_str);
                let tag = tag.filter(|tag| !tag.is_empty());
                let tag = tag.map(|tag| Some(Preference::Tagged(tag.into())));
                tag.ok_or_else(|| f.reject("_filterTag", Data("require a tag")))
            }
            _ => {
                let rule = "require flyers (0), or for an attack of an operator ranged units (1) or a tag (2)";
                Err(f.reject("_secondaryFilter", Targets(rule)))
            }
        };
        let flags = &[("_withoutThisBuff", 0), ("_filterBuffSource", 0)];
        d.flags(f, Targets, flags);
        let tile = "_excludeEnemyInRootTileAtFirst";
        d.text(f, tile, "", Targets("require an empty string"));
    }
    range(f, h, selector.owner, character);
    Ok(Rules {
        blocked_first,
        side,
        ground_only: motion.is_some_and(|m| *m == 1),
        first: first?,
        order: order?,
        limit: limit?,
    })
}

/// The range that a selector binds on its own GameObject (RangeSelector.Awake 2B18FF4), or an aura
/// (3071C40), must be the one whose size comes from the tables: an operator's from `rangeId`, an
/// enemy's from `rangeRadius`. The search takes that size as it is, so nothing else may shape it.
pub(super) fn range(f: &Faults<'_>, h: &Hierarchy<'_>, owner: usize, character: bool) {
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
        _ => {
            f.reject("range", Targets(rule));
            return;
        }
    };
    let flags = &[("_useBlackboardRangeId", 0), ("_extendable", 0)];
    d.flags(f, Targets, flags);
    // The colliders are measured in world space (2A99C1C-CAC, 2A9AB60-ABB0).
    let own_size = |n: usize| h.nodes[n].scale == [1f32.to_bits(); 3];
    let rule = Targets("require scale 1 on the object of the range and on those above it");
    f.check(h.chain(owner).all(own_size), "m_LocalScale", rule);
    // PhysicsRange.FetchColliders 2AB1124 takes those on the object and below it.
    let below =
        |c: &&Component<'_>| c.name.ends_with("Collider2D") && h.chain(c.owner).any(|n| n == owner);
    let mut colliders = components().filter(below);
    if character {
        let rule = Targets("require none on or below AutoLoadBoxRange, which adds its own boxes");
        f.check(colliders.next().is_none(), "Collider2D", rule);
        let straight = |n: usize| {
            let [x, y, z, _] = h.nodes[n].rotation.map(f32::from_bits);
            [x, y, z].iter().all(|v| v.abs() <= EPS)
        };
        let rule = Targets("require no rotation of the object of the range and of those above it");
        f.check(h.chain(owner).all(straight), "m_LocalRotation", rule);
        return;
    }
    let radius = match (colliders.next(), colliders.next()) {
        (Some(c), None) if c.owner == owner => match c.kind {
            Kind::CircleCollider2D { radius, .. } => Some(radius),
            _ => None,
        },
        _ => None,
    };
    let Some(radius) = radius else {
        let rule = "require one on the object of the range and no other collider on or below it";
        f.reject("CircleCollider2D", Targets(rule));
        return;
    };
    // The flag makes `rangeRadius` a factor of the collider's radius (2A9BBAC-C10).
    let factor = d.is("_scaleble", 1) && radius == 1f32.to_bits();
    let rule = Targets("require 0, or 1 with a collider radius of 1");
    f.check(factor || d.is("_scaleble", 0), "_scaleble", rule);
}
