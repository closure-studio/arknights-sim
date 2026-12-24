use super::animation::{Animations, ClipData, STATES};
use super::common::CAST;
use super::search::search;
use super::skill::{Start, at};
use super::talent::{PASSIVE, trait_buffs};
use super::*;
use crate::engine::{Fp, Panel};
use crate::entity::{
    AbilityData, AbilityId, Attack, Base, Body, Casting, Clip, Combat, Content, DamageType,
    Graphic, Hit, HitBuff, Mode, ModeEntry, Muzzle, Parabola, Reach, Refusal, Replacement, Rules,
    Selector, Shot, TriggerId,
};
use crate::stage::skill::Hits;
use crate::stage::talent::Passive;
use std::sync::Arc;

pub(super) type Problem = (&'static str, &'static str);

/// The entry of the board that the hits of an attack multiply the attack with (3018F0C).
pub(in crate::stage) const ATK_SCALE: &str = "atk_scale";

/// The speed, the arc and the lifetime of a projectile.
pub(super) type Flight = std::result::Result<(f32, Option<Parabola>, Fp), Broken>;
#[derive(Default)]
pub(super) struct FighterData {
    /// Its root is a [Kind::BasicCharacter], which every operator requires.
    pub(super) basic: bool,
    /// What share of its price a withdrawal gives back.
    refund: f32,
    /// `buildableType` and `_occupiedRemainingCharacterCnt` of an operator.
    deployment: (i32, bool),
    invalid: Option<(String, &'static str)>,
    radius: f32,
    modes: Vec<std::result::Result<Slots, (String, &'static str)>>,
    /// One for each talent of the graph; empty for an enemy.
    pub(super) talents: Vec<std::result::Result<TalentPrefab, Broken>>,
    /// The buffs of the `_commonAbilities` of an operator.
    pub(super) commons: Vec<PassivePrefab>,
    /// Those of them that a node of a buff casts, each group before its children.
    pub(super) actives: Vec<ActivePrefab>,
    /// Those of its `_traitAbility`.
    pub(super) trait_buffs: Vec<PassivePrefab>,
    graphic: Option<Graphic>,
    holder_tilt: Option<(f32, f32)>,
    facing: Option<std::result::Result<Facing, Problem>>,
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
    hook: std::result::Result<Hook, Problem>,
}
/// The keys that the `_animatorHooker` of a mode replaces while the mode is current (2BC4B08), each with
/// what the unit plays in its place, once for each request (26F2320-98). It is empty without one.
#[derive(Default)]
struct Hook(Vec<[String; 2]>);
impl Hook {
    fn read(h: &Hierarchy<'_>, mode: &Slot<'_, '_>) -> std::result::Result<Self, Problem> {
        let own = "_animatorHooker";
        let rule = "require null or a SimpleUnitAnimatorHooker that only replaces keys";
        let broken = || (own, rule);
        let hooker = mode.value(own).and_then(|hooker| hooker[1].as_i64());
        let id = hooker.ok_or_else(broken)?;
        if id == 0 {
            return Ok(Self::default());
        }
        let hooker = h.ids.get(&id).map(|id| &h.components[id]);
        let hooker = hooker.filter(|c| c.name == "Torappu.Battle.SimpleUnitAnimatorHooker");
        let hooker = &hooker.ok_or_else(broken)?.data;
        let unset = hooker.unset(&["_excludeAnimKeys", "_disableSwitchSettings"]);
        unset.map_err(|_| broken())?;
        let pairs = hooker.get("_replaceAnimPairs").map_err(|_| broken())?;
        let pairs = pairs.elements().map_err(|_| broken())?;
        let text = |pair: &Slot<'_, '_>, name| Some(pair.value(name)?.as_str()?.to_owned());
        let pairs = pairs.map(|p| Some([text(&p, "fromAnimKey")?, text(&p, "toAnimKey")?]));
        Ok(Self(pairs.collect::<Option<_>>().ok_or_else(broken)?))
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
    search: Option<(i64, Rules)>,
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
    play: std::result::Result<Option<Play>, Problem>,
    interrupt_on_detach: bool,
    /// `_endAnimKey`; empty for none.
    end: std::result::Result<String, Problem>,
    escape: Fp,
    projectile: Option<Launch>,
    /// `_selector`, with which it chooses its targets itself (`_selectTargetSource` FROM_OWNER).
    pub(super) selector: Option<i64>,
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
    pub(super) fn zeroes(&self, fields: &[&'static str]) -> std::result::Result<(), Problem> {
        for &name in fields {
            if self.bits(name).ok() != Some(0) {
                return Err((name, "require zero"));
            }
        }
        Ok(())
    }
    pub(super) fn on(&self, name: &'static str) -> std::result::Result<bool, Problem> {
        match self.flag(name) {
            Ok(flag @ 0..=1) => Ok(flag == 1),
            _ => Err((name, "require 0 or 1")),
        }
    }
    pub(super) fn seconds(&self, name: &'static str) -> std::result::Result<Fp, Problem> {
        let time = self.bits(name).ok().map(f32::from_bits);
        let time = time.filter(|v| (0.0..2147483648.).contains(v));
        let rule = "require nonnegative FP-representable seconds";
        time.map(Fp::from_float).ok_or((name, rule))
    }
    /// Whether each is an empty string or list, or a null reference.
    pub(super) fn unset(&self, fields: &[&'static str]) -> std::result::Result<(), Problem> {
        for &name in fields {
            let unset = self.get(name).is_ok_and(|s| match s.pointer() {
                Ok((_, id)) => id == 0,
                Err(_) => *s.field.value == "" || s.field.array().is_ok_and(|list| list.is_empty()),
            });
            if !unset {
                return Err((name, "require none"));
            }
        }
        Ok(())
    }
    pub(super) fn text(
        &self,
        name: &'static str,
        text: &str,
        rule: &'static str,
    ) -> std::result::Result<(), Problem> {
        let same = self.value(name).is_some_and(|v| *v == text);
        same.then_some(()).ok_or((name, rule))
    }
    pub(super) fn flags(&self, fields: &[(&'static str, i32)]) -> std::result::Result<(), Problem> {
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
                        15 => "require 15",
                        -1 => "require default (-1)",
                        _ => "require the exact integer flag value specified for this field",
                    },
                ));
            }
        }
        Ok(())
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
pub(super) fn flight(h: &Hierarchy<'_>) -> Flight {
    let own = at("");
    let mut components = h.components.values();
    let p = components.find(|c| c.name.ends_with(".SimpleProjectile"));
    let p = &p
        .ok_or_else(|| own(("projectile", "require SimpleProjectile")))?
        .data;
    p.zeroes(&["_randomDelayToBorn"]).map_err(&own)?;
    p.flags(&[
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
    ])
    .map_err(&own)?;
    let lifetime = p.seconds("_lifeTime").map_err(&own)?;
    let controller = p.get("_actionController");
    let controller = controller.map_err(|_| own(("_actionController", "require an object")))?;
    let path = at("_actionController.");
    controller.flags(ACTION_CONTROLLER).map_err(&path)?;
    controller.unset(&["_extraBuffsInTheEnd"]).map_err(&path)?;
    let (speed, arc) = movement(h).map_err(own)?;
    Ok((speed, arc, lifetime))
}

fn movement(h: &Hierarchy<'_>) -> std::result::Result<(f32, Option<Parabola>), Problem> {
    let m = h
        .components
        .values()
        .find(|c| c.name.ends_with("Movement"))
        .ok_or(("movement", "require ParacurveMovement or AdvancedMovement"))?;
    let d = &m.data;
    d.zeroes(&["_onlyReachedInTime"])?;
    d.flags(&[
        // It reaches its end when the lifetime of the projectile is over too (29DD6BC-EC).
        ("_forceReachedWhenTimeup", 1),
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

pub(super) fn cap(d: &Slot<'_, '_>) -> std::result::Result<f32, Problem> {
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
        silent: bool,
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
            if silent && key.as_deref() == Some("") {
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
        // No operator casts with an end animation then, so the buff of its skill may change the attack
        // time, which `add_buff` refuses with one.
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
    pub(super) fn read(
        h: &Hierarchy<'_>,
        c: &Component<'_>,
        class: Class,
        owner: Owner,
    ) -> std::result::Result<Self, Problem> {
        let d = &c.data;
        let itself = owner == Owner::Cast && matches!(class, Class::Heal);
        let skill = owner == Owner::Cast && !itself;
        let timed = skill && d.flags(&[("_timeMode", 1)]).is_ok();
        let attacks = matches!(class, Class::MeleeAttack | Class::RangedAttack);
        // Without a selector of its own a basic attack has no other target when its event comes.
        let at_event = attacks
            && owner == Owner::Character
            && d.value("_selector").is_some_and(|s| s[1] != 0)
            && d.flags(&[("_selectTargetTiming", 1)]).is_ok();
        let aimed = skill && d.flags(&[("_allowNoTarget", 0)]).is_ok();
        // Without a target it turns nowhere (306B4D8).
        if !skill || aimed {
            d.flags(&[("_faceToTarget", i32::from(!itself))])?;
        }
        d.flags(&[
            ("_timeMode", i32::from(timed)),
            ("_faceToDefault", 0),
            ("_faceToFront", 0),
            ("_forceFaceToDirection", 0),
            ("_faceToFirstCastTarget", 0),
            ("_ignoreIfOwnerDead", 0),
            ("_waitForAttackEvent", i32::from(!itself)),
            ("_resetCdStrategy", 1),
            ("_selectTargetTiming", i32::from(skill || at_event)),
            ("_interuptIfTargetDead", 0),
            ("_allowNoTarget", i32::from(skill && !aimed)),
            ("_alwaysIncludeTarget", 1),
        ])?;
        d.zeroes(&["_cooldown"])?;
        // Those of the attack of a skill are read with it.
        if !(attacks && matches!(owner, Owner::Skill | Owner::Cast)) {
            no_active_buffs(d)?;
        }
        let selector = d.value("_selector").and_then(|s| s[1].as_i64());
        let selector = selector.ok_or(("_selector", "require a reference"))?;
        // It searches again for the cast (2694514).
        let owns = attacks && matches!(owner, Owner::Character | Owner::Cast) || itself;
        let owns = owns && selector != 0;
        let selector = owns.then_some(selector);
        if selector.is_none() && d.value("_selector").is_none_or(|s| s[1] != 0) {
            return Err(("_selector", "require null"));
        }
        let source = if owns { 1 } else { 2 };
        // Of several problems, one of these comes after those of the class's own fields and before
        // those of its hit.
        let shared = cap(d).and_then(|cap| Ok((cap, d.on("_interruptAbilityOnDetach")?)));
        let mut escape = Fp::from(0);
        let projectile = match class {
            Class::MeleeAttack => {
                attack(d, source, owner)?;
                shared?;
                d.flags(&[("_damageType", 1)])?;
                None
            }
            Class::RangedAttack => {
                attack(d, source, owner)?;
                shared?;
                Some(ranged(d, owner)?)
            }
            Class::RangedHeal | Class::Heal => {
                d.flags(&[
                    ("_selectTargetSource", source),
                    ("_isCont", 0),
                    ("_isHpRatio", i32::from(itself)),
                    ("_hasNoActionNode", 0),
                    ("_ignoreHealFree", 0),
                    ("_applyEPHeal", 0),
                    ("_applyHealScaleToEPHealScale", 0),
                ])?;
                // A cast that waits for its event never reads `_preDelay` (306EE8C-EEA0).
                if itself {
                    d.zeroes(&["_preDelay"])?;
                    d.text("_animKey", "", "require empty without _waitForAttackEvent")?;
                }
                escape = d.seconds("_escapeTime")?;
                shared?;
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
                let shot = || projectile(d, &[], known, rule);
                launches.then(shot).transpose()?
            }
            Class::EmptyAnimatedAbility => {
                d.zeroes(&["_escapeTime", "_preDelay"])?;
                // Without a selector both sources leave only the input target (2694688).
                let source = d.value("_selectTargetSource");
                if !source.is_some_and(|s| *s == 1 || *s == 2) {
                    return Err(("_selectTargetSource", "require 1 or 2"));
                }
                None
            }
        };
        let (own_cap, interrupt_on_detach) = shared?;
        let silent = itself || matches!(class, Class::EmptyAnimatedAbility);
        Ok(Self {
            class,
            play: Play::read(h, c, silent, owner != Owner::Enemy, own_cap),
            interrupt_on_detach,
            end: end_key(d),
            escape,
            projectile,
            selector,
            timed,
            at_event,
            aimed,
        })
    }

    /// The animation keys that it plays.
    fn keys(&self) -> impl Iterator<Item = &str> {
        let play = self.play.as_ref().ok().and_then(Option::as_ref);
        let play = play.map(|play| [Some(&play.first), play.next.as_ref(), Some(&play.end)]);
        let keys = play.into_iter().flatten().flatten();
        keys.chain(self.end.as_ref().ok()).map(String::as_str)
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
}

/// The fields that MeleeAttack and RangedAttack share. That of a CastSkill may have a `_preDelay`: a
/// cast that waits for its event never reads it (306EE8C-EEA0). Nothing gives an enemy a board, whose
/// key would matter.
fn attack(d: &Slot<'_, '_>, source: i32, owner: Owner) -> std::result::Result<(), Problem> {
    d.flags(&[
        ("_attackType", 1),
        ("_elementDamageType", 0),
        ("_selectTargetSource", source),
        ("_extraDamageType", 0),
        ("_useDynamicAttackType", 0),
    ])?;
    d.zeroes(&["_escapeTime", "_epDamageRatio"])?;
    if owner != Owner::Cast {
        d.zeroes(&["_preDelay"])?;
    }
    if owner != Owner::Enemy {
        d.text("_atkScaleKey", ATK_SCALE, "require atk_scale")?;
    }
    if d.bits("_atkScale").ok() != Some(1f32.to_bits()) {
        return Err(("_atkScale", "require 1"));
    }
    Ok(())
}

/// The projectile of a RangedAttack.
fn ranged(d: &Slot<'_, '_>, owner: Owner) -> std::result::Result<Launch, Problem> {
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
    ];
    let mut launch = projectile(d, &fields, known, rule)?;
    match &mut launch.base {
        Base::Launch { sourced } => *sourced = d.on("_transferSource")?,
        // Nothing asks for it then (3035674).
        _ => d.flags(&[("_transferSource", 0)])?,
    }
    let arts = launch.damage == DamageType::Arts;
    d.flags(&[("_damageType", if arts { 2 } else { 1 })])?;
    Ok(launch)
}

/// The one of `known` that an ability launches, which also needs these `fields`.
fn projectile(
    d: &Slot<'_, '_>,
    fields: &[(&'static str, i32)],
    known: &[(&'static str, DamageType)],
    rule: &'static str,
) -> std::result::Result<Launch, Problem> {
    d.flags(&[("_mountPointType", 2)])?;
    let base = if d.on("_useCachedAtkOnly")? {
        Base::Launch { sourced: true }
    } else {
        Base::Current
    };
    d.flags(fields)?;
    let key = d.value("_projectileKey").and_then(Value::as_str);
    let found = known.iter().find(|&&(k, _)| Some(k) == key);
    let &(key, damage) = found.ok_or(("_projectileKey", rule))?;
    Ok(Launch { key, damage, base })
}

/// Whether the components on `node` awake before UnitMode.OnInit (2BCA558) uses what Awake has
/// bound: the selector of a trigger (2B497CC, read at 2B480A8), the range of a selector (2B18FF4)
/// and the behaviours of an ability (2695598, read at 2687674). The root spawns active, but the
/// current mode is switched on only after that (2BCA4F4).
pub(super) fn awakes(h: &Hierarchy<'_>, node: usize) -> std::result::Result<(), Problem> {
    let awakes = h.chain(node).all(|n| n == 0 || h.nodes[n].active);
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
    if others.any(|other| other != own && h.chain(node).any(|n| n == other)) {
        let rule = "require it outside the objects of other modes, which are off then";
        return Err(("m_IsActive", rule));
    }
    Ok(())
}

/// The buffs that a PassiveBuffAbility in `_commonAbilities` puts on its operator, with an empty board
/// (94-p56c battle 4, seq 2528627-2528653). None changes an attribute: in native they come before the
/// first HP, and in a run after it.
fn common(
    h: &Hierarchy<'_>,
    ability: &Component<'_>,
) -> std::result::Result<Vec<PassivePrefab>, Problem> {
    awakes(h, ability.owner)?;
    talent::basic(ability)?;
    let list = |_| ("_buffs", "require a list");
    let buffs = ability.data.get("_buffs").map_err(list)?;
    let passive = |d: Slot<'_, '_>| {
        let passive = PassivePrefab::passive(&d, None)?;
        d.text("templateKey", "empty", "require empty on a common ability")?;
        d.flags(&[("independentCharacterSource", 0)])?;
        if !passive.buff.modifiers.is_empty() {
            let rule = "require none on a common ability";
            return Err(("attributes.attributeModifiers", rule));
        }
        Ok(passive)
    };
    buffs.elements().map_err(list)?.map(passive).collect()
}

const HOOKED: Problem = (
    "_animatorHooker",
    "require one that replaces no key of an ability, which a mode without it could share",
);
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
                    return Err((
                        format!("{slot} {class}"),
                        "require MeleeAttack, RangedAttack, EmptyAnimatedAbility as Combat, or Heal or RangedHeal as Attack of an operator",
                    ));
                }
            };
            let owner = if character {
                Owner::Character
            } else {
                Owner::Enemy
            };
            awakes(h, c.owner)
                .and_then(|()| casts(h, c.owner, modes, mode.path_id))
                .map_err(at)?;
            Ok(Some(Slotted {
                slot,
                path_id: a.path_id,
                basic: Basic::read(h, c, class, owner).map_err(at)?,
            }))
        };
        let combat = read("_combat", &mode.combat)?;
        let attack = read("_attack", &mode.attack)?;
        let search = attack
            .as_ref()
            .map(|a| {
                let Basic {
                    class, selector, ..
                } = a.basic;
                search(h, mode.trigger.as_ref(), character, class, selector)
            })
            .transpose()
            .map_err(|(field, rule)| (format!("_attackTrigger.{field}"), rule))?;
        if let Some(ability) = mode.general.first() {
            return Err((idle("_generalAbilities", ability), IDLE));
        }
        let hook = Hook::read(h, &h.components[&h.ids[&mode.path_id]].data);
        Ok(Self {
            combat,
            attack,
            search,
            hook,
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

/// How the animator of a unit faces.
#[derive(Clone, Copy)]
struct Facing {
    /// The side FaceSwitcher.Reset (26A5B90) leaves the graphic on, right only for 1 (get_faceSign
    /// 26A4BFC); an enemy's route and an operator's deployment then turn it.
    left: bool,
    half_turn: Fp,
}
fn facing(h: &Hierarchy<'_>) -> std::result::Result<Facing, Problem> {
    let mut components = h.components.values();
    if let Some(unit) = components.find(|c| matches!(c.kind, Kind::Enemy(_))) {
        unit.data.flags(&[
            ("_dontSetEnemyFaceByCursorWhenBorn", 0),
            ("_useMoveDirAsFaceDir", 0),
            ("_isFixedRotation", 0),
        ])?;
    }
    let named = |name: &str| h.components.values().find(|c| c.name == name);
    let switcher = named("Torappu.Battle.FaceSwitcher");
    let switcher = &switcher
        .ok_or(("_faceSwitcher", "require a FaceSwitcher"))?
        .data;
    let side = switcher.value("_defaultLOrR");
    let time = switcher.bits("_switchTime").ok().map(f32::from_bits);
    let time = time.filter(|time| time.is_finite() && *time > 0.);
    if let Some(animator) = named("Torappu.Battle.SingleSpineAnimator") {
        let flags = [("_neverImmediatelyFaceSwitcher", 0)];
        animator.data.flags(&flags)?;
    }
    Ok(Facing {
        left: *side.ok_or(("_defaultLOrR", "require a side"))? != 1,
        half_turn: Fp::from_float(time.ok_or(("_switchTime", "require a positive time"))?)
            / Fp::from(2),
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
/// Not checked are the fields that native reads only under one that must be zero here:
/// `abilityName` (2BF0A5C-A94), `manuallyBuildableType` (2BEF178-90), `allowWalkEnemyInHostRange`
/// (2BEF3C4-E0), and in `overlapOptions` the lists, the professions and `_isAllConditionOR`
/// (2BF0734).
fn deployment(d: &Slot<'_, '_>) -> std::result::Result<(i32, bool), (String, &'static str)> {
    let place = "_occupiedRemainingCharacterCnt";
    let occupies = match d.flag(place) {
        Ok(flag @ (0 | 1)) => flag == 1,
        _ => return Err((place.into(), "require 0 or 1")),
    };
    let missing = |path: &str| (path.to_owned(), "require this record");
    let own = "_buildCondition";
    let condition = d.get(own).map_err(|_| missing(own))?;
    let at = |(field, rule): Problem| (format!("{own}.{field}"), rule);
    let flags = condition.flags(&[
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
    ]);
    flags.map_err(at)?;
    for name in ["tileKey", "extraLocateRange"] {
        let text = condition.text(name, "", "require an empty string");
        text.map_err(at)?;
    }
    let extra = "extraBuildConditionArray.SerializedState";
    let state = condition.get("extraBuildConditionArray").ok();
    let state = state.as_ref().and_then(|s| s.value("SerializedState"));
    // An empty array is skipped like none (2BEFDA8-DD8).
    if !state.is_some_and(|s| *s == "null" || *s == "[]") {
        return Err(at((extra, "require no extra condition")));
    }
    let options = "overlapOptions";
    let overlap = condition.get(options);
    let overlap = overlap.map_err(|_| missing(&format!("{own}.{options}")))?;
    let flags = overlap.flags(&[
        ("_verifySourceId", 0),
        ("_verifySourceProfession", 0),
        ("_overlapPriority", 0),
        ("_changeTargetGraphicColor", 0),
        ("_excludeSourceId", 0),
        ("_verifySourceTargetTokenRelationship", 0),
    ]);
    flags.map_err(|(field, rule)| (format!("{own}.{options}.{field}"), rule))?;
    let buildable = condition.value("buildableType").and_then(Value::as_i64);
    let buildable = buildable.filter(|mask| (1..=3).contains(mask));
    let rule = "require melee (1), ranged (2) or all (3)";
    let buildable = buildable.ok_or_else(|| at(("buildableType", rule)))?;
    Ok((buildable as i32, occupies))
}

impl FighterData {
    pub(super) fn unit(&mut self, h: &Hierarchy<'_>, graph: &Graph, character: bool) {
        if let Err((field, rule)) = self.body(h) {
            self.reject(&field, rule);
        }
        if graph.modes.is_empty() {
            self.reject("_modes", "require at least one mode");
        }
        for UnitAbility { field, ability } in &graph.abilities {
            let name = idle(field, ability);
            let component = &h.components[&h.ids[&ability.path_id]];
            let common = character && field.starts_with("_commonAbilities");
            if common && CAST.contains(&component.name) {
                if let Err((name, rule)) = ActivePrefab::read(h, component, None, &mut self.actives)
                {
                    self.reject(&format!("{field}.{name}"), rule);
                }
                continue;
            }
            if !character || ability.class != PASSIVE {
                self.reject(&name, IDLE);
                continue;
            }
            if field == "_traitAbility" {
                match trait_buffs(h, component) {
                    Ok(buffs) => self.trait_buffs = buffs,
                    Err((field, rule)) => self.reject(&format!("{name} {field}"), rule),
                }
            } else if common {
                match self::common(h, component) {
                    Ok(buffs) => self.commons.extend(buffs),
                    Err((name, rule)) => self.reject(&format!("{field}.{name}"), rule),
                }
            } else {
                self.reject(&name, IDLE);
            }
        }
        self.modes = graph
            .modes
            .iter()
            .map(|mode| Slots::read(h, &graph.modes, mode, character))
            .collect();
        if character {
            let talents = graph.talents.iter();
            let talents = talents.map(|talent| TalentPrefab::read(h, talent));
            self.talents = talents.collect();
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

    fn body(&mut self, h: &Hierarchy<'_>) -> std::result::Result<(), (String, &'static str)> {
        let own = |(field, rule): Problem| (field.to_owned(), rule);
        let mut root = h.components.values().filter(|c| c.owner == 0);
        let basic = root.find_map(|c| match c.kind {
            Kind::BasicCharacter(refund) => Some((c, refund)),
            _ => None,
        });
        if let Some((c, refund)) = basic {
            (self.basic, self.refund) = (true, refund);
            let flags = c.data.flags(&[
                ("_clearProjectileWhenDead", 0),
                ("_isFixedRotation", 0),
                ("_motionMode", 0),
                ("_blockMode", 0),
                ("_ignoreBlockMode", 0),
                ("_useSpecificDeadAnim", 0),
                // It lets a UnitDataFlowConfig change the skill row (2B5FD20-6C, 2A56E88).
                ("_preprocessData", 0),
            ]);
            flags.map_err(own)?;
            self.deployment = deployment(&c.data)?;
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
            .ok_or(("m_Radius", "require a positive root trigger radius"))
            .map_err(own)?;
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
        let node = h.nodes.iter().find(|n| n.name == name);
        if skin && node.is_some_and(|n| !rests(n.rotation)) {
            let rule = "require no rotation, or the known roll about z";
            self.reject("FaceSwitcher.m_LocalRotation", rule);
        }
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
        self.facing = Some(facing(h));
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
        self.check_plays(key, &slots.basics().collect::<Vec<_>>())?;
        Ok(slots)
    }

    /// Whether the resources of what `basics` launch and play do not contradict each other.
    fn check_plays(&self, key: &str, basics: &[&Basic]) -> Result<()> {
        for launch in basics.iter().filter_map(|b| b.projectile) {
            self.flight(key, launch.key)?;
        }
        let plays = basics.iter().filter_map(|b| b.play.as_ref().ok()?.as_ref());
        for animation in plays.flat_map(|p| std::iter::once(&p.first).chain(&p.next)) {
            let judged = self.fighters[key].animations.check(animation);
            judged.map_err(|(field, rule)| self.reject(key, &field, rule))?;
        }
        Ok(())
    }

    /// The mask of tiles an operator can be deployed on, and whether it takes a place. Only for one
    /// that [`Self::combat`] accepts.
    pub(in crate::stage) fn deployment(&self, key: &str) -> (i32, bool) {
        self.fighters[key].deployment
    }

    /// The share of its price that an operator which [`Self::combat`] accepts gives back.
    pub(in crate::stage) fn refund(&self, key: &str) -> f32 {
        self.fighters[key].refund
    }

    pub(in crate::stage) fn reject(&self, key: &str, field: &str, rule: &'static str) -> LoadError {
        unsupported(&self.manifest, &format!("{key}.{field}"), rule)
    }

    fn flight(&self, key: &str, projectile: &str) -> Result<(f32, Option<Parabola>, Fp)> {
        let missing = || self.reject(key, "_projectileKey", "require a projectile record");
        let shot = self.shots.get(projectile).ok_or_else(missing)?;
        let shot = shot
            .as_ref()
            .map_err(|(field, rule)| self.reject(key, field, rule));
        shot.copied()
    }

    /// All modes as a run with a squad executes them. A run starts in mode 0 and rejects the unit
    /// if it lacks something for it; for a later mode it keeps the reason. The trigger of a mode
    /// searches within its `reach`, which an enemy may lack. `admit` judges what depends on the
    /// unit's own settings, and returns what the hits of the `_attack` multiply the attack with.
    pub(in crate::stage) fn combat(
        &self,
        key: &str,
        character: bool,
        reach: impl Fn(usize) -> Option<Reach>,
        admit: impl Fn(usize, &Loaded) -> Result<Fp>,
    ) -> Result<Combat> {
        let modes = &self.graph(key)?.modes;
        let trigger = |i: usize| modes[i].trigger.as_ref().map(|t| t.path_id);
        for i in 1..modes.len() {
            // Native would search with the range of the mode that is set up last in all of them.
            if (0..i)
                .any(|j| trigger(i).is_some() && trigger(i) == trigger(j) && reach(i) != reach(j))
            {
                let field = format!("_modes[{i}]._attackTrigger");
                let rule = "require one range for the modes that share a trigger";
                return Err(self.reject(key, &field, rule));
            }
        }
        let mut abilities = Interned::default();
        let mut triggers = Interned::default();
        let mut add = |index, graphic, slots| -> Result<Mode> {
            let mode = self.read(key, index, graphic, slots)?;
            let scale = admit(index, &mode)?;
            let mut ability = |slot| AbilityId(abilities.index(slot));
            let scaled = |(path, mut data): (_, AbilityData)| {
                data.attack.scale(scale);
                (path, data)
            };
            let attack = mode.attack.map(scaled).map(&mut ability);
            let selector = |(path, rules)| {
                let rule = "require a positive radius for an _attack";
                let missing = || self.reject(key, "rangeRadius", rule);
                let reach = reach(index).ok_or_else(missing)?;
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
            triggers: triggers.values,
            default_mode: 0,
            strike: None,
            commons: Vec::new(),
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
        let facing = f.facing.expect("read with the graphic");
        let facing = facing.map_err(|(field, rule)| self.reject(key, field, rule))?;
        let body = Body {
            radius: f.radius,
            graphic: *graphic,
            half_turn: facing.half_turn,
            hit,
        };
        Ok((graphic, body, facing.left))
    }

    /// The slots of `mode`, if a run with a squad casts from them.
    fn slots_of(&self, key: &str, mode: usize, character: bool) -> Result<&Slots> {
        if !character {
            return self.check_combat(key, mode);
        }
        let slots = self.check_operator(key, mode)?;
        // With any _combat, _attack included, an operator that blocks enters COMBAT (2B7390C-1C),
        // a state that is not modelled.
        if slots.combat.is_some() {
            let field = format!("_modes[{mode}]._combat");
            return Err(self.reject(key, &field, "require an empty slot on an operator"));
        }
        if slots.attack.is_none() {
            return Err(self.reject(key, "_attack", "require an Attack ability"));
        }
        Ok(slots)
    }

    /// The components that `slots`, those of `mode`, refer to.
    fn read(&self, key: &str, mode: usize, graphic: &Graphic, slots: &Slots) -> Result<Loaded> {
        let f = &self.fighters[key];
        let one = Fp::from(1);
        let ability = |used: &Option<Slotted>| {
            let read = |used: &Slotted| {
                let none = &Arc::default();
                let data = self.ability(key, graphic, used.slot, &used.basic, one, none)?;
                Ok((used.path_id, data))
            };
            used.as_ref().map(read).transpose()
        };
        let loaded = Loaded {
            attack: ability(&slots.attack)?,
            combat: ability(&slots.combat)?,
            search: slots.search.clone(),
        };
        let own =
            |(field, rule): Problem| self.reject(key, &format!("_modes[{mode}].{field}"), rule);
        let hook = slots.hook.as_ref().map_err(|&problem| own(problem))?;
        let common = || self.actives(key).iter().filter_map(ActivePrefab::animation);
        if !slots.keeps(slots.basics().flat_map(Basic::keys).chain(common())) {
            return Err(own(HOOKED));
        }
        let plays = |key| hook.play(key);
        let silent = slots.basics().all(|b| matches!(b.play, Ok(None)));
        let problem = if silent {
            f.animations.check_idle(plays("Idle"))
        } else {
            // A switch of modes plays one of the next after one of the last.
            let modes = f.modes[..=mode].iter().flatten();
            let keys = modes.flat_map(Slots::keys).chain(common());
            let mixes = f.animations.check_mixes(keys);
            mixes.and_then(|()| f.animations.check_replacements(f.basic, plays))
        };
        problem.map_err(|(field, rule)| self.reject(key, field, rule))?;
        for used in [&slots.attack, &slots.combat].into_iter().flatten() {
            self.check_end_key(key, used.slot, &used.basic)?;
        }
        Ok(loaded)
    }

    fn check_end_key(&self, key: &str, slot: &str, basic: &Basic) -> Result<()> {
        let end = basic.end.as_ref().map_err(|&problem| problem);
        let animations = &self.fighters[key].animations;
        let end = end.and_then(|end| animations.check_end("_endAnimKey", end));
        end.map_err(|(field, rule)| self.reject(key, &format!("{slot}.{field}"), rule))
    }

    /// `basic` as the unit `key` casts it. Its hits have `scale` times the attack and put `buffs` on
    /// their targets.
    fn ability(
        &self,
        key: &str,
        graphic: &Graphic,
        slot: &str,
        basic: &Basic,
        scale: Fp,
        buffs: &Arc<[HitBuff]>,
    ) -> Result<AbilityData> {
        let clip = |animation: &str| self.clip(key, graphic, basic, animation, scale, buffs);
        let play = basic.play(&self.fighters[key].animations);
        let play =
            play.map_err(|(field, rule)| self.reject(key, &format!("{slot}.{field}"), rule))?;
        let attack = if let Some(play) = play {
            let (first, cap) = (clip(&play.first)?, play.cap);
            match &play.next {
                None => Attack::Own {
                    clip: first,
                    cap,
                    timed: basic.timed,
                    instant: false,
                },
                Some(next) => Attack::NoPre {
                    first,
                    next: clip(next)?,
                    cap,
                    ends: !play.end.is_empty(),
                },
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
            attack,
            interrupt_on_detach: basic.interrupt_on_detach,
            end_anim: basic.end.as_ref().is_ok_and(|end| !end.is_empty()),
            escape: basic.escape,
            at_event: basic.at_event,
            after: Arc::new([]),
        })
    }

    /// Adds the attack of a skill, as the operator `key` casts it, to its `combat`. Its hits put
    /// `buffs` on their targets, and a selector of its own searches within `reach`.
    pub(in crate::stage) fn skill_attack(
        &self,
        key: &str,
        skill: &str,
        scale: Fp,
        buffs: Hits,
        reach: Reach,
        combat: &mut Combat,
    ) -> Result<Casting> {
        let attack = self.skill(skill).and_then(SkillPrefab::attack);
        let attack = attack.expect("a loaded skill that attacks has its prefab");
        self.check_plays(key, &[&attack.basic])?;
        let (graphic, ..) = self.stand(key)?;
        let buffs = buffs.into_iter().map(|(hit, ..)| hit).collect();
        let data = self.ability(key, graphic, skill, &attack.basic, scale, &buffs)?;
        self.check_end_key(key, skill, &attack.basic)?;
        let f = &self.fighters[key];
        let runs = f.modes.iter().zip(&combat.modes);
        let runs =
            runs.filter_map(|(slots, mode)| slots.as_ref().ok().filter(|_| mode.slots.is_ok()));
        if runs.clone().any(|slots| !slots.keeps(attack.basic.keys())) {
            let (field, rule) = HOOKED;
            return Err(self.reject(key, field, rule));
        }
        let common = self.actives(key).iter().filter_map(ActivePrefab::animation);
        let keys = runs.flat_map(Slots::keys).chain(common);
        let keys = keys.chain(attack.basic.keys());
        let mixes = f.animations.check_mixes(keys);
        mixes.map_err(|(field, rule)| self.reject(key, field, rule))?;
        let ability = AbilityId(combat.abilities.len());
        combat.abilities.push(data);
        Ok(match attack.start.clone() {
            Start::Replace(search) => {
                let trigger = search.map(|rules| {
                    combat.triggers.push(Selector { rules, reach });
                    TriggerId(combat.triggers.len() - 1)
                });
                Casting::Attack(Replacement { ability, trigger })
            }
            Start::Cast { rules, aimed } => {
                combat.strike = Some(ability);
                let selector = rules.map(|rules| Selector { rules, reach });
                Casting::Strike { selector, aimed }
            }
        })
    }

    /// Whether `mode` plays each event before its end animation at the attack time of `panel`. Nothing
    /// scales the hits of an enemy.
    pub(in crate::stage) fn check_end(&self, key: &str, mode: &Loaded, panel: Panel) -> Result<Fp> {
        for (slot, ability) in [("_attack", &mode.attack), ("_combat", &mode.combat)] {
            if ability
                .as_ref()
                .is_some_and(|(_, a)| a.attack.ends_before_event(panel))
            {
                let rule = "require OnAttack before the end animation starts at this attack time";
                return Err(self.reject(key, &format!("{slot}._endAnim"), rule));
            }
        }
        Ok(Fp::from(1))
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
    fn clip(
        &self,
        key: &str,
        graphic: &Graphic,
        basic: &Basic,
        animation: &str,
        scale: Fp,
        buffs: &Arc<[HitBuff]>,
    ) -> Result<Clip> {
        let animations = &self.fighters[key].animations;
        let clip = self.played(key, animation)?;
        let content = |damage, base| Content {
            damage,
            base,
            scale,
            buffs: buffs.clone(),
        };
        let shot = |launch: Launch| -> Result<_> {
            let (speed, arc, lifetime) = self.flight(key, launch.key)?;
            let faces = animations.muzzles(clip).ok_or_else(|| {
                let rule = "require a muzzle mount point per face in the bake record";
                self.bake_error(key, &format!("{animation}.mountPoints"), rule)
            })?;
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
            (Class::EmptyAnimatedAbility, _) => None,
            (_, Some(launch)) => Some(Hit::Shot(shot(launch)?)),
            (Class::Heal, None) => Some(Hit::Strike(content(DamageType::Heal, Base::Current))),
            (_, None) => Some(Hit::Strike(content(DamageType::Physical, Base::Current))),
        };
        Ok(Clip {
            duration: self.duration(key, animation, clip)?,
            event: self.event(key, clip)?,
            front: clip.front(),
            hit,
        })
    }

    /// The clip of an ability that plays `animation`.
    fn played(&self, key: &str, animation: &str) -> Result<&ClipData> {
        let plays = self.fighters[key].animations.plays(animation);
        let plays = plays.filter(|&(_, plain)| plain);
        plays.map(|(clip, _)| clip).ok_or_else(|| {
            let rule = "require one _animations row without loop at speed 1";
            self.reject(key, animation, rule)
        })
    }

    fn duration(&self, key: &str, animation: &str, clip: &ClipData) -> Result<f32> {
        clip.duration.ok_or_else(|| {
            let own = || {
                let rule = "require this clip in the unit's own SkeletonDataAsset";
                self.reject(key, &format!("{animation}.duration"), rule)
            };
            self.missing_skeletons(key).next().unwrap_or_else(own)
        })
    }

    fn event(&self, key: &str, clip: &ClipData) -> Result<f32> {
        clip.event.ok_or_else(|| {
            let missing = self.missing_bake(key);
            missing.expect("an admitted clip of a bake record has its event")
        })
    }

    /// What an AnimatedActionToOwnerAbility of the operator `key` does, whose event puts `buffs` on it.
    /// Without an event in its clip that comes once the wait for it has run out (100-p57-k, seq
    /// 169902-172978).
    pub(in crate::stage) fn action(
        &self,
        key: &str,
        (animation, cap, instant): (&str, f32, bool),
        buffs: Arc<[Passive]>,
    ) -> Result<Attack> {
        let animations = &self.fighters[key].animations;
        let clip = self.played(key, animation)?;
        let duration = self.duration(key, animation, clip)?;
        let event = if animations.eventless(animation) {
            f32::INFINITY
        } else {
            let judged = animations.check(animation);
            judged.map_err(|(field, rule)| self.reject(key, &field, rule))?;
            self.event(key, clip)?
        };
        Ok(Attack::Own {
            clip: Clip {
                duration,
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
