use super::animation::{Animations, ClipData, STATES};
use super::common::{CAST, short};
use super::search::{SelectorPrefab, TriggerPrefab, selector, trigger};
use super::skill::{EFFECTS, Start};
use super::talent::{PASSIVE, TRAIT, TraitPrefab, buffs};
use super::*;
use crate::engine::{Blackboard, Fp, OptionsData, RangeOptions};
use crate::entity::{
    AbilityBuff, AbilityData, AbilityId, Attack, Base, Body, Casting, Clip, Combat, Content,
    DamageType, Graphic, Hit, HitBuff, Mode, ModeEntry, Muzzle, Parabola, Refusal, Replacement,
    Searches, Shot, Targeting,
};
use crate::read::Rule::{Abilities, Projectiles, Skills};
use crate::read::{LoadError, Reported};
use std::sync::Arc;
/// The entry of the board that the hits of an attack multiply the attack with (3018F0C).
pub(in crate::stage) const ATK_SCALE: &str = "atk_scale";

/// The speed, the arc and the lifetime of a projectile.
pub(super) type Flight = Judged<(f32, Option<Parabola>, Fp)>;
#[derive(Default)]
pub(super) struct FighterData {
    /// That of its root, if that is a [`Kind::BasicCharacter`], which every operator requires.
    pub(super) class: Option<Arc<dyn UnitClass>>,
    /// What share of its price a withdrawal gives back.
    refund: f32,
    /// `buildableType` and `_occupiedRemainingCharacterCnt` of an operator.
    deployment: (i32, bool),
    /// What no mode of it can do without.
    invalid: Vec<Broken>,
    radius: f32,
    modes: Vec<Judged<Slots>>,
    /// One for each talent of the graph; empty for an enemy.
    pub(super) talents: Vec<Judged<TalentPrefab>>,
    /// The buffs of the `_commonAbilities` of an operator.
    pub(super) commons: Vec<Request>,
    /// Those of them that a node of a buff casts, each group before its children.
    pub(super) actives: Vec<ActivePrefab>,
    /// Its `_traitAbility`.
    pub(super) own_trait: TraitPrefab,
    graphic: Option<Graphic>,
    holder_tilt: Option<(f32, f32)>,
    facing: Option<Judged<Facing>>,
    pub(super) animations: Animations,
    skeletons: Vec<Skeleton>,
}

struct Skeleton {
    path: String,
    file: i32,
    asset: i64,
    /// Whether this face has a valid Start clip; None means the asset is missing.
    start: Option<bool>,
}
/// The slots of one mode; `None` is an empty slot.
pub(in crate::stage) struct Slots {
    combat: Option<Slotted>,
    attack: Option<Slotted>,
    /// That of the Attack slot.
    trigger: Option<TriggerPrefab>,
    /// `_updateAttackRangeExtendByAttributeDirty`.
    follows: bool,
    hook: Judged<Hook>,
}
/// The keys that the `_animatorHooker` of a mode replaces while the mode is current (2BC4B08), each with
/// what the unit plays in its place, once for each request (26F2320-98). It is empty without one.
#[derive(Default)]
struct Hook(Vec<[String; 2]>);
impl Hook {
    fn read(f: &Faults<'_>, h: &Hierarchy<'_>, mode: &Slot<'_, '_>) -> Option<Self> {
        let id = mode.value("_animatorHooker")?[1].as_i64()?;
        if id == 0 {
            return Some(Self::default());
        }
        let hooker = h.components.get(h.ids.get(&id)?);
        let hooker = hooker.filter(|c| c.name == "Torappu.Battle.SimpleUnitAnimatorHooker");
        let hooker = &hooker?.data;
        let unset = ["_excludeAnimKeys", "_disableSwitchSettings"];
        if !unset.iter().all(|name| hooker.empty(name)) {
            return None;
        }
        let pairs = hooker.get("_replaceAnimPairs").ok()?;
        let text = |pair: &Slot<'_, '_>, name| Some(pair.value(name)?.as_str()?.to_owned());
        let pairs = pairs.elements().ok()?;
        let pairs = pairs.map(|p| Some([text(&p, "fromAnimKey")?, text(&p, "toAnimKey")?]));
        let pairs = pairs.collect::<Option<_>>()?;
        hooker.close(&f.below("SimpleUnitAnimatorHooker."));
        Some(Self(pairs))
    }
    /// What it plays for `key`: that of the first pair (26B29F8-26B2A68).
    fn play<'a>(&'a self, key: &'a str) -> &'a str {
        let pair = self.0.iter().find(|[from, _]| from == key);
        pair.map_or(key, |[_, to]| to)
    }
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
}
/// The ability classes that a slot may hold.
#[derive(Clone, Copy)]
pub(super) enum Class {
    MeleeAttack,
    RangedAttack,
    RangedHeal,
    Heal,
    EmptyAnimatedAbility,
}
struct Slotted {
    slot: &'static str,
    path_id: i64,
    basic: Basic,
}
/// Whose ability it is, which decides the projectiles that it may launch.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Owner {
    Enemy,
    Character,
    /// A skill that replaces the attack of its operator.
    Skill,
    /// A CastSkill. Its attack chooses its targets when its event comes; its heal acts on the operator
    /// itself, without a clip or an event.
    Cast,
}
pub(super) struct Basic {
    class: Class,
    /// `None` plays nothing.
    play: Judged<Option<Play>>,
    interrupt_on_detach: bool,
    /// `_endAnimKey`; empty for none.
    end: Judged<String>,
    escape: Fp,
    projectile: Option<Launch>,
    /// `_selector`, with which it chooses its targets itself (`_selectTargetSource` FROM_OWNER).
    selector: Option<SelectorPrefab>,
    /// `_timeMode` FROM_ANIMATION.
    timed: bool,
    /// As [`AbilityData::at_event`].
    at_event: bool,
    /// Whether the attack of a CastSkill has `_allowNoTarget` 0.
    pub(super) aimed: bool,
}
/// The projectile of an ability, and what its hit does.
#[derive(Clone, Copy)]
struct Launch {
    key: &'static str,
    damage: DamageType,
    base: Base,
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
    /// Whether the field `name` is this number.
    pub(super) fn is(&self, name: &'static str, number: i32) -> bool {
        self.value(name).is_some_and(|value| *value == number)
    }
    /// Whether it is an empty string or list, or a null reference.
    fn empty(&self, name: &'static str) -> bool {
        self.get(name).is_ok_and(|s| match s.pointer() {
            Ok((_, id)) => id == 0,
            Err(_) => *s.field.value == "" || s.field.array().is_ok_and(|list| list.is_empty()),
        })
    }
    pub(super) fn zeroes(&self, f: &Faults<'_>, topic: Topic, fields: &[&'static str]) {
        for &name in fields {
            let zero = self.bits(name).ok() == Some(0);
            f.check(zero, name, topic("require zero"));
        }
    }
    pub(super) fn on(&self, f: &Faults<'_>, topic: Topic, name: &'static str) -> Checked<bool> {
        match self.flag(name) {
            Ok(flag @ 0..=1) => Ok(flag == 1),
            _ => Err(f.reject(name, topic("require 0 or 1"))),
        }
    }
    pub(super) fn seconds(&self, f: &Faults<'_>, name: &'static str) -> Checked<Fp> {
        let time = self.bits(name).ok().map(f32::from_bits);
        let time = time.filter(|v| (0.0..2147483648.).contains(v));
        let rule = Data("require nonnegative FP-representable seconds");
        let time = time.map(Fp::from_float);
        time.ok_or_else(|| f.reject(name, rule))
    }
    pub(super) fn unset(&self, f: &Faults<'_>, topic: Topic, fields: &[&'static str]) {
        for &name in fields {
            f.check(self.empty(name), name, topic("require none"));
        }
    }
    pub(super) fn text(&self, f: &Faults<'_>, name: &'static str, text: &str, rule: Rule) {
        let same = self.value(name).is_some_and(|v| *v == text);
        f.check(same, name, rule);
    }
    pub(super) fn flags(&self, f: &Faults<'_>, topic: Topic, fields: &[(&'static str, i32)]) {
        for &(name, v) in fields {
            let rule = match v {
                0 => "require 0",
                1 => "require 1",
                2 => "require 2",
                3 => "require 3",
                4 => "require hatred filter (4)",
                15 => "require 15",
                -1 => "require default (-1)",
                _ => "require the exact integer flag value specified for this field",
            };
            f.check(self.is(name, v), name, topic(rule));
        }
    }
}
/// Which buffs the ActionController of a projectile puts on whom it hits, and which it takes back or
/// adds at the end (29EC29C, 29EC344, 29EB8A8, 29EF344): those of its ability, each time, and no more.
const ACTION_CONTROLLER: &[(&str, i32)] = &[
    ("_detachBuffsWhenTargetLeave", 0),
    ("_detachAllBuffsWhenStopped", 0),
    ("_onlyAddBuffsToTraceTarget", 0),
    ("_onlyAddBuffsToTargetOnce", 0),
    ("_dontAddBuffs", 0),
    ("_excludeAttachments", 0),
    ("_useSelfBlackboard", 0),
    ("_useExtraBuffsWhenStopHit", 0),
    ("_addExtraBuffsWhenReached", 0),
    ("_detachAllExtraBuffsWhenStopped", 0),
];
const EFFECT_BEHAVIOUR: &str = "Torappu.Battle.Projectiles.EffectBehaviour";

pub(super) fn flight(h: &Hierarchy<'_>) -> Flight {
    Faults::read(|f| {
        let mut components = h.components.values();
        let p = components.find(|c| c.name.ends_with(".SimpleProjectile"));
        let lifetime = match p {
            Some(p) => projectile_data(f, &p.data),
            None => Err(f.reject("projectile", Projectiles("require SimpleProjectile"))),
        };
        let mut components = h.components.values();
        let m = components.find(|c| c.name.ends_with("Movement"));
        let shown = ["Transform", "SpriteRenderer", EFFECT_BEHAVIOUR];
        for other in h.components.values().filter(|c| !shown.contains(&c.name)) {
            let known = [p, m].into_iter().flatten().any(|c| c.id == other.id);
            let rule = Projectiles("require only its movement and effects beside the projectile");
            f.check(known, other.name, rule);
        }
        let (speed, arc) = movement(f, m)?;
        Ok((speed, arc, lifetime?))
    })
}

/// The lifetime of a SimpleProjectile.
fn projectile_data(f: &Faults<'_>, p: &Slot<'_, '_>) -> Checked<Fp> {
    p.zeroes(f, Projectiles, &["_randomDelayToBorn"]);
    let flags = &[
        ("_maxHitNum", 1),
        ("_hitNumType", 1),
        ("_lifeTimeType", 1),
        ("_getLifeTimeFromBB", 0),
        ("_stopAfterFirstHit", 0),
        ("_alwaysReachInTheEnd", 0),
        ("_canHitSameTargetMultipleTimes", 0),
        ("_stopAfterMaxHit", 1),
        ("_alwaysHitTraceTargetInTheEnd", 1),
        ("_stopWhenSourceInvalid", 0),
        ("_alwaysHitTraceTargetWhenReached", 0),
        ("_containsChildrenBehaviours", 0),
        ("_eliminatableStatus", 0),
        ("_fireProjectileReachedEvent", 0),
        ("_fixDealHitTargetLeft", 0),
        ("_getMaxHitNumFromBB", 0),
        ("_limitedMaxHitNumToSourceBlockedCnt", 0),
        ("_managedBySource", 0),
        ("_movementAdjustableStatus", 0),
        ("_projectileType", 0),
    ];
    p.flags(f, Projectiles, flags);
    p.unset(f, Projectiles, &["_randomDelayToBornKey"]);
    match p.get("_actionController") {
        Ok(controller) => {
            let f = &f.below("_actionController.");
            controller.flags(f, Projectiles, ACTION_CONTROLLER);
            controller.unset(f, Projectiles, &["_extraBuffsInTheEnd"]);
        }
        Err(_) => {
            f.reject("_actionController", Data("require an object"));
        }
    }
    let lifetime = p.seconds(f, "_lifeTime");
    p.close(f);
    lifetime
}

fn movement(f: &Faults<'_>, m: Option<&Component<'_>>) -> Checked<(f32, Option<Parabola>)> {
    let class = m.and_then(|m| m.name.rsplit('.').next());
    let arc: fn(&Faults<'_>, &Slot<'_, '_>) -> Checked<Option<Parabola>> = match class {
        Some("AdvancedMovement") => |f, d| {
            straight(f, d);
            Ok(None)
        },
        Some("ParacurveMovement") => |f, d| arc(f, d).map(Some),
        _ => {
            let rule = Projectiles("require ParacurveMovement or AdvancedMovement");
            return Err(f.reject("movement", rule));
        }
    };
    let d = &m.expect("its class is known").data;
    d.zeroes(f, Projectiles, &["_onlyReachedInTime"]);
    let flags = &[
        // It reaches its end when the lifetime of the projectile is over too (29DD6BC-EC).
        ("_forceReachedWhenTimeup", 1),
        ("_comeBack", 0),
        ("_flyToPredefinedLocation", 0),
        ("_flyToTargetLocationOnly", 0),
        // Another direction at the start, some of them random (29DC240).
        ("_awayFromSourceAsDirection", 0),
        ("_useSourceDirectionArcAngleWithRatio", 0),
        ("_useSourceDirectionRandomArcAngleStart", 0),
        ("_useSourceToTargetArcAngleWithRatio", 0),
        ("_useSourceToTargetRandomArcAngleStart", 0),
        ("_useStartToTarget", 0),
        ("_useTargetDirection", 0),
        // Another end (29DD904, 29DD284).
        ("_fixOnProjectileReached", 0),
        ("_fixProjectileZWhenReached", 0),
        ("_forceResetToTargetPosWhenReached", 0),
        ("_handleWithIBuildableTarget", 0),
        ("_resetToTracetargetMapPosV3", 0),
    ];
    d.flags(f, Projectiles, flags);
    let arc = arc(f, d);
    let speed = d.bits("_speed").ok().map(f32::from_bits);
    let speed = speed.filter(|v| v.is_finite() && *v > 0.);
    let rule = Data("require finite positive speed");
    let speed = speed.ok_or_else(|| f.reject("_speed", rule));
    d.close(f);
    Ok((speed?, arc?))
}

/// What an AdvancedMovement needs to fly straight.
fn straight(f: &Faults<'_>, d: &Slot<'_, '_>) {
    let flags = &[
        ("_moveType", 1),
        ("_addInertia", 0),
        ("_useDynamicSpeed", 0),
        ("_skipSmoothLerpDirection", 0),
    ];
    d.flags(f, Projectiles, flags);
    let times = &[
        "_delayToStart",
        "_delayAfterReached",
        "_delayToReachAfterHit",
    ];
    d.zeroes(f, Projectiles, times);
    d.unset(f, Projectiles, &["_speedKey"]);
    let offset = d.get("_randomOffset");
    let offset = offset.and_then(|v| v.vector(["x", "y", "z"]));
    let rule = Projectiles("require zero offset");
    f.check(offset.ok() == Some([0; 3]), "_randomOffset", rule);
}

/// The arc of a ParacurveMovement.
fn arc(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<Parabola> {
    let flags = &[
        ("_useRandomHeight", 0),
        ("_randomInverseParacurve", 0),
        ("_inverseParacurve", 0),
        ("_delayAfterReached", 0),
        ("_useSourceDirection", 0),
    ];
    d.flags(f, Projectiles, flags);
    d.zeroes(f, Projectiles, &["_delayTime"]);
    let distance = |name| {
        let distance = d.bits(name).ok().map(f32::from_bits);
        let distance = distance.filter(|v| v.is_finite() && *v >= 0.);
        let rule = Data("require finite nonnegative distance");
        distance.ok_or_else(|| f.reject(name, rule))
    };
    let raise = distance("_raiseHeight");
    let threshold = distance("_noRaiseHeightThreshold");
    Ok(Parabola {
        raise: raise?,
        threshold: threshold?,
    })
}

fn no_active_buffs(f: &Faults<'_>, d: &Slot<'_, '_>) {
    let name = "_activeBuffs";
    let buffs = d.value(name).and_then(Value::as_array);
    let rule = Abilities("require empty buff list");
    f.check(buffs.is_some_and(Vec::is_empty), name, rule);
}

const NO_PRE: &str = "Torappu.Battle.Abilities.NoPreOneshotAnimation";

pub(super) fn cap(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<f32> {
    let cap = d.bits("_maxAnimScale").ok().map(f32::from_bits);
    let cap = cap.filter(|v| v.is_finite() && *v != 0.);
    let rule = Data("require finite nonzero cap");
    cap.ok_or_else(|| f.reject("_maxAnimScale", rule))
}

impl Play {
    /// AbilityStandard.Awake (2695510) collects the behaviours that may replace the animation.
    fn read(
        f: &Faults<'_>,
        h: &Hierarchy<'_>,
        c: &Component<'_>,
        silent: bool,
        character: bool,
        own_cap: f32,
    ) -> Checked<Option<Self>> {
        let text =
            |d: &Slot<'_, '_>, name| d.value(name).and_then(Value::as_str).map(str::to_owned);
        let empty = |names: &[&'static str], rule| {
            for &name in names {
                let none = text(&c.data, name).as_deref() == Some("");
                f.check(none, name, Abilities(rule));
            }
        };
        let components = h.components.values();
        let mut behaviours = components.filter(|b| b.owner == c.owner && b.name == NO_PRE);
        let Some(behaviour) = behaviours.next() else {
            let rule = "require no other animation than _animKey";
            empty(&["_downAnimKey", "_upAnimKey"], rule);
            let key = text(&c.data, "_animKey");
            if silent && key.as_deref() == Some("") {
                return Ok(None);
            }
            let rule = "require an animation key, or NoPreOneshotAnimation on an enemy";
            let key = key.filter(|key| !key.is_empty());
            let key = key.ok_or_else(|| f.reject("_animKey", Abilities(rule)))?;
            return Ok(Some(Self {
                first: key,
                next: None,
                end: String::new(),
                cap: own_cap,
            }));
        };
        // No operator casts with an end animation then, so the buff of its skill may change the attack
        // time, which `add_buff` refuses with one.
        if character || behaviours.next().is_some() {
            let rule = "require at most one, on an enemy; an operator's firstAttack is not decoded";
            return Err(f.reject("NoPreOneshotAnimation", Abilities(rule)));
        }
        let names = ["_animKey", "_downAnimKey", "_upAnimKey"];
        empty(&names, "require empty with NoPreOneshotAnimation");
        let d = &behaviour.data;
        let key = |name| {
            let key = text(d, name).filter(|key| !key.is_empty());
            key.ok_or_else(|| f.reject(name, Data("require an animation key")))
        };
        let (first, next) = (key("_animWithPre"), key("_animNoPre"));
        let end = text(d, "_endAnim");
        let end = end.ok_or_else(|| f.reject("_endAnim", Data("require a string")));
        let cap = cap(f, d);
        d.close(&f.below("NoPreOneshotAnimation."));
        Ok(Some(Self {
            first: first?,
            next: Some(next?),
            end: end?,
            cap: cap?,
        }))
    }
}

/// The one key that AbstractAnimatedAbility.OnCastEnd (306B73C) may play.
fn end_key(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<String> {
    let flags = &[("_onlyPlayEndAnimWhenIsLastAbility", 0)];
    d.flags(f, Abilities, flags);
    let rule = Abilities("require no other end animation than _endAnimKey");
    for name in ["_downEndAnimKey", "_upEndAnimKey"] {
        d.text(f, name, "", rule);
    }
    let end = d.value("_endAnimKey").and_then(Value::as_str);
    let end = end.ok_or_else(|| f.reject("_endAnimKey", Data("require a string")))?;
    Ok(end.to_owned())
}

impl Basic {
    /// Its ActionPurposeMask.
    fn purpose(&self) -> u8 {
        match self.class {
            Class::RangedHeal | Class::Heal => OptionsData::HEAL,
            _ => OptionsData::DAMAGE,
        }
    }

    pub(super) fn read(
        f: &Faults<'_>,
        h: &Hierarchy<'_>,
        c: &Component<'_>,
        class: Class,
        owner: Owner,
    ) -> Checked<Self> {
        let d = &c.data;
        let itself = owner == Owner::Cast && matches!(class, Class::Heal);
        let skill = owner == Owner::Cast && !itself;
        let timed = skill && d.is("_timeMode", 1);
        let attacks = matches!(class, Class::MeleeAttack | Class::RangedAttack);
        // Without a selector of its own a basic attack has no other target when its event comes.
        let at_event = attacks
            && owner == Owner::Character
            && d.value("_selector").is_some_and(|s| s[1] != 0)
            && d.is("_selectTargetTiming", 1);
        let aimed = skill && d.is("_allowNoTarget", 0);
        // Without a target it turns nowhere (306B4D8).
        if !skill || aimed {
            let flags = &[("_faceToTarget", i32::from(!itself))];
            d.flags(f, Abilities, flags);
        } else {
            d.ignore(Unused::Native, &["_faceToTarget"]);
        }
        let flags = &[
            ("_timeMode", i32::from(timed)),
            ("_faceToDefault", 0),
            ("_faceToFront", 0),
            ("_forceFaceToDirection", 0),
            ("_faceToFirstCastTarget", 0),
            ("_checkFaceToFirstCastTargetDownAttack", 0),
            ("_ignoreIfOwnerDead", 0),
            ("_ignorePalsyInterrupt", 0),
            ("_forceAsDmgOrHealAbility", 0),
            ("_waitForAttackEvent", i32::from(!itself)),
            ("_resetCdStrategy", 1),
            ("_selectTargetTiming", i32::from(skill || at_event)),
            ("_interuptIfTargetDead", 0),
            ("_allowNoTarget", i32::from(skill && !aimed)),
            ("_alwaysIncludeTarget", 1),
        ];
        d.flags(f, Abilities, flags);
        d.zeroes(f, Abilities, &["_cooldown"]);
        // Those of the attack of a skill are read with it.
        if !(attacks && matches!(owner, Owner::Skill | Owner::Cast)) {
            no_active_buffs(f, d);
        }
        let own = d.value("_selector").and_then(|s| s[1].as_i64());
        // It searches again for the cast (2694514).
        let owns = own != Some(0) && !matches!(class, Class::EmptyAnimatedAbility);
        let selector = match own {
            None => Err(f.reject("_selector", Data("require a reference"))),
            Some(0) => Ok(None),
            Some(_) if !owns => Err(f.reject("_selector", Abilities("require null"))),
            own => selector(&f.below("_selector."), h, own, owner != Owner::Enemy, false).map(Some),
        };
        let source = if owns { 1 } else { 2 };
        let own_cap = cap(f, d);
        let interrupt_on_detach = d.on(f, Abilities, "_interruptAbilityOnDetach");
        let mut escape = Ok(Fp::from(0));
        let projectile = match class {
            Class::MeleeAttack => {
                attack(f, d, source, owner);
                let flags = &[("_damageType", 1), ("_alwaysPutIncludeTargetFirst", 0)];
                d.flags(f, Abilities, flags);
                Ok(None)
            }
            Class::RangedAttack => {
                attack(f, d, source, owner);
                ranged(f, d, owner).map(Some)
            }
            Class::RangedHeal | Class::Heal => {
                let flags = &[
                    ("_selectTargetSource", source),
                    ("_isCont", 0),
                    ("_isHpRatio", i32::from(itself)),
                    ("_hasNoActionNode", 0),
                    ("_ignoreHealFree", 0),
                    ("_applyEPHeal", 0),
                    ("_applyHealScaleToEPHealScale", 0),
                ];
                d.flags(f, Abilities, flags);
                // A cast that waits for its event never reads `_preDelay` (306EE8C-EEA0).
                if itself {
                    d.zeroes(f, Abilities, &["_preDelay"]);
                    let rule = Abilities("require empty without _waitForAttackEvent");
                    d.text(f, "_animKey", "", rule);
                } else {
                    d.ignore(Unused::Native, &["_preDelay"]);
                }
                escape = d.seconds(f, "_escapeTime");
                let (known, rule): (&[_], _) = if owner == Owner::Skill {
                    let known = &[("projectile_hmau_s1", DamageType::Heal)];
                    (known, "require projectile_hmau_s1")
                } else {
                    let known = &[
                        ("projectile_spot", DamageType::Heal),
                        ("projectile_chr_tuye", DamageType::Heal),
                    ];
                    (known, "require projectile_spot or projectile_chr_tuye")
                };
                let launches = matches!(class, Class::RangedHeal);
                let shot = || projectile(f, d, &[], known, rule);
                launches.then(shot).transpose()
            }
            Class::EmptyAnimatedAbility => {
                d.zeroes(f, Abilities, &["_escapeTime", "_preDelay"]);
                // Without a selector both sources leave only the input target (2694688).
                let source = "_selectTargetSource";
                let known = d.is(source, 1) || d.is(source, 2);
                f.check(known, source, Abilities("require 1 or 2"));
                Ok(None)
            }
        };
        let silent = itself || matches!(class, Class::EmptyAnimatedAbility);
        let own_cap = own_cap?;
        let character = owner != Owner::Enemy;
        Ok(Self {
            class,
            play: Faults::read(|f| Play::read(f, h, c, silent, character, own_cap)),
            interrupt_on_detach: interrupt_on_detach?,
            end: Faults::read(|f| end_key(f, d)),
            escape: escape?,
            projectile: projectile?,
            selector: selector?,
            timed,
            at_event,
            aimed,
        })
    }

    /// Closes its component `c`. A refused animation has left some of its keys unread.
    pub(super) fn close(&self, f: &Faults<'_>, c: &Component<'_>) {
        if self.play.is_ok() {
            c.data.close(f);
        }
    }

    /// The animation keys that it plays.
    fn keys(&self) -> impl Iterator<Item = &str> {
        let play = self.play.as_ref().ok().and_then(Option::as_ref);
        let play = play.map(|play| [Some(&play.first), play.next.as_ref(), Some(&play.end)]);
        let keys = play.into_iter().flatten().flatten();
        keys.chain(self.end.as_ref().ok()).map(String::as_str)
    }

    /// Whether what a run plays can end.
    fn check_play(&self, f: &Faults<'_>, animations: &Animations) {
        match &self.play {
            Ok(None) => {}
            Ok(Some(play)) => {
                // Starting it replaces the muzzle points of the clip that launches (270267C).
                let rule = "require empty on an ability that launches a projectile";
                let kept = play.end.is_empty() || self.projectile.is_none();
                f.check(kept, "_endAnim", Abilities(rule));
                animations.check_end(f, "_endAnim", &play.end);
            }
            Err(broken) => {
                f.reject_all(broken);
            }
        }
        match &self.end {
            Ok(end) => animations.check_end(f, "_endAnimKey", end),
            Err(broken) => {
                f.reject_all(broken);
            }
        }
    }
}

/// The fields that MeleeAttack and RangedAttack share. That of a CastSkill may have a `_preDelay`: a
/// cast that waits for its event never reads it (306EE8C-EEA0). Nothing gives an enemy a board yet, whose
/// key would matter.
fn attack(f: &Faults<'_>, d: &Slot<'_, '_>, source: i32, owner: Owner) {
    let flags = &[
        ("_attackType", 1),
        ("_elementDamageType", 0),
        ("_selectTargetSource", source),
        ("_extraDamageType", 0),
        ("_useDynamicAttackType", 0),
        ("_deliveryParaWhenReplaceActionNode", 0),
    ];
    d.flags(f, Abilities, flags);
    d.zeroes(f, Abilities, &["_escapeTime", "_epDamageRatio"]);
    if owner == Owner::Cast {
        d.ignore(Unused::Native, &["_preDelay"]);
    } else {
        d.zeroes(f, Abilities, &["_preDelay"]);
    }
    if owner == Owner::Enemy {
        d.ignore(Unused::T12, &["_atkScaleKey"]);
    } else {
        let rule = Abilities("require atk_scale");
        d.text(f, "_atkScaleKey", ATK_SCALE, rule);
    }
    let one = d.bits("_atkScale").ok() == Some(1f32.to_bits());
    f.check(one, "_atkScale", Abilities("require 1"));
}

/// The projectile of a RangedAttack.
fn ranged(f: &Faults<'_>, d: &Slot<'_, '_>, owner: Owner) -> Checked<Launch> {
    let (known, rule): (&[_], _) = match owner {
        Owner::Character => {
            let known = &[
                ("projectile_arrow", DamageType::Physical),
                ("projectile_chr_toddi", DamageType::Physical),
                ("projectile_chr_toddi_s1", DamageType::Physical),
                ("projectile_crossbow", DamageType::Physical),
                ("projectile_magic_ball", DamageType::Arts),
            ];
            let rule = "require projectile_arrow, projectile_chr_toddi, projectile_chr_toddi_s1, projectile_crossbow or projectile_magic_ball";
            (known, rule)
        }
        Owner::Skill => {
            let known = &[
                ("projectile_stward_s1", DamageType::Arts),
                ("projectile_shotst_s1", DamageType::Physical),
            ];
            (
                known,
                "require projectile_stward_s1 or projectile_shotst_s1",
            )
        }
        Owner::Cast => {
            let known = &[("projectile_shotst_s2", DamageType::Physical)];
            (known, "require projectile_shotst_s2")
        }
        Owner::Enemy => {
            let known = &[
                ("projectile_crossbow", DamageType::Physical),
                ("projectile_mocock", DamageType::Physical),
                ("projectile_enemy_magic_ball", DamageType::Arts),
                ("projectile_lunmag", DamageType::Arts),
            ];
            let rule = "require projectile_crossbow, projectile_mocock, projectile_enemy_magic_ball or projectile_lunmag";
            (known, rule)
        }
    };
    let fields = [
        ("_waitForProjectileInvalid", 0),
        ("_projectileDestination", 0),
        ("_useMountGroup", 0),
        ("_fireAttackFinishWhenProjectileInvalid", 0),
        ("_fireCreateProjectileEvent", 0),
        ("_notClearProjectileWhenCastEnd", 0),
        ("_emitToInputPosWhenTargetIsInvalid", 0),
        ("_emitToInputRootTileWhenTargetIsInvalid", 0),
    ];
    d.unset(f, Projectiles, &["_extraProjectileKeys"]);
    let mut launch = projectile(f, d, &fields, known, rule)?;
    match &mut launch.base {
        Base::Launch { sourced } => *sourced = d.on(f, Projectiles, "_transferSource")?,
        // Nothing asks for it then (3035674).
        _ => d.flags(f, Projectiles, &[("_transferSource", 0)]),
    }
    let arts = launch.damage == DamageType::Arts;
    let damage = [("_damageType", if arts { 2 } else { 1 })];
    d.flags(f, Projectiles, &damage);
    Ok(launch)
}

/// The one of `known` that an ability launches, which also needs these `fields`.
fn projectile(
    f: &Faults<'_>,
    d: &Slot<'_, '_>,
    fields: &[(&'static str, i32)],
    known: &[(&'static str, DamageType)],
    rule: &'static str,
) -> Checked<Launch> {
    d.flags(f, Projectiles, &[("_mountPointType", 2)]);
    let cached = d.on(f, Projectiles, "_useCachedAtkOnly");
    d.flags(f, Projectiles, fields);
    let key = d.value("_projectileKey").and_then(Value::as_str);
    let found = known.iter().find(|&&(k, _)| Some(k) == key);
    let found = found.ok_or_else(|| f.reject("_projectileKey", Projectiles(rule)));
    let &(key, damage) = found?;
    let base = if cached? {
        Base::Launch { sourced: true }
    } else {
        Base::Current
    };
    Ok(Launch { key, damage, base })
}

/// Whether the components on `node` awake before UnitMode.OnInit (2BCA558) uses what Awake has
/// bound: the selector of a trigger (2B497CC, read at 2B480A8), the range of a selector (2B18FF4)
/// and the behaviours of an ability (2695598, read at 2687674). The root spawns active, but the
/// current mode is switched on only after that (2BCA4F4).
pub(super) fn awakes(f: &Faults<'_>, h: &Hierarchy<'_>, node: usize) {
    let awakes = h.chain(node).all(|n| n == 0 || h.nodes[n].active);
    let rule = "require its object and those above it active in the prefab";
    f.check(awakes, "m_IsActive", Abilities(rule));
}

/// Whether an ability on `node` can cast while the mode `path_id` is current, which asks for an
/// active object (268D9CC, 268D708): the unit switches the objects of its other modes off
/// (2BCF608, 2BCBB70).
fn casts(f: &Faults<'_>, h: &Hierarchy<'_>, node: usize, modes: &[UnitMode], path_id: i64) {
    let object = |id: i64| h.components[&h.ids[&id]].owner;
    let own = object(path_id);
    let mut others = modes.iter().map(|m| object(m.path_id));
    let off = others.any(|other| other != own && h.chain(node).any(|n| n == other));
    let rule = "require it outside the objects of other modes, which are off then";
    f.check(!off, "m_IsActive", Abilities(rule));
}

/// The buffs that a PassiveBuffAbility in `_commonAbilities` puts on its operator, with an empty board
/// (94-p56c battle 4, seq 2528627-2528653). None changes an attribute: in native they come before the
/// first HP, and in a run after it.
fn common(f: &Faults<'_>, h: &Hierarchy<'_>, ability: &Component<'_>) -> Checked<Vec<Request>> {
    awakes(f, h, ability.owner);
    talent::basic(f, ability);
    let buffs = buffs(f, ability, "_buffs", |f, data| {
        let rule = Skills("require empty on a common ability");
        let empty = data.template.as_deref() == Some("empty");
        f.check(empty, "templateKey", rule);
        let rule = Skills("require 0");
        f.check(!data.by_card, "independentCharacterSource", rule);
        let rule = Abilities("require none on a common ability before T8");
        f.check(data.changes.is_empty(), talent::MODIFIERS, rule);
    });
    ability.data.close(f);
    buffs
}

/// What a body or a collider must have, besides what the check of its unit asks for.
pub(super) fn physical(f: &Faults<'_>, c: &Component<'_>) {
    let own = &f.below(&format!("{}.", c.name));
    let d = &c.data;
    let unset = |name| {
        let rule = Abilities("require false");
        own.check(d.value(name) == Some(&Value::Bool(false)), name, rule);
    };
    match c.kind {
        Kind::Rigidbody2D(_) => unset("m_UseFullKinematicContacts"),
        Kind::CircleCollider2D { .. } | Kind::CapsuleCollider2D { .. } => {
            unset("m_UsedByComposite");
            unset("m_UsedByEffector");
        }
        _ => return,
    }
    if matches!(c.kind, Kind::CircleCollider2D { .. }) {
        let offset = d.get("m_Offset").and_then(|v| v.vector(["x", "y"]));
        let rule = Abilities("require zero offset");
        own.check(offset.ok() == Some([0; 2]), "m_Offset", rule);
    }
    d.unset(own, Abilities, &["m_Material"]);
    d.close(own);
}

const HOOKED: &str =
    "require one that replaces no key of an ability, which a mode without it could share";
const IDLE: &str = "require no ability outside _combat and _attack; a run would not execute it";

fn idle(field: &str, ability: &Ability) -> String {
    format!("{field} {} [0,{}]", ability.class, ability.path_id)
}

impl Slots {
    fn read(
        f: &Faults<'_>,
        h: &Hierarchy<'_>,
        modes: &[UnitMode],
        mode: &UnitMode,
        character: bool,
    ) -> Checked<Self> {
        let read = |slot, ability: &Option<Arc<Ability>>| {
            let Some(a) = ability else {
                return Ok(None);
            };
            let c = &h.components[&h.ids[&a.path_id]];
            let class = match (c.name, slot) {
                ("Torappu.Battle.Abilities.MeleeAttack", _) => Class::MeleeAttack,
                ("Torappu.Battle.Abilities.RangedAttack", _) => Class::RangedAttack,
                ("Torappu.Battle.Abilities.RangedHeal", "_attack") if character => {
                    Class::RangedHeal
                }
                ("Torappu.Battle.Abilities.Heal", "_attack") if character => Class::Heal,
                ("Torappu.Battle.Abilities.EmptyAnimatedAbility", "_combat") => {
                    Class::EmptyAnimatedAbility
                }
                (class, _) => {
                    let rule = "require MeleeAttack, RangedAttack, EmptyAnimatedAbility as Combat, or Heal or RangedHeal as Attack of an operator";
                    return Err(f.reject(&format!("{slot} {class}"), Abilities(rule)));
                }
            };
            let owner = if character {
                Owner::Character
            } else {
                Owner::Enemy
            };
            let f = &f.below(&format!("{slot}."));
            awakes(f, h, c.owner);
            casts(f, h, c.owner, modes, mode.path_id);
            // AbilityStandard.Awake (2695510) takes every behaviour beside it.
            let beside = h.components.values().filter(|b| b.owner == c.owner);
            for other in beside.filter(|b| b.id != c.id) {
                let known = [EFFECTS, NO_PRE].contains(&other.name)
                    || !other.name.starts_with("Torappu.Battle.Abilities.")
                    || modes::is_ability(other);
                let rule =
                    "require no other behaviour than effects and NoPreOneshotAnimation beside it";
                f.check(known, other.name, Abilities(rule));
            }
            let basic = Basic::read(f, h, c, class, owner)?;
            basic.close(f, c);
            Ok(Some(Slotted {
                slot,
                path_id: a.path_id,
                basic,
            }))
        };
        let combat = read("_combat", &mode.combat);
        let attack = read("_attack", &mode.attack);
        let attacks = attack.as_ref().is_ok_and(Option::is_some);
        let trigger = attacks.then(|| {
            let f = &f.below("_attackTrigger.");
            trigger(f, h, mode.trigger.as_ref(), character)
        });
        for ability in &mode.general {
            f.reject(&idle("_generalAbilities", ability), Abilities(IDLE));
        }
        let own = &h.components[&h.ids[&mode.path_id]].data;
        let follows = own.on(f, Abilities, "_updateAttackRangeExtendByAttributeDirty");
        let hook = Hook::read(f, h, own);
        // It decides what turns with the unit, for which each range asks.
        let _ = own.get("_bodyTransform");
        own.close(f);
        let rule = Abilities("require null or a SimpleUnitAnimatorHooker that only replaces keys");
        Ok(Self {
            combat: combat?,
            attack: attack?,
            trigger: trigger.transpose()?,
            follows: follows?,
            hook: hook.ok_or_else(|| vec![("_animatorHooker".into(), Some(rule))]),
        })
    }

    fn basics(&self) -> impl Iterator<Item = &Basic> {
        let used = [&self.combat, &self.attack].into_iter().flatten();
        used.map(|s| &s.basic)
    }

    /// What the unit plays while the mode is current.
    fn keys(&self) -> impl Iterator<Item = &str> {
        let hook = self.hook.iter();
        let states = hook.flat_map(|hook| STATES.map(|key| hook.play(key)));
        self.basics().flat_map(Basic::keys).chain(states)
    }

    /// Whether the mode plays each of the `keys` of abilities as it is.
    fn keeps<'a>(&self, mut keys: impl Iterator<Item = &'a str>) -> bool {
        let kept = |hook: &Hook| keys.all(|key| hook.play(key) == key);
        self.hook.as_ref().is_ok_and(kept)
    }
}

/// Those of an enemy and of the skin of an operator.
const ANIMATORS: [&str; 2] = [
    "Torappu.Battle.SingleSpineAnimator",
    "Torappu.Battle.CharacterAnimator",
];

/// How the animator of a unit faces.
#[derive(Clone, Copy)]
struct Facing {
    /// The side FaceSwitcher.Reset (26A5B90) leaves the graphic on, right only for 1 (get_faceSign
    /// 26A4BFC); an enemy's route and an operator's deployment then turn it.
    left: bool,
    half_turn: Fp,
}
fn facing(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Facing> {
    let mut components = h.components.values();
    if let Some(unit) = components.find(|c| matches!(c.kind, Kind::Enemy(_))) {
        let flags = &[
            ("_dontSetEnemyFaceByCursorWhenBorn", 0),
            ("_useMoveDirAsFaceDir", 0),
        ];
        unit.data.flags(f, Enemies, flags);
    }
    let animator = h.components.values().find(|c| ANIMATORS.contains(&c.name));
    if let Some(animator) = animator.filter(|c| c.name == ANIMATORS[0]) {
        let flags = &[("_neverImmediatelyFaceSwitcher", 0)];
        animator.data.flags(f, Abilities, flags);
    }
    let switcher = animator.and_then(|c| c.data.get("_faceSwitcher").ok()?.target(&h.ids).ok()?);
    let switcher = switcher.and_then(|switcher| h.components.get(&switcher));
    let missing = || f.reject("_faceSwitcher", Abilities("require a FaceSwitcher"));
    let switcher = &switcher.ok_or_else(missing)?.data;
    let side = switcher.value("_defaultLOrR");
    let side = side.ok_or_else(|| f.reject("_defaultLOrR", Data("require a side")));
    let time = switcher.bits("_switchTime").ok().map(f32::from_bits);
    let time = time.filter(|time| time.is_finite() && *time > 0.);
    let rule = Data("require a positive time");
    let time = time.ok_or_else(|| f.reject("_switchTime", rule))?;
    switcher.close(&f.below("FaceSwitcher."));
    Ok(Facing {
        left: *side? != 1,
        half_turn: Fp::from_float(time) / Fp::from(2),
    })
}
/// Whether a FaceSwitcher rests in a rotation that [`Graphic`] can turn: none, or the one roll that
/// the skins have.
fn rests([x, y, z, w]: [u32; 4]) -> bool {
    const ROLL: f32 = f32::from_bits(0xb305_3eb1);
    let [x, y, z, w] = [x, y, z, w].map(f32::from_bits);
    [x, y, w] == [0., 0., 1.] && (z == 0. || z == ROLL)
}

/// The tiles and the place of an operator (`_buildCondition`, `_occupiedRemainingCharacterCnt`).
fn deployment(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<(i32, bool)> {
    let occupies = d.on(f, Cards, "_occupiedRemainingCharacterCnt");
    let missing = Data("require this record");
    let own = "_buildCondition";
    let condition = d.get(own).map_err(|_| f.reject(own, missing))?;
    let f = &f.below(&format!("{own}."));
    let flags = &[
        ("isTryingOverlapCharacater", 0),
        ("needSpecifyDirection", 1),
        ("limitByHostAttackRange", 0),
        ("limitByHostAbilityRange", 0),
        ("canNotBuildInHostAttackRange", 0),
        ("ignoreBuildableTypeTileTypes", 0),
        ("advancedBuildableMask", 1),
        ("excludeNoTargetTile", 0),
        ("checkManuallyBuildableType", 0),
        ("_excludeOccupiedByWalkEnemy", 0),
        ("_checkUpdateBuildable", 0),
    ];
    condition.flags(f, Cards, flags);
    for name in ["tileKey", "extraLocateRange"] {
        condition.text(f, name, "", Cards("require an empty string"));
    }
    let state = condition.get("extraBuildConditionArray").ok();
    let state = state.as_ref().and_then(|s| s.value("SerializedState"));
    // An empty array is skipped like none (2BEFDA8-DD8).
    let none = state.is_some_and(|s| *s == "null" || *s == "[]");
    let extra = "extraBuildConditionArray.SerializedState";
    f.check(none, extra, Cards("require no extra condition"));
    let options = "overlapOptions";
    match condition.get(options) {
        Ok(overlap) => {
            let flags = &[
                ("_verifySourceId", 0),
                ("_verifySourceProfession", 0),
                ("_overlapPriority", 0),
                ("_changeTargetGraphicColor", 0),
                ("_excludeSourceId", 0),
                ("_verifySourceTargetTokenRelationship", 0),
            ];
            overlap.flags(&f.below(&format!("{options}.")), Cards, flags);
        }
        Err(_) => {
            f.reject(options, missing);
        }
    }
    let buildable = condition.value("buildableType").and_then(Value::as_i64);
    let buildable = buildable.filter(|mask| (1..=3).contains(mask));
    let rule = Data("require melee (1), ranged (2) or all (3)");
    let buildable = buildable.ok_or_else(|| f.reject("buildableType", rule))?;
    Ok((buildable as i32, occupies?))
}

impl FighterData {
    pub(super) fn unit(&mut self, h: &Hierarchy<'_>, graph: &Graph, character: bool) {
        self.check(|this, f| {
            // What this lacks it has reported.
            let _ = this.body(f, h);
            let rule = Data("require at least one mode");
            f.check(!graph.modes.is_empty(), "_modes", rule);
            for ability in &graph.abilities {
                let _ = this.beside_modes(f, h, ability, character);
            }
        });
        let modes = graph.modes.iter();
        let modes =
            modes.map(|mode| Faults::read(|f| Slots::read(f, h, &graph.modes, mode, character)));
        self.modes = modes.collect();
        if character {
            let talents = graph.talents.iter();
            let talents = talents.map(|talent| Faults::read(|f| TalentPrefab::read(f, h, talent)));
            self.talents = talents.collect();
        } else {
            self.graphic(h, false);
        }
        self.check(|_, f| {
            for c in h.components.values() {
                match c.kind {
                    Kind::Enemy(_) | Kind::BasicCharacter { .. } => c.data.close(f),
                    Kind::MoveController { .. } => c.data.close(&f.below("MoveController.")),
                    _ => physical(f, c),
                }
            }
        });
    }

    /// Adds what `check` finds to what no mode can do without.
    fn check(&mut self, check: impl FnOnce(&mut Self, &Faults<'_>)) {
        let checked = Faults::read(|f| {
            check(self, f);
            Ok(())
        });
        self.invalid.extend(checked.err().unwrap_or_default());
    }

    /// Reads an ability outside the modes.
    fn beside_modes(
        &mut self,
        f: &Faults<'_>,
        h: &Hierarchy<'_>,
        UnitAbility { field, ability }: &UnitAbility,
        character: bool,
    ) -> Checked<()> {
        let component = &h.components[&h.ids[&ability.path_id]];
        let common = character && field.starts_with("_commonAbilities");
        let below = &f.below(&format!("{field}."));
        if common && CAST.contains(&component.name) {
            ActivePrefab::read(below, h, component, None, &mut self.actives)?;
        } else if character && field == "_traitAbility" && TRAIT.contains(&component.name) {
            let below = &f.below(&format!("{} ", idle(field, ability)));
            self.own_trait = TraitPrefab::read(below, h, component)?;
        } else if common && ability.class == PASSIVE {
            self.commons.extend(self::common(below, h, component)?);
        } else {
            f.reject(&idle(field, ability), Abilities(IDLE));
        }
        Ok(())
    }

    fn body(&mut self, f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<()> {
        let mut root = h.components.values().filter(|c| c.owner == 0);
        let basic = root.find_map(|c| match &c.kind {
            Kind::BasicCharacter { class, refund } => Some((c, class, *refund)),
            _ => None,
        });
        let radius = h.components.values().find_map(|c| match c.kind {
            Kind::CircleCollider2D {
                radius,
                trigger: true,
                ..
            } if c.owner == 0 => Some(f32::from_bits(radius)),
            _ => None,
        });
        let radius = radius.filter(|v| v.is_finite() && *v > 0.);
        let rule = Data("require a positive root trigger radius");
        let radius = radius.ok_or_else(|| f.reject("m_Radius", rule));
        if let Some((c, class, refund)) = basic {
            (self.class, self.refund) = (Some(Arc::clone(class)), refund);
            let flags = &[
                ("_isFixedRotation", 0),
                ("_motionMode", 0),
                ("_blockMode", 0),
                ("_ignoreBlockMode", 0),
                ("_useSpecificDeadAnim", 0),
                // It lets a UnitDataFlowConfig change the skill row (2B5FD20-6C, 2A56E88).
                ("_preprocessData", 0),
            ];
            c.data.flags(f, Cards, flags);
            c.data
                .flags(f, Projectiles, &[("_clearProjectileWhenDead", 0)]);
            c.data.unset(f, Cards, &["_animator"]);
            // With it turns the range of a skill (2B6C898, 27B6C30).
            let turned = "_directionTransform";
            let rule = Abilities("require an object that turns with the operator");
            f.check(!c.data.empty(turned), turned, rule);
            let holder = c.data.get("_skinHolder");
            let holder = holder
                .and_then(|holder| holder.target(&h.ids))
                .ok()
                .flatten();
            let holder = holder.and_then(|holder| h.components.get(&holder));
            self.holder_tilt = holder.map(|holder| {
                let [x, .., w] = h.nodes[holder.owner].rotation;
                (f32::from_bits(x), f32::from_bits(w))
            });
            let rule = Abilities("require a character graphic holder");
            f.check(self.holder_tilt.is_some(), "_skinHolder", rule);
            self.deployment = deployment(f, &c.data)?;
        }
        self.radius = radius?;
        Ok(())
    }

    pub(super) fn graphic(&mut self, h: &Hierarchy<'_>, skin: bool) {
        self.facing = Some(Faults::read(|f| facing(f, h)));
        self.check(|this, f| this.animators(f, h, skin));
        let name = if skin { "FaceSwitcher" } else { "Graphic" };
        let node = h.nodes.iter().find(|n| n.name == name);
        let height = h
            .components
            .values()
            .find_map(|c| match &c.kind {
                Kind::Enemy(e) => Some(f32::from_bits(e.height)),
                _ => None,
            })
            .unwrap_or(0.);
        self.graphic = node.map(|n| Graphic {
            holder_tilt: self.holder_tilt,
            offset: n.position.map(f32::from_bits),
            scale: f32::from_bits(n.scale[0]),
            // That of an enemy has none (`admission::mount`).
            roll: if skin {
                f32::from_bits(n.rotation[2])
            } else {
                0.
            },
            height,
        });
    }

    // Clip lookup uses the face's SkeletonDataAsset (26B24FC, 26B2510), not the unit name.
    pub(super) fn bind_skeletons(&mut self, bundle: &str, spines: &Spines<'_>) {
        for face in &mut self.skeletons {
            if let Some((file, data)) = spines.get(bundle, face.file, face.asset) {
                self.animations.spine(file, data);
                face.start = Some(animation::valid_start(file, data));
            }
        }
    }

    pub(super) fn has_start_faces(&self) -> bool {
        let [a, b] = self.skeletons.as_slice() else {
            return false;
        };
        a.asset != b.asset && [a, b].iter().all(|s| s.file == 0 && s.start == Some(true))
    }

    fn animators(&mut self, f: &Faults<'_>, h: &Hierarchy<'_>, skin: bool) {
        let one = |c: &Component<'_>, field| c.data.bits(field).ok() == Some(1f32.to_bits());
        for c in h.components.values() {
            if let Kind::Skeleton(file, asset) = c.kind {
                let record = if skin { "defaultskin " } else { "" };
                let path = format!(
                    "{record}SkeletonAnimation [0,{}].skeletonDataAsset [{file},{asset}]",
                    c.id
                );
                self.skeletons.push(Skeleton {
                    path,
                    file,
                    asset,
                    start: None,
                });
            }
            if ANIMATORS.contains(&c.name) {
                let scale = "_spineScale";
                f.check(one(c, scale), scale, Abilities("require scale 1"));
                let rows = self.animations.animator(&c.data);
                f.check(rows.is_ok(), "_animations", Data("require an array"));
                c.data.close(&f.below(&format!("{}.", short(c.name))));
            }
            if c.name == "Spine.Unity.SkeletonAnimation" {
                let rule = Abilities("require spine speed 1");
                f.check(one(c, "timeScale"), "timeScale", rule);
                // A flip mirrors the mount points. Only a full update raises the events of a clip that no
                // camera sees.
                let flags = &[
                    ("initialFlipX", 0),
                    ("initialFlipY", 0),
                    ("updateWhenInvisible", 3),
                ];
                let own = &f.below("SkeletonAnimation.");
                c.data.flags(own, Abilities, flags);
                c.data.close(own);
            }
        }
        let mut nodes = h.nodes.iter();
        let switcher = nodes.find(|n| skin && n.name == "FaceSwitcher");
        let rule = Abilities("require no rotation, or the known roll about z");
        let rests = switcher.is_none_or(|n| rests(n.rotation));
        f.check(rests, "FaceSwitcher.m_LocalRotation", rule);
    }
}
impl PrefabData {
    /// The checks shared by stage admission and combat assembly.
    pub(in crate::stage) fn check_combat(
        &self,
        log: &Log,
        key: &str,
        mode: usize,
    ) -> Checked<&Slots> {
        self.graph(log, key)?;
        let f = &self.fighters[key];
        let valid = self.check_unit(log, key);
        let slots = f.modes.get(mode).map(|slots| {
            let path = format!("_modes[{mode}].");
            let slots = slots.as_ref();
            slots.map_err(|broken| self.broken(log, key, &path, broken))
        });
        let slots = slots.transpose()?;
        if let Some(slots) = slots {
            self.check_plays(log, key, &slots.basics().collect::<Vec<_>>())?;
        }
        valid?;
        Ok(slots.expect("a valid unit has the modes that others name"))
    }

    /// Whether all is known that no mode of the unit `key` can do without.
    pub(in crate::stage) fn check_unit(&self, log: &Log, key: &str) -> Checked<()> {
        match &*self.fighters[key].invalid {
            [] => Ok(()),
            broken => Err(self.broken(log, key, "", broken)),
        }
    }

    /// Whether the resources of what `basics` launch and play do not contradict each other.
    fn check_plays(&self, log: &Log, key: &str, basics: &[&Basic]) -> Checked<()> {
        let launches = basics.iter().filter_map(|b| b.projectile);
        let flights = every(launches.map(|launch| self.flight(log, key, launch.key)));
        let plays = basics.iter().filter_map(|b| b.play.as_ref().ok()?.as_ref());
        let animations = &self.fighters[key].animations;
        self.judge(log, key, "", |f| {
            for animation in plays.flat_map(|p| std::iter::once(&p.first).chain(&p.next)) {
                animations.check(f, animation);
            }
            Ok(())
        })?;
        flights.map(|_| ())
    }

    /// The mask of tiles an operator can be deployed on, and whether it takes a place. Only for one
    /// that [`Self::combat`] accepts.
    pub(in crate::stage) fn deployment(&self, key: &str) -> (i32, bool) {
        self.fighters[key].deployment
    }

    /// The share of its price that an operator which [`Self::combat`] accepts gives back.
    /// The class of an operator.
    pub(in crate::stage) fn class(&self, key: &str) -> Arc<dyn UnitClass> {
        let class = &self.fighters[key].class;
        Arc::clone(class.as_ref().expect("an operator has a basic prefab"))
    }
    pub(in crate::stage) fn refund(&self, key: &str) -> f32 {
        self.fighters[key].refund
    }

    pub(in crate::stage) fn reject(
        &self,
        log: &Log,
        key: &str,
        field: &str,
        rule: Rule,
    ) -> Reported {
        log.refuse(&self.manifest, format!("{key}.{field}"), rule)
    }

    pub(in crate::stage) fn broken(
        &self,
        log: &Log,
        key: &str,
        path: &str,
        broken: &[Broken],
    ) -> Reported {
        log.broken(&self.manifest, &format!("{key}.{path}"), broken)
    }

    /// Reports what `check` finds below `path` of the unit `key`.
    fn judge<T>(
        &self,
        log: &Log,
        key: &str,
        path: &str,
        check: impl FnOnce(&Faults<'_>) -> Checked<T>,
    ) -> Checked<T> {
        Faults::read(check).map_err(|broken| self.broken(log, key, path, &broken))
    }

    /// [`Self::judge`] of a check that reads clips. Without a skeleton only that is reported: the rest
    /// may follow from it.
    fn judge_clips(
        &self,
        log: &Log,
        key: &str,
        path: &str,
        check: impl FnOnce(&Faults<'_>),
    ) -> Checked<()> {
        let judged = Faults::read(|f| {
            check(f);
            Ok(())
        });
        judged.map_err(|broken| {
            let missing = self.missing_skeletons(log, key);
            missing.unwrap_or_else(|| self.broken(log, key, path, &broken))
        })
    }

    fn flight(
        &self,
        log: &Log,
        key: &str,
        projectile: &str,
    ) -> Checked<(f32, Option<Parabola>, Fp)> {
        match self.shots.get(projectile) {
            Some(Ok(flight)) => Ok(*flight),
            Some(Err(broken)) => Err(self.broken(log, key, "", broken)),
            None => {
                let rule = Data("require a projectile record");
                Err(self.reject(log, key, "_projectileKey", rule))
            }
        }
    }

    /// All modes as a run executes them. A run starts in mode 0 and rejects the unit
    /// if it lacks something for it; for a later mode it keeps the reasons. The abilities of a mode reset
    /// their selectors and ranges with this board and these `options`. `admit` judges what depends on
    /// the unit's own settings, and returns what the hits of the `_attack` multiply the attack with.
    pub(in crate::stage) fn combat(
        &self,
        log: &Log,
        key: &str,
        character: bool,
        options: impl Fn(usize) -> (Arc<Blackboard>, RangeOptions),
        admit: impl Fn(&Log, usize, &Loaded) -> Checked<Fp>,
    ) -> Checked<Combat> {
        let modes = &self.graph(log, key)?.modes;
        let mut abilities = Interned::<AbilityData>::default();
        let mut searches = Searches::default();
        let mut add = |log: &Log, index, graphic, slots: &Slots| -> Checked<Mode> {
            let mode = self.loaded(log, key, index, graphic, slots)?;
            let scale = admit(log, index, &mode);
            let scale = scale?;
            let targeting = |basic: &Basic| {
                let (board, range) = options(index);
                Arc::new(Targeting {
                    board,
                    purpose: basic.purpose(),
                    range,
                })
            };
            let mut ability = |own: Option<(i64, AbilityData)>, slot: &Option<Slotted>| {
                let (own, Slotted { basic, .. }) = own.zip(slot.as_ref())?;
                let selects = basic.selector.as_ref();
                let selects = selects.map(|own| (own.set_up(&mut searches), targeting(basic)));
                let id = abilities.index(own);
                // UnitMode.OnInit does it for every mode, so that the last one decides (2BCA558).
                abilities.values[id].selects = selects;
                Some(AbilityId(id))
            };
            let attack = mode.attack.map(|(path, mut data)| {
                data.attack.scale(scale);
                (path, data)
            });
            let attack = ability(attack, &slots.attack);
            let combat = ability(mode.combat, &slots.combat);
            let trigger = slots.trigger.as_ref().map(|own| own.set_up(&mut searches));
            let attack = attack.zip(trigger);
            if let (Some((_, trigger)), Some(slot)) = (attack, &slots.attack) {
                searches.resets.push((trigger, targeting(&slot.basic)));
                if slots.follows && slot.basic.selector.is_none() {
                    searches.follows.push(trigger);
                }
            }
            Ok(Mode { combat, attack })
        };
        let first = self.slots_of(log, key, 0, character);
        let (graphic, body, left) = self.stand(log, key)?;
        let mut slots = vec![Ok(add(log, 0, graphic, first?)?)];
        for index in 1..modes.len() {
            let mode = Log::load(|log| {
                let slots = self.slots_of(log, key, index, character)?;
                add(log, index, graphic, slots)
            });
            slots.push(mode.map_err(|error| Refusal(Arc::new(error))));
        }
        let modes = modes.iter().zip(slots);
        Ok(Combat {
            body,
            modes: modes
                .map(|(mode, slots)| ModeEntry {
                    path_id: mode.path_id,
                    slots,
                })
                .collect(),
            abilities: abilities.values,
            searches: Arc::new(searches),
            default_mode: 0,
            strike: None,
            commons: Vec::new(),
            left,
        })
    }

    /// Every component and resource that `mode` lacks for a run.
    pub(in crate::stage) fn check_mode(
        &self,
        key: &str,
        mode: usize,
        character: bool,
    ) -> std::result::Result<(), LoadError> {
        Log::load(|log| {
            let slots = self.slots_of(log, key, mode, character);
            let (graphic, ..) = self.stand(log, key)?;
            self.loaded(log, key, mode, graphic, slots?)?;
            if !character {
                self.enemy(log, key)?;
            }
            Ok(())
        })
    }

    /// The node the unit draws under, how it can be hit, and whether it starts facing left.
    fn stand(&self, log: &Log, key: &str) -> Checked<(&Graphic, Body, bool)> {
        let f = &self.fighters[key];
        let graphic = f.graphic.as_ref().ok_or_else(|| {
            let rule = Abilities("require this node, or FaceSwitcher in the skin");
            self.reject(log, key, "Graphic", rule)
        });
        let hit = f.animations.hit.ok_or_else(|| {
            let rule = Projectiles("require one constant hit mount point in the bake record");
            self.bake_error(log, key, "mountPoints", rule)
        });
        let graphic = graphic?;
        let facing = f.facing.as_ref().expect("read with the graphic");
        let facing = facing.as_ref();
        let facing = facing.map_err(|broken| self.broken(log, key, "", broken))?;
        let body = Body {
            radius: f.radius,
            graphic: *graphic,
            half_turn: facing.half_turn,
            hit: hit?,
        };
        Ok((graphic, body, facing.left))
    }

    /// The slots of `mode`, if a run casts from them.
    fn slots_of(&self, log: &Log, key: &str, mode: usize, character: bool) -> Checked<&Slots> {
        if !character {
            return self.check_combat(log, key, mode);
        }
        let valid = self.check_operator(log, key);
        let slots = self.check_combat(log, key, mode)?;
        self.judge(log, key, "", |f| {
            // With any _combat, _attack included, an operator that blocks enters COMBAT
            // (2B7390C-1C), a state that is not modelled.
            let field = format!("_modes[{mode}]._combat");
            let rule = Abilities("require an empty slot on an operator");
            f.check(slots.combat.is_none(), &field, rule);
            let rule = Abilities("require an Attack ability");
            f.check(slots.attack.is_some(), "_attack", rule);
            Ok(())
        })?;
        valid?;
        Ok(slots)
    }

    /// The components that `slots`, those of `mode`, refer to.
    fn loaded(
        &self,
        log: &Log,
        key: &str,
        mode: usize,
        graphic: &Graphic,
        slots: &Slots,
    ) -> Checked<Loaded> {
        let f = &self.fighters[key];
        let hits = (Fp::from(1), &Arc::default());
        let ability = |used: &Option<Slotted>| {
            let read = |used: &Slotted| {
                let data = self.ability(log, key, graphic, used.slot, &used.basic, hits)?;
                Ok((used.path_id, data))
            };
            used.as_ref().map(read).transpose()
        };
        let (attack, combat) = (ability(&slots.attack), ability(&slots.combat));
        let path = format!("_modes[{mode}].");
        let hook = slots.hook.as_ref();
        let hook = hook.map_err(|broken| self.broken(log, key, &path, broken))?;
        let common = || self.actives(key).iter().filter_map(ActivePrefab::animation);
        if !slots.keeps(slots.basics().flat_map(Basic::keys).chain(common())) {
            let field = format!("{path}_animatorHooker");
            self.reject(log, key, &field, Abilities(HOOKED));
        }
        let plays = |key| hook.play(key);
        let silent = slots.basics().all(|b| matches!(b.play, Ok(None)));
        self.judge_clips(log, key, "", |faults| {
            if silent {
                f.animations.check_idle(faults, plays("Idle"));
            } else {
                // A switch of modes plays one of the next after one of the last.
                let modes = f.modes[..=mode].iter().flatten();
                let keys = modes.flat_map(Slots::keys).chain(common());
                f.animations.check_mixes(faults, keys);
                f.animations
                    .check_replacements(faults, f.class.is_some(), plays);
            }
        })?;
        Ok(Loaded {
            attack: attack?,
            combat: combat?,
        })
    }

    /// `basic` as the unit `key` casts it. Its hits have `scale` times the attack and put `buffs` on
    /// their targets.
    fn ability(
        &self,
        log: &Log,
        key: &str,
        graphic: &Graphic,
        slot: &str,
        basic: &Basic,
        (scale, buffs): (Fp, &Arc<[HitBuff]>),
    ) -> Checked<AbilityData> {
        let animations = &self.fighters[key].animations;
        let path = format!("{slot}.");
        self.judge_clips(log, key, &path, |f| basic.check_play(f, animations))?;
        let clip = |animation: &str| self.clip(log, key, graphic, basic, animation, (scale, buffs));
        let play = basic.play.as_ref().ok().and_then(Option::as_ref);
        let attack = if let Some(play) = play {
            let (first, cap) = (clip(&play.first), play.cap);
            match &play.next {
                None => Attack::Own {
                    clip: first?,
                    cap,
                    timed: basic.timed,
                    instant: false,
                },
                Some(next) => {
                    let next = clip(next);
                    Attack::NoPre {
                        first: first?,
                        next: next?,
                        cap,
                        ends: !play.end.is_empty(),
                    }
                }
            }
        } else if let Class::Heal = basic.class {
            Attack::Instant(Content {
                damage: DamageType::Heal,
                base: Base::TargetMaxHp,
                scale,
                buffs: buffs.clone(),
            })
        } else {
            Attack::NoClip
        };
        Ok(AbilityData {
            name: None,
            attack,
            interrupt_on_detach: basic.interrupt_on_detach,
            end_anim: basic.end.as_ref().is_ok_and(|end| !end.is_empty()),
            escape: basic.escape,
            selects: None,
            at_event: basic.at_event,
            after: Arc::new([]),
        })
    }

    /// Adds the attack of a skill, as the operator `key` casts it, to its `combat`. Its hits put
    /// `buffs` on their targets, and it resets its selector and its trigger with this board and `range`.
    pub(in crate::stage) fn skill_attack(
        &self,
        log: &Log,
        key: &str,
        (skill, scale): (&str, Fp),
        buffs: Vec<HitBuff>,
        (board, range): (Arc<Blackboard>, RangeOptions),
        combat: &mut Combat,
    ) -> Checked<Casting> {
        let attack = self.skill(skill).and_then(SkillPrefab::attack);
        let attack = attack.expect("a loaded skill that attacks has its prefab");
        let plays = self.check_plays(log, key, &[&attack.basic]);
        let (graphic, ..) = self.stand(log, key)?;
        plays?;
        let buffs = buffs.into();
        let data = self.ability(log, key, graphic, skill, &attack.basic, (scale, &buffs));
        let f = &self.fighters[key];
        let runs = f.modes.iter().zip(&combat.modes);
        let runs =
            runs.filter_map(|(slots, mode)| slots.as_ref().ok().filter(|_| mode.slots.is_ok()));
        self.judge(log, key, "", |faults| {
            let kept = runs.clone().all(|slots| slots.keeps(attack.basic.keys()));
            faults.check(kept, "_animatorHooker", Abilities(HOOKED));
            let common = self.actives(key).iter().filter_map(ActivePrefab::animation);
            let keys = runs.flat_map(Slots::keys).chain(common);
            let keys = keys.chain(attack.basic.keys());
            f.animations.check_mixes(faults, keys);
            Ok(())
        })?;
        let mut data = data?;
        let searches = Arc::make_mut(&mut combat.searches);
        let targeting = Arc::new(Targeting {
            board,
            purpose: attack.basic.purpose(),
            range,
        });
        let selects = attack.basic.selector.as_ref();
        data.selects = selects.map(|own| (own.set_up(searches), targeting.clone()));
        let ability = AbilityId(combat.abilities.len());
        combat.abilities.push(data);
        let mut trigger = |own: &Option<TriggerPrefab>| {
            let trigger = own.as_ref()?.set_up(searches);
            searches.resets.push((trigger, targeting.clone()));
            Some(trigger)
        };
        Ok(match &attack.start {
            Start::Replace(own) => {
                let trigger = trigger(own);
                Casting::Attack(Replacement { ability, trigger })
            }
            &Start::Cast {
                enters,
                trigger: ref own,
                searches,
                needs,
            } => {
                combat.strike = Some(ability);
                Casting::Strike {
                    enters,
                    trigger: trigger(own),
                    searches,
                    needs,
                }
            }
        })
    }

    /// Whether `mode` plays each event before its end animation at this `attack_time`. Nothing scales
    /// the hits of an enemy.
    pub(in crate::stage) fn check_end(
        &self,
        log: &Log,
        key: &str,
        mode: &Loaded,
        attack_time: Fp,
    ) -> Checked<Fp> {
        self.judge(log, key, "", |f| {
            for (slot, ability) in [("_attack", &mode.attack), ("_combat", &mode.combat)] {
                let mut ability = ability.iter();
                let late = ability.any(|(_, a)| a.attack.ends_before_event(attack_time));
                let rule = "require OnAttack before the end animation starts at this attack time";
                f.check(!late, &format!("{slot}._endAnim"), Abilities(rule));
            }
            Ok(Fp::from(1))
        })
    }

    fn missing_bake(&self, log: &Log, key: &str) -> Option<Reported> {
        let rule = Data("require this bake record");
        let missing = self.fighters[key].animations.faces.is_none();
        missing.then(|| self.reject(log, key, "BakeMuzzleData", rule))
    }

    /// Names the bake record if it is missing, else the `field` it fails to provide.
    fn bake_error(&self, log: &Log, key: &str, field: &str, rule: Rule) -> Reported {
        let missing = self.missing_bake(log, key);
        missing.unwrap_or_else(|| self.reject(log, key, field, rule))
    }

    /// Reports the SkeletonDataAssets that the unit or its default skin refers to without a record.
    pub(super) fn missing_skeletons(&self, log: &Log, key: &str) -> Option<Reported> {
        let rule = Data("require this SkeletonDataAsset");
        let skeletons = self.fighters[key].skeletons.iter();
        let missing = skeletons.filter(|s| s.start.is_none());
        missing.fold(None, |_, s| Some(self.reject(log, key, &s.path, rule)))
    }

    /// Reports every animation resource the unit refers to that has no record.
    pub(in crate::stage) fn missing_animation(&self, log: &Log, key: &str) {
        self.missing_skeletons(log, key);
        self.missing_bake(log, key);
    }

    /// What `basic` plays and launches under one animation key, which [`Self::check_combat`] admits.
    fn clip(
        &self,
        log: &Log,
        key: &str,
        graphic: &Graphic,
        basic: &Basic,
        animation: &str,
        (scale, buffs): (Fp, &Arc<[HitBuff]>),
    ) -> Checked<Clip> {
        let animations = &self.fighters[key].animations;
        let clip = self.played(log, key, animation)?;
        let content = |damage, base| Content {
            damage,
            base,
            scale,
            buffs: buffs.clone(),
        };
        let shot = |launch: Launch| -> Checked<_> {
            let flight = self.flight(log, key, launch.key);
            let faces = animations.muzzles(clip).ok_or_else(|| {
                let rule = Data("require a muzzle mount point per face in the bake record");
                self.bake_error(log, key, &format!("{animation}.mountPoints"), rule)
            });
            let ((speed, arc, lifetime), faces) = (flight?, faces?);
            let graphic = *graphic;
            Ok(Shot {
                key: launch.key,
                speed,
                lifetime,
                arc,
                content: content(launch.damage, launch.base),
                muzzle: Arc::new(Muzzle { graphic, faces }),
            })
        };
        let hit = match (basic.class, basic.projectile) {
            // Its event has no actions (3015D18, 3015C98).
            (Class::EmptyAnimatedAbility, _) => Ok(None),
            (_, Some(launch)) => shot(launch).map(|shot| Some(Hit::Shot(shot))),
            (Class::Heal, None) => Ok(Some(Hit::Strike(content(DamageType::Heal, Base::Current)))),
            (_, None) => Ok(Some(Hit::Strike(content(
                DamageType::Physical,
                Base::Current,
            )))),
        };
        let duration = self.duration(log, key, animation, clip);
        Ok(Clip {
            event: self.event(log, key, clip)?,
            duration: duration?,
            front: clip.front(),
            hit: hit?,
        })
    }

    /// The clip of an ability that plays `animation`.
    fn played(&self, log: &Log, key: &str, animation: &str) -> Checked<&ClipData> {
        let plays = self.fighters[key].animations.plays(animation);
        let plays = plays.filter(|&(_, plain)| plain);
        let rule = Abilities("require one _animations row without loop at speed 1");
        let missing = || self.reject(log, key, animation, rule);
        plays.map(|(clip, _)| clip).ok_or_else(missing)
    }

    /// How long the clip Die of an enemy with `_useSpecificDeadAnim` runs, which is then how long it stays
    /// an object. `None` without the animation, which leaves the delay alone (2B93024).
    pub(in crate::stage) fn die_time(&self, log: &Log, key: &str) -> Checked<Option<f32>> {
        const DIE: &str = "Die";
        if !self.fighters[key].animations.has(DIE) {
            return Ok(None);
        }
        let clip = self.played(log, key, DIE)?;
        self.duration(log, key, DIE, clip).map(Some)
    }

    fn duration(&self, log: &Log, key: &str, animation: &str, clip: &ClipData) -> Checked<f32> {
        clip.duration.ok_or_else(|| {
            let missing = self.missing_skeletons(log, key);
            missing.unwrap_or_else(|| {
                let rule = "require this clip in the unit's own SkeletonDataAsset";
                self.reject(log, key, &format!("{animation}.duration"), Abilities(rule))
            })
        })
    }

    fn event(&self, log: &Log, key: &str, clip: &ClipData) -> Checked<f32> {
        clip.event.ok_or_else(|| {
            let missing = self.missing_bake(log, key);
            missing.expect("an admitted clip of a bake record has its event")
        })
    }

    /// What an AnimatedActionToOwnerAbility of the operator `key` does, whose event puts `buffs` on it.
    /// Without an event in its clip that comes once the wait for it has run out (100-p57-k, seq
    /// 169902-172978).
    pub(in crate::stage) fn action(
        &self,
        log: &Log,
        key: &str,
        (animation, cap, instant): (&str, f32, bool),
        buffs: Arc<[AbilityBuff]>,
    ) -> Checked<Attack> {
        let animations = &self.fighters[key].animations;
        let clip = self.played(log, key, animation)?;
        let duration = self.duration(log, key, animation, clip);
        let event = if animations.eventless(animation) {
            f32::INFINITY
        } else {
            self.judge(log, key, "", |f| {
                animations.check(f, animation);
                Ok(())
            })?;
            self.event(log, key, clip)?
        };
        Ok(Attack::Own {
            clip: Clip {
                duration: duration?,
                event,
                hit: Some(Hit::Buffs(buffs)),
                front: clip.front(),
            },
            cap,
            timed: true,
            instant,
        })
    }
}
