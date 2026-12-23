use super::animation::Animations;
use super::*;
use crate::engine::{Fp, Panel};
use crate::entity::{
    AbilityData, AbilityId, Attack, Body, Clip, Combat, DamageType, Graphic, Hit, Mode, ModeEntry,
    Muzzle, Order, Parabola, Reach, Refusal, Rules, Selector, Shot, TargetSide, TriggerId,
};
use crate::math::EPS;
use std::sync::Arc;

pub(super) type Problem = (&'static str, &'static str);

// Projectile key, operator-owned, and what it does.
const PROJECTILES: &[(&str, bool, DamageType)] = &[
    ("projectile_arrow", true, DamageType::Physical),
    ("projectile_magic_ball", true, DamageType::Arts),
    ("projectile_spot", true, DamageType::Heal),
    ("projectile_crossbow", false, DamageType::Physical),
    ("projectile_mocock", false, DamageType::Physical),
    ("projectile_enemy_magic_ball", false, DamageType::Arts),
    ("projectile_lunmag", false, DamageType::Arts),
];
pub(super) type Flight = std::result::Result<(f32, Option<Parabola>), Problem>;
#[derive(Default)]
pub(super) struct FighterData {
    /// Its root is a [Kind::BasicCharacter], which every operator requires.
    pub(super) basic: bool,
    invalid: Option<(String, &'static str)>,
    radius: f32,
    modes: Vec<std::result::Result<Slots, (String, &'static str)>>,
    graphic: Option<Graphic>,
    holder_tilt: Option<(f32, f32)>,
    /// Whether the graphic faces left until it is turned.
    left: Option<std::result::Result<bool, Problem>>,
    pub(super) animations: Animations,
    /// The path of each `skeletonDataAsset` reference, and the asset it names.
    skeletons: Vec<(String, i64)>,
}
/// The slots of one mode; `None` is an empty slot.
pub(in crate::stage) struct Slots {
    combat: Option<Slotted>,
    attack: Option<Slotted>,
    /// The path ID of the trigger, and how it finds a target for the Attack slot.
    search: Option<(i64, Rules)>,
    /// Whether the mode has an `_animatorHooker`, which replaces the animation keys the unit plays
    /// while the mode is current (2BC4B08).
    hooked: bool,
}
/// The components of one kind that the modes of a unit refer to, each once.
struct Interned<T> {
    paths: Vec<i64>,
    values: Vec<T>,
}
impl<T> Default for Interned<T> {
    fn default() -> Self {
        let (paths, values) = Default::default();
        Self { paths, values }
    }
}
impl<T> Interned<T> {
    /// The index of the component `path`, which is added if it is a new one.
    fn index(&mut self, (path, value): (i64, T)) -> usize {
        let known = self.paths.iter().position(|&p| p == path);
        known.unwrap_or_else(|| {
            self.values.push(value);
            self.paths.push(path);
            self.paths.len() - 1
        })
    }
}
/// The components that the slots of one mode refer to, each with its path ID.
pub(in crate::stage) struct Loaded {
    combat: Option<(i64, AbilityData)>,
    attack: Option<(i64, AbilityData)>,
    search: Option<(i64, Rules)>,
}
struct Slotted {
    slot: &'static str,
    path_id: i64,
    basic: Basic,
}
struct Basic {
    /// `None` plays nothing.
    play: std::result::Result<Option<Play>, Problem>,
    interrupt_on_detach: bool,
    /// `_endAnimKey`; empty for none.
    end: std::result::Result<String, Problem>,
    escape: Fp,
    projectile: Option<&'static str>,
    /// `None` for EmptyAnimatedAbility, whose event has no actions (3015D18, 3015C98).
    damage: Option<DamageType>,
}
/// The animation keys an ability plays, and its `_maxAnimScale`.
struct Play {
    first: String,
    /// `None` without NoPreOneshotAnimation: every cast plays the ability's own key.
    next: Option<String>,
    /// Follows once the clip of NoPreOneshotAnimation has run; it is empty for none.
    end: String,
    cap: f32,
}
impl Slot<'_, '_> {
    pub(super) fn value(&self, k: &'static str) -> Option<&Value> {
        self.get(k).ok().map(|s| s.field.value)
    }
    fn zeroes(&self, fields: &[&'static str]) -> std::result::Result<(), Problem> {
        for &name in fields {
            if self.bits(name).ok() != Some(0) {
                return Err((name, "require zero"));
            }
        }
        Ok(())
    }
    fn text(
        &self,
        name: &'static str,
        text: &str,
        rule: &'static str,
    ) -> std::result::Result<(), Problem> {
        let same = self.value(name).is_some_and(|v| *v == text);
        same.then_some(()).ok_or((name, rule))
    }
    fn flags(&self, fields: &[(&'static str, i32)]) -> std::result::Result<(), Problem> {
        for &(name, v) in fields {
            if !self.value(name).is_some_and(|x| *x == v) {
                return Err((
                    name,
                    match v {
                        0 => "require 0",
                        1 => "require 1",
                        2 => "require 2",
                        3 => "require 3",
                        4 => "require hatred filter (4)",
                        -1 => "require default (-1)",
                        _ => "require the exact integer flag value specified for this field",
                    },
                ));
            }
        }
        Ok(())
    }
}
pub(super) fn flight(h: &Hierarchy<'_>) -> Flight {
    let p = &h
        .components
        .values()
        .find(|c| c.name.ends_with(".SimpleProjectile"))
        .ok_or(("projectile", "require SimpleProjectile"))?
        .data;
    p.zeroes(&["_randomDelayToBorn"])?;
    p.flags(&[
        ("_maxHitNum", 1),
        ("_hitNumType", 1),
        ("_lifeTimeType", 1),
        ("_stopAfterFirstHit", 0),
        ("_alwaysReachInTheEnd", 0),
        ("_canHitSameTargetMultipleTimes", 0),
        ("_stopAfterMaxHit", 1),
        ("_alwaysHitTraceTargetInTheEnd", 1),
        ("_stopWhenSourceInvalid", 0),
    ])?;
    let m = h
        .components
        .values()
        .find(|c| c.name.ends_with("Movement"))
        .ok_or(("movement", "require ParacurveMovement or AdvancedMovement"))?;
    let d = &m.data;
    d.zeroes(&["_onlyReachedInTime"])?;
    d.flags(&[
        ("_comeBack", 0),
        ("_flyToPredefinedLocation", 0),
        ("_flyToTargetLocationOnly", 0),
    ])?;
    let arc = match m.name.rsplit('.').next() {
        Some("AdvancedMovement") => {
            d.flags(&[
                ("_moveType", 1),
                ("_addInertia", 0),
                ("_useDynamicSpeed", 0),
            ])?;
            d.zeroes(&["_delayToStart", "_delayAfterReached"])?;
            if d.get("_randomOffset")
                .and_then(|v| v.vector(["x", "y", "z"]))
                .ok()
                != Some([0; 3])
            {
                return Err(("_randomOffset", "require zero offset"));
            }
            None
        }
        Some("ParacurveMovement") => {
            d.flags(&[
                ("_useRandomHeight", 0),
                ("_randomInverseParacurve", 0),
                ("_inverseParacurve", 0),
                ("_delayAfterReached", 0),
            ])?;
            d.zeroes(&["_delayTime"])?;
            let distance = |name| {
                d.bits(name)
                    .ok()
                    .map(f32::from_bits)
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .ok_or((name, "require finite nonnegative distance"))
            };
            Some(Parabola {
                raise: distance("_raiseHeight")?,
                threshold: distance("_noRaiseHeightThreshold")?,
            })
        }
        _ => return Err(("movement", "require ParacurveMovement or AdvancedMovement")),
    };
    d.bits("_speed")
        .ok()
        .map(f32::from_bits)
        .filter(|v| v.is_finite() && *v > 0.)
        .map(|speed| (speed, arc))
        .ok_or(("_speed", "require finite positive speed"))
}

fn no_active_buffs(d: &Slot<'_, '_>) -> std::result::Result<(), Problem> {
    d.value("_activeBuffs")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        .then_some(())
        .ok_or(("_activeBuffs", "require empty buff list"))
}

const NO_PRE: &str = "Torappu.Battle.Abilities.NoPreOneshotAnimation";

fn cap(d: &Slot<'_, '_>) -> std::result::Result<f32, Problem> {
    d.bits("_maxAnimScale")
        .ok()
        .map(f32::from_bits)
        .filter(|v| v.is_finite() && *v != 0.)
        .ok_or(("_maxAnimScale", "require finite nonzero cap"))
}

impl Play {
    /// AbilityStandard.Awake (2695510) collects the behaviours that may replace the animation.
    fn read(
        h: &Hierarchy<'_>,
        c: &Component<'_>,
        character: bool,
        own_cap: f32,
    ) -> std::result::Result<Option<Self>, Problem> {
        let text =
            |d: &Slot<'_, '_>, name| d.value(name).and_then(Value::as_str).map(str::to_owned);
        let empty = |names: &[&'static str], rule| {
            let mut names = names.iter();
            let other = names.find(|&&name| text(&c.data, name).as_deref() != Some(""));
            other.map_or(Ok(()), |&name| Err((name, rule)))
        };
        let components = h.components.values();
        let mut behaviours = components.filter(|b| b.owner == c.owner && b.name == NO_PRE);
        let Some(behaviour) = behaviours.next() else {
            empty(
                &["_downAnimKey", "_upAnimKey"],
                "require no other animation than _animKey",
            )?;
            let key = text(&c.data, "_animKey");
            if c.name == EMPTY && key.as_deref() == Some("") {
                return Ok(None);
            }
            let rule = "require an animation key, or NoPreOneshotAnimation on an enemy";
            let key = key.filter(|key| !key.is_empty());
            return Ok(Some(Self {
                first: key.ok_or(("_animKey", rule))?,
                next: None,
                end: String::new(),
                cap: own_cap,
            }));
        };
        if character || behaviours.next().is_some() {
            return Err((
                "NoPreOneshotAnimation",
                "require at most one, on an enemy; an operator's firstAttack is not decoded",
            ));
        }
        empty(
            &["_animKey", "_downAnimKey", "_upAnimKey"],
            "require empty with NoPreOneshotAnimation",
        )?;
        let d = &behaviour.data;
        let key = |name| {
            let key = text(d, name).filter(|key| !key.is_empty());
            key.ok_or((name, "require an animation key"))
        };
        Ok(Some(Self {
            first: key("_animWithPre")?,
            next: Some(key("_animNoPre")?),
            end: text(d, "_endAnim").ok_or(("_endAnim", "require a string"))?,
            cap: cap(d)?,
        }))
    }
}

/// The one key that AbstractAnimatedAbility.OnCastEnd (306B73C) may play.
fn end_key(d: &Slot<'_, '_>) -> std::result::Result<String, Problem> {
    d.flags(&[("_onlyPlayEndAnimWhenIsLastAbility", 0)])?;
    let text = |name| d.value(name).and_then(Value::as_str);
    for name in ["_downEndAnimKey", "_upEndAnimKey"] {
        if text(name) != Some("") {
            return Err((name, "require no other end animation than _endAnimKey"));
        }
    }
    let end = text("_endAnimKey").ok_or(("_endAnimKey", "require a string"))?;
    Ok(end.to_owned())
}

impl Basic {
    fn read(
        h: &Hierarchy<'_>,
        c: &Component<'_>,
        character: bool,
    ) -> std::result::Result<Self, Problem> {
        let d = &c.data;
        d.flags(&[
            ("_timeMode", 0),
            ("_faceToTarget", 1),
            ("_faceToDefault", 0),
            ("_faceToFront", 0),
            ("_forceFaceToDirection", 0),
            ("_faceToFirstCastTarget", 0),
            ("_ignoreIfOwnerDead", 0),
            ("_waitForAttackEvent", 1),
            ("_resetCdStrategy", 1),
            ("_selectTargetTiming", 0),
            ("_interuptIfTargetDead", 0),
            ("_allowNoTarget", 0),
            ("_alwaysIncludeTarget", 1),
        ])?;
        d.zeroes(&["_cooldown"])?;
        no_active_buffs(d)?;
        // It would search again for the cast (2694514).
        if d.value("_selector").is_none_or(|s| s[1] != 0) {
            return Err(("_selector", "require null"));
        }
        let mut escape = Fp::from(0);
        match c.name {
            HEAL => {
                d.flags(&[
                    ("_selectTargetSource", 2),
                    ("_isCont", 0),
                    ("_isHpRatio", 0),
                    ("_hasNoActionNode", 0),
                    ("_ignoreHealFree", 0),
                    ("_applyEPHeal", 0),
                    ("_applyHealScaleToEPHealScale", 0),
                ])?;
                // A cast that waits for its event never reads `_preDelay` (306EE8C-EEA0).
                let time = d.bits("_escapeTime").ok().map(f32::from_bits);
                let time = time.filter(|v| (0.0..2147483648.).contains(v));
                let rule = "require nonnegative FP-representable seconds";
                escape = Fp::from_float(time.ok_or(("_escapeTime", rule))?);
            }
            EMPTY => {
                d.zeroes(&["_escapeTime", "_preDelay"])?;
                // Without a selector both sources leave only the input target (2694688).
                let source = d.value("_selectTargetSource");
                if !source.is_some_and(|s| *s == 1 || *s == 2) {
                    return Err(("_selectTargetSource", "require 1 or 2"));
                }
            }
            _ => {
                d.flags(&[
                    ("_attackType", 1),
                    ("_elementDamageType", 0),
                    ("_selectTargetSource", 2),
                    ("_extraDamageType", 0),
                    ("_useDynamicAttackType", 0),
                ])?;
                d.zeroes(&["_escapeTime", "_preDelay", "_epDamageRatio"])?;
                if d.bits("_atkScale").ok() != Some(1f32.to_bits()) {
                    return Err(("_atkScale", "require 1"));
                }
            }
        }
        let detach = "_interruptAbilityOnDetach";
        let mut basic = Self {
            play: Play::read(h, c, character, cap(d)?),
            interrupt_on_detach: d.flag(detach).map_err(|_| (detach, "require a flag"))? != 0,
            end: end_key(d),
            escape,
            projectile: None,
            damage: (c.name == MELEE).then_some(DamageType::Physical),
        };
        if [RANGED, HEAL].contains(&c.name) {
            basic.projectile(d, character, c.name == HEAL)?;
        }
        match basic.damage {
            Some(DamageType::Physical) => d.flags(&[("_damageType", 1)])?,
            Some(DamageType::Arts) => d.flags(&[("_damageType", 2)])?,
            Some(DamageType::Heal) | None => (),
        }
        Ok(basic)
    }

    /// What a run with a squad plays.
    fn play(&self, animations: &Animations) -> std::result::Result<Option<&Play>, Problem> {
        let Some(play) = self.play.as_ref().map_err(|&problem| problem)? else {
            return Ok(None);
        };
        if !play.end.is_empty() && self.projectile.is_some() {
            // Starting it replaces the muzzle points of the clip that launches (270267C).
            let rule = "require empty on an ability that launches a projectile";
            return Err(("_endAnim", rule));
        }
        animations.check_end("_endAnim", &play.end)?;
        Ok(Some(play))
    }

    fn projectile(
        &mut self,
        d: &Slot<'_, '_>,
        character: bool,
        heals: bool,
    ) -> std::result::Result<(), Problem> {
        d.flags(&[("_mountPointType", 2), ("_useCachedAtkOnly", 0)])?;
        if !heals {
            d.flags(&[
                ("_waitForProjectileInvalid", 0),
                ("_projectileDestination", 0),
                ("_useMountGroup", 0),
                ("_transferSource", 0),
                ("_fireAttackFinishWhenProjectileInvalid", 0),
            ])?;
        }
        let key = d.value("_projectileKey").and_then(Value::as_str);
        let rule = if heals {
            "require projectile_spot"
        } else if character {
            "require projectile_arrow or projectile_magic_ball"
        } else {
            "require projectile_crossbow, projectile_mocock, projectile_enemy_magic_ball or projectile_lunmag"
        };
        let &(key, _, damage) = PROJECTILES
            .iter()
            .find(|&&(k, operator, damage)| {
                Some(k) == key && operator == character && (damage == DamageType::Heal) == heals
            })
            .ok_or(("_projectileKey", rule))?;
        self.projectile = Some(key);
        self.damage = Some(damage);
        Ok(())
    }
}

const MELEE: &str = "Torappu.Battle.Abilities.MeleeAttack";
const RANGED: &str = "Torappu.Battle.Abilities.RangedAttack";
const HEAL: &str = "Torappu.Battle.Abilities.RangedHeal";
const EMPTY: &str = "Torappu.Battle.Abilities.EmptyAnimatedAbility";

const ADVANCED: &str = "Torappu.Battle.AdvancedSelector";
const BLOCKED_OR_ADVANCED: &str = "Torappu.Battle.BlockedOrAdvancedSelector";
const SECONDARY_FILTER: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";

/// The trigger and the rules of its selector. Not checked are the fields that native reads only
/// under one that must be zero here: `_abnormalFlag` and `_abnormalCombo` (2B256B8),
/// `_professionMask`, `_excludeAbnormalFlag` (2B25754) and `_unitTypeMask` (2B25610), and with
/// `_secondaryFilter` 0 also `_filterTag`, `_buffKey` and `_buffKeyPairs` (2B19BE4).
/// Native lets any ability have any side and order; here a heal needs those of a heal and an
/// attack those of an attack.
fn search(
    h: &Hierarchy<'_>,
    mode: &UnitMode,
    character: bool,
    heals: bool,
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
    let (side, target_side, order, post_filter) = if heals {
        (TargetSide::Same, 1, Order::LowestHpRatio, 3)
    } else {
        (TargetSide::Opposite, 2, Order::Hatred, 4)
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

/// The GameObject `node` and those above it.
fn chain<'a>(h: &'a Hierarchy<'_>, node: usize) -> impl Iterator<Item = usize> + 'a {
    std::iter::successors(Some(node), |&n| h.nodes[n].parent)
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
    if chain(h, owner).any(|n| h.nodes[n].scale != [1f32.to_bits(); 3]) {
        let rule = "require scale 1 on the object of the range and on those above it";
        return Err(("m_LocalScale", rule));
    }
    // PhysicsRange.FetchColliders 2AB1124 takes those on the object and below it.
    let below = |c: &&Component<'_>| {
        c.name.ends_with("Collider2D") && chain(h, c.owner).any(|n| n == owner)
    };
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
        if chain(h, owner).any(turned) {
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

/// Whether the components on `node` awake before UnitMode.OnInit (2BCA558) uses what Awake has
/// bound: the selector of a trigger (2B497CC, read at 2B480A8), the range of a selector (2B18FF4)
/// and the behaviours of an ability (2695598, read at 2687674). The root spawns active, but the
/// current mode is switched on only after that (2BCA4F4).
fn awakes(h: &Hierarchy<'_>, node: usize) -> std::result::Result<(), Problem> {
    let mut chain = chain(h, node);
    let awakes = chain.all(|n| n == 0 || h.nodes[n].active);
    let rule = "require its object and those above it active in the prefab";
    awakes.then_some(()).ok_or(("m_IsActive", rule))
}

/// Whether an ability on `node` can cast while the mode `path_id` is current, which asks for an
/// active object (268D9CC, 268D708): the unit switches the objects of its other modes off
/// (2BCF608, 2BCBB70).
fn casts(
    h: &Hierarchy<'_>,
    node: usize,
    modes: &[UnitMode],
    path_id: i64,
) -> std::result::Result<(), Problem> {
    let object = |id: i64| h.components[&h.ids[&id]].owner;
    let own = object(path_id);
    let mut others = modes.iter().map(|m| object(m.path_id));
    if others.any(|other| other != own && chain(h, node).any(|n| n == other)) {
        let rule = "require it outside the objects of other modes, which are off then";
        return Err(("m_IsActive", rule));
    }
    Ok(())
}

const IDLE: &str = "require no ability outside _combat and _attack; a run would not execute it";

fn idle(field: &str, ability: &Ability) -> String {
    format!("{field} {} [0,{}]", ability.class, ability.path_id)
}

impl Slots {
    fn read(
        h: &Hierarchy<'_>,
        modes: &[UnitMode],
        mode: &UnitMode,
        character: bool,
    ) -> std::result::Result<Self, (String, &'static str)> {
        let read = |slot, ability: &Option<Arc<Ability>>| {
            let Some(a) = ability else {
                return Ok(None);
            };
            let c = &h.components[&h.ids[&a.path_id]];
            let at = |(field, rule): Problem| (format!("{slot}.{field}"), rule);
            let basic = match c.name {
                MELEE | RANGED => Basic::read(h, c, character),
                EMPTY if slot == "_combat" => Basic::read(h, c, character),
                HEAL if slot == "_attack" && character => Basic::read(h, c, character),
                class => {
                    return Err((
                        format!("{slot} {class}"),
                        "require MeleeAttack, RangedAttack, EmptyAnimatedAbility as Combat, or RangedHeal as Attack of an operator",
                    ));
                }
            };
            awakes(h, c.owner)
                .and_then(|()| casts(h, c.owner, modes, mode.path_id))
                .map_err(at)?;
            Ok(Some(Slotted {
                slot,
                path_id: a.path_id,
                basic: basic.map_err(at)?,
            }))
        };
        let combat = read("_combat", &mode.combat)?;
        let attack = read("_attack", &mode.attack)?;
        let search = attack
            .as_ref()
            .map(|a| {
                let heals = a.basic.damage == Some(DamageType::Heal);
                search(h, mode, character, heals)
            })
            .transpose()
            .map_err(|(field, rule)| (format!("_attackTrigger.{field}"), rule))?;
        if let Some(ability) = mode.general.first() {
            return Err((idle("_generalAbilities", ability), IDLE));
        }
        let mode = &h.components[&h.ids[&mode.path_id]].data;
        let hooker = mode.value("_animatorHooker");
        Ok(Self {
            combat,
            attack,
            search,
            hooked: hooker.is_none_or(|hooker| hooker[1] != 0),
        })
    }

    fn basics(&self) -> impl Iterator<Item = &Basic> {
        let used = [&self.combat, &self.attack].into_iter().flatten();
        used.map(|s| &s.basic)
    }
}

/// The side FaceSwitcher.Reset (26A5B90) leaves the graphic on, right only for 1 (get_faceSign
/// 26A4BFC); an enemy's route and an operator's deployment then turn it.
fn facing(h: &Hierarchy<'_>) -> std::result::Result<bool, Problem> {
    let mut components = h.components.values();
    if let Some(unit) = components.find(|c| matches!(c.kind, Kind::Enemy(_))) {
        unit.data.flags(&[
            ("_dontSetEnemyFaceByCursorWhenBorn", 0),
            ("_useMoveDirAsFaceDir", 0),
            ("_isFixedRotation", 0),
        ])?;
    }
    let mut components = h.components.values();
    components
        .find(|c| c.name == "Torappu.Battle.FaceSwitcher")
        .and_then(|c| c.data.value("_defaultLOrR"))
        .map(|side| *side != 1)
        .ok_or(("_faceSwitcher", "require a FaceSwitcher"))
}

impl FighterData {
    pub(super) fn unit(&mut self, h: &Hierarchy<'_>, graph: &Graph, character: bool) {
        if let Err((field, rule)) = self.body(h) {
            self.reject(field, rule);
        }
        if graph.modes.is_empty() {
            self.reject("_modes", "require at least one mode");
        }
        if let Some(other) = graph.abilities.first() {
            self.reject(&idle(&other.field, &other.ability), IDLE);
        }
        self.modes = graph
            .modes
            .iter()
            .map(|mode| Slots::read(h, &graph.modes, mode, character))
            .collect();
        if character {
            self.holder_tilt = h
                .nodes
                .iter()
                .find(|n| n.name == "Graphic")
                .map(|n| (f32::from_bits(n.rotation[0]), f32::from_bits(n.rotation[3])));
            if self.holder_tilt.is_none() {
                self.reject("Graphic", "require a character graphic holder");
            }
        } else {
            self.graphic(h, false);
        }
    }

    fn reject(&mut self, field: &str, rule: &'static str) {
        self.invalid.get_or_insert_with(|| (field.into(), rule));
    }

    fn body(&mut self, h: &Hierarchy<'_>) -> std::result::Result<(), Problem> {
        let mut root = h.components.values().filter(|c| c.owner == 0);
        if let Some(c) = root.find(|c| matches!(c.kind, Kind::BasicCharacter)) {
            self.basic = true;
            c.data
                .flags(&[("_clearProjectileWhenDead", 0), ("_isFixedRotation", 0)])?;
        }
        self.radius = h
            .components
            .values()
            .find_map(|c| match c.kind {
                Kind::CircleCollider2D {
                    radius,
                    trigger: true,
                } if c.owner == 0 => Some(f32::from_bits(radius)),
                _ => None,
            })
            .filter(|v| v.is_finite() && *v > 0.)
            .ok_or(("m_Radius", "require a positive root trigger radius"))?;
        Ok(())
    }

    pub(super) fn graphic(&mut self, h: &Hierarchy<'_>, skin: bool) {
        for c in h.components.values() {
            if let Kind::Skeleton(file, asset) = c.kind {
                let record = if skin { "defaultskin " } else { "" };
                let path = format!(
                    "{record}SkeletonAnimation [0,{}].skeletonDataAsset [{file},{asset}]",
                    c.id
                );
                self.skeletons.push((path, asset));
            }
            if matches!(
                c.name,
                "Torappu.Battle.SingleSpineAnimator" | "Torappu.Battle.CharacterAnimator"
            ) {
                if c.data.bits("_spineScale").ok() != Some(1f32.to_bits()) {
                    self.reject("_spineScale", "require scale 1");
                }
                if self.animations.animator(&c.data).is_err() {
                    self.reject("_animations", "require an array");
                }
            }
            if c.name == "Spine.Unity.SkeletonAnimation"
                && c.data.bits("timeScale").ok() != Some(1f32.to_bits())
            {
                self.reject("timeScale", "require spine speed 1");
            }
        }
        let name = if skin { "FaceSwitcher" } else { "Graphic" };
        let height = h
            .components
            .values()
            .find_map(|c| match &c.kind {
                Kind::Enemy(e) => Some(f32::from_bits(e.height)),
                _ => None,
            })
            .unwrap_or(0.);
        self.graphic = h.nodes.iter().find(|n| n.name == name).map(|n| Graphic {
            holder_tilt: self.holder_tilt,
            offset: n.position.map(f32::from_bits),
            scale: f32::from_bits(n.scale[0]),
            roll: 2. * f32::from_bits(n.rotation[2]) * f32::from_bits(n.rotation[3]),
            height,
        });
        self.left = Some(facing(h));
    }
}
impl PrefabData {
    /// What every run requires of a mode; one without a squad requires no more.
    pub(in crate::stage) fn check_combat(&self, key: &str, mode: usize) -> Result<&Slots> {
        self.graph(key)?;
        let f = &self.fighters[key];
        if let Some((field, rule)) = &f.invalid {
            return Err(self.reject(key, field, rule));
        }
        let slots = f.modes[mode]
            .as_ref()
            .map_err(|(field, rule)| self.reject(key, &format!("_modes[{mode}].{field}"), rule))?;
        for projectile in slots.basics().filter_map(|b| b.projectile) {
            self.flight(key, projectile)?;
        }
        let plays = slots
            .basics()
            .filter_map(|b| b.play.as_ref().ok()?.as_ref());
        for animation in plays.flat_map(|p| std::iter::once(&p.first).chain(&p.next)) {
            let judged = f.animations.check(animation);
            judged.map_err(|(field, rule)| self.reject(key, &field, rule))?;
        }
        Ok(slots)
    }

    pub(in crate::stage) fn reject(&self, key: &str, field: &str, rule: &'static str) -> LoadError {
        unsupported(&self.manifest, &format!("{key}.{field}"), rule)
    }

    fn flight(&self, key: &str, projectile: &str) -> Result<(f32, Option<Parabola>)> {
        self.shots
            .get(projectile)
            .copied()
            .unwrap_or(Err(("_projectileKey", "require a projectile record")))
            .map_err(|(field, rule)| self.reject(key, field, rule))
    }

    /// All modes as a run with a squad executes them. A run starts in mode 0 and rejects the unit
    /// if it lacks something for it; for a later mode it keeps the reason. Every trigger searches
    /// within `reach`, which an enemy may lack. `admit` judges what depends on the unit's own
    /// settings.
    pub(in crate::stage) fn combat(
        &self,
        key: &str,
        character: bool,
        reach: Option<Reach>,
        admit: impl Fn(usize, &Loaded) -> Result<()>,
    ) -> Result<Combat> {
        let mut abilities = Interned::default();
        let mut triggers = Interned::default();
        let mut add = |index, graphic, slots| -> Result<Mode> {
            let mode = self.read(key, index, graphic, slots)?;
            admit(index, &mode)?;
            let mut ability = |slot| AbilityId(abilities.index(slot));
            let attack = mode.attack.map(&mut ability);
            let selector = |(path, rules)| {
                let rule = "require a positive radius for an _attack";
                let missing = || self.reject(key, "rangeRadius", rule);
                let reach = reach.clone().ok_or_else(missing)?;
                Ok((path, Selector { rules, reach }))
            };
            let trigger = mode.search.map(selector).transpose()?;
            let trigger = trigger.map(|selector| TriggerId(triggers.index(selector)));
            Ok(Mode {
                combat: mode.combat.map(ability),
                attack: attack.zip(trigger),
            })
        };
        let first = self.slots_of(key, 0, character)?;
        let (graphic, body, left) = self.stand(key)?;
        let mut slots = vec![Ok(add(0, graphic, first)?)];
        for index in 1..self.fighters[key].modes.len() {
            let mode = self.slots_of(key, index, character);
            let mode = mode.and_then(|slots| add(index, graphic, slots));
            slots.push(mode.map_err(|error| Refusal(Arc::new(error))));
        }
        let modes = self.graph(key)?.modes.iter().zip(slots);
        Ok(Combat {
            body,
            modes: modes
                .map(|(mode, slots)| ModeEntry {
                    path_id: mode.path_id,
                    slots,
                })
                .collect(),
            abilities: abilities.values,
            triggers: triggers.values,
            left,
        })
    }

    /// The first component or resource that `mode` lacks for a run with a squad.
    pub(in crate::stage) fn check_mode(
        &self,
        key: &str,
        mode: usize,
        character: bool,
    ) -> Result<()> {
        let slots = self.slots_of(key, mode, character)?;
        let (graphic, ..) = self.stand(key)?;
        self.read(key, mode, graphic, slots)?;
        Ok(())
    }

    /// The node the unit draws under, how it can be hit, and whether it starts facing left.
    fn stand(&self, key: &str) -> Result<(&Graphic, Body, bool)> {
        let f = &self.fighters[key];
        let graphic = f.graphic.as_ref().ok_or_else(|| {
            self.reject(
                key,
                "Graphic",
                "require this node, or FaceSwitcher in the skin",
            )
        })?;
        let hit = f.animations.hit.ok_or_else(|| {
            let rule = "require one constant hit mount point in the bake record";
            self.bake_error(key, "mountPoints", rule)
        })?;
        let left = f.left.expect("read with the graphic");
        let left = left.map_err(|(field, rule)| self.reject(key, field, rule))?;
        let body = Body {
            radius: f.radius,
            hit: graphic.point(hit, false),
        };
        Ok((graphic, body, left))
    }

    /// The slots of `mode`, if a run with a squad casts from them.
    fn slots_of(&self, key: &str, mode: usize, character: bool) -> Result<&Slots> {
        let slots = if character {
            self.check_operator(key, mode)?
        } else {
            self.check_combat(key, mode)?
        };
        match (&slots.combat, &slots.attack) {
            // An operator casts from its Attack slot only, so another ability would never run.
            (Some(c), Some(a)) if character && c.path_id != a.path_id => {
                let field = format!("_combat [0,{}] and _attack [0,{}]", c.path_id, a.path_id);
                let rule = "require an empty _combat or the _attack ability on an operator";
                return Err(self.reject(key, &field, rule));
            }
            (_, None) if character => {
                return Err(self.reject(key, "_attack", "require an Attack ability"));
            }
            _ => (),
        }
        Ok(slots)
    }

    /// The components that `slots`, those of `mode`, refer to.
    fn read(&self, key: &str, mode: usize, graphic: &Graphic, slots: &Slots) -> Result<Loaded> {
        let f = &self.fighters[key];
        let at = |used: &Slotted, (field, rule): Problem| {
            self.reject(key, &format!("{}.{field}", used.slot), rule)
        };
        let ability = |used: &Option<Slotted>| -> Result<_> {
            let Some(used) = used else {
                return Ok(None);
            };
            let basic = &used.basic;
            let clip = |animation: &str| self.clip(key, graphic, basic, animation);
            let play = basic.play(&f.animations);
            let play = play.map_err(|problem| at(used, problem))?;
            let attack = if let Some(play) = play {
                let (first, cap) = (clip(&play.first)?, play.cap);
                match &play.next {
                    None => Attack::Own { clip: first, cap },
                    Some(next) => Attack::NoPre {
                        first,
                        next: clip(next)?,
                        cap,
                        ends: !play.end.is_empty(),
                    },
                }
            } else {
                Attack::NoClip
            };
            let data = AbilityData {
                attack,
                interrupt_on_detach: basic.interrupt_on_detach,
                end_anim: basic.end.as_ref().is_ok_and(|end| !end.is_empty()),
                escape: basic.escape,
            };
            Ok(Some((used.path_id, data)))
        };
        let loaded = Loaded {
            attack: ability(&slots.attack)?,
            combat: ability(&slots.combat)?,
            search: slots.search,
        };
        if slots.hooked {
            let field = format!("_modes[{mode}]._animatorHooker");
            return Err(self.reject(key, &field, "require null, which keeps the animation keys"));
        }
        let silent = slots.basics().all(|b| matches!(b.play, Ok(None)));
        let problem = if silent {
            f.animations.check_idle()
        } else {
            f.animations.check_replacements(f.basic)
        };
        problem.map_err(|(field, rule)| self.reject(key, field, rule))?;
        for used in [&slots.attack, &slots.combat].into_iter().flatten() {
            let end = used.basic.end.as_ref().map_err(|&problem| problem);
            let end = end.and_then(|end| f.animations.check_end("_endAnimKey", end));
            end.map_err(|problem| at(used, problem))?;
        }
        Ok(loaded)
    }

    /// Whether `mode` plays each event before its end animation at the attack time of `panel`.
    pub(in crate::stage) fn check_end(&self, key: &str, mode: &Loaded, panel: Panel) -> Result<()> {
        for (slot, ability) in [("_attack", &mode.attack), ("_combat", &mode.combat)] {
            if ability
                .as_ref()
                .is_some_and(|(_, a)| a.attack.ends_before_event(panel))
            {
                let rule = "require OnAttack before the end animation starts at this attack time";
                return Err(self.reject(key, &format!("{slot}._endAnim"), rule));
            }
        }
        Ok(())
    }

    fn missing_bake(&self, key: &str) -> Option<LoadError> {
        let error = || self.reject(key, "BakeMuzzleData", "require this bake record");
        self.fighters[key].animations.faces.is_none().then(error)
    }

    /// Names the bake record if it is missing, else the `field` it fails to provide.
    fn bake_error(&self, key: &str, field: &str, rule: &'static str) -> LoadError {
        self.missing_bake(key)
            .unwrap_or_else(|| self.reject(key, field, rule))
    }

    /// The SkeletonDataAssets that the unit or its default skin refers to without a record.
    pub(super) fn missing_skeletons(&self, key: &str) -> impl Iterator<Item = LoadError> {
        let rule = "require this SkeletonDataAsset";
        let skeletons = self.fighters[key].skeletons.iter();
        skeletons
            .filter(|(_, asset)| !self.starts.contains_key(asset))
            .map(move |(path, _)| self.reject(key, path, rule))
    }

    /// Every animation resource the unit refers to that has no record.
    pub(in crate::stage) fn missing_animation(&self, key: &str) -> Vec<LoadError> {
        let skeletons = self.missing_skeletons(key);
        skeletons.chain(self.missing_bake(key)).collect()
    }

    /// What `basic` plays and launches under one animation key, which [`Self::check_combat`] admits.
    fn clip(&self, key: &str, graphic: &Graphic, basic: &Basic, animation: &str) -> Result<Clip> {
        let animations = &self.fighters[key].animations;
        let plays = animations.plays(animation).filter(|&(_, plain)| plain);
        let (clip, _) = plays.ok_or_else(|| {
            let rule = "require one _animations row without loop at speed 1";
            self.reject(key, animation, rule)
        })?;
        let shot = |projectile, damage| -> Result<_> {
            let (speed, arc) = self.flight(key, projectile)?;
            let faces = animations.muzzles(clip).ok_or_else(|| {
                let rule = "require a muzzle mount point per face in the bake record";
                self.bake_error(key, &format!("{animation}.mountPoints"), rule)
            })?;
            let graphic = *graphic;
            Ok(Shot {
                key: projectile,
                speed,
                arc,
                damage,
                muzzle: Arc::new(Muzzle { graphic, faces }),
            })
        };
        let hit = match (basic.projectile, basic.damage) {
            (Some(projectile), Some(damage)) => Some(Hit::Shot(shot(projectile, damage)?)),
            (None, Some(_)) => Some(Hit::Strike),
            (_, None) => None,
        };
        Ok(Clip {
            duration: clip.duration.ok_or_else(|| {
                let own = || {
                    let rule = "require this clip in the unit's own SkeletonDataAsset";
                    self.reject(key, &format!("{animation}.duration"), rule)
                };
                self.missing_skeletons(key).next().unwrap_or_else(own)
            })?,
            event: clip.event.ok_or_else(|| {
                let missing = self.missing_bake(key);
                missing.expect("an admitted clip of a bake record has its event")
            })?,
            hit,
        })
    }
}
