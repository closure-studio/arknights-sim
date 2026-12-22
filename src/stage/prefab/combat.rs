use super::*;
use crate::engine::Panel;
use crate::entity::{
    AbilityData, AbilityId, Attack, Body, Clip, Combat, Graphic, Mode, ModeEntry, Muzzle, Parabola,
    Refusal, Search, Shot, Track, TriggerId,
};
use std::sync::Arc;

type Problem = (&'static str, &'static str);

// Projectile key, operator-owned, arts damage.
const PROJECTILES: &[(&str, bool, bool)] = &[
    ("projectile_arrow", true, false),
    ("projectile_magic_ball", true, true),
    ("projectile_crossbow", false, false),
    ("projectile_mocock", false, false),
    ("projectile_enemy_magic_ball", false, true),
    ("projectile_lunmag", false, true),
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
    hit: Option<[f32; 2]>,
    /// Whether an enemy's graphic faces left until it is turned; an operator's deployment decides.
    left: Option<std::result::Result<bool, Problem>>,
    animations: Vec<Animation>,
    /// Whether an animator has `_mixSettings`, which play another clip between two (26BBA48).
    mixes: bool,
    /// By animation name, from the bake and spine records.
    clips: BTreeMap<String, ClipData>,
    /// The path of each `skeletonDataAsset` reference, and the asset it names.
    skeletons: Vec<(String, i64)>,
    /// The faces whose events the bake record must hold; `None` without a record.
    faces: Option<&'static [&'static str]>,
}
/// One row of the animator's `_animations`: what an animation key plays.
struct Animation {
    key: String,
    /// `None` if the row is malformed, which matters only to an ability that plays it.
    plays: Option<Playing>,
}
struct Playing {
    name: String,
    looped: bool,
    speed: f32,
}
/// The resources of one animation, judged only when an ability plays it.
#[derive(Default)]
struct ClipData {
    invalid: Option<Problem>,
    duration: Option<f32>,
    event: Option<f32>,
    /// The faces with events.
    faces: BTreeSet<String>,
    /// By face; `None` is a malformed track.
    muzzle: BTreeMap<String, Option<Arc<Track>>>,
}
/// The slots of one mode; `None` is an empty slot.
pub(in crate::stage) struct Slots {
    combat: Option<Slotted>,
    attack: Option<Slotted>,
    /// The path ID of the trigger, and how it finds a target for the Attack slot.
    search: Option<(i64, Search)>,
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
    search: Option<(i64, Search)>,
}
struct Slotted {
    path_id: i64,
    /// `None` for EmptyAnimatedAbility, which only an enemy that cannot be blocked may have: it
    /// never casts it.
    basic: Option<Basic>,
}
struct Basic {
    play: std::result::Result<Play, Problem>,
    interrupt_on_detach: bool,
    /// `_endAnimKey`; empty for none.
    end: std::result::Result<String, Problem>,
    projectile: Option<&'static str>,
    arts: bool,
}
/// The animation keys an ability plays, and its `_maxAnimScale`.
enum Play {
    Own {
        key: String,
        cap: f32,
    },
    /// `end` follows once the clip has run; it is empty for none.
    NoPre {
        first: String,
        next: String,
        end: String,
        cap: f32,
    },
}
impl Play {
    fn keys(&self) -> impl Iterator<Item = &str> {
        let (first, next) = match self {
            Self::Own { key, .. } => (key, None),
            Self::NoPre { first, next, .. } => (first, Some(next)),
        };
        std::iter::once(first).chain(next).map(String::as_str)
    }
}
impl Slot<'_, '_> {
    fn value(&self, k: &'static str) -> Option<&Value> {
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
/// Each animation of a spine record with its duration, if that is valid.
fn clips<'a>(file: &'a Path, v: &'a Value) -> impl Iterator<Item = (&'a str, Option<f32>)> {
    let rows = v["animations"].as_array().into_iter().flatten();
    rows.filter_map(move |clip| {
        let time = Field::root(file, &clip[1]).bits().map(f32::from_bits);
        let time = time.ok().filter(|t| t.is_finite() && *t > 0.);
        Some((clip[0].as_str()?, time))
    })
}

pub(super) fn valid_start(file: &Path, v: &Value) -> bool {
    let starts = clips(file, v).filter(|&(name, _)| name == "Start");
    let mut starts = starts.map(|(_, time)| time);
    matches!((starts.next(), starts.next()), (Some(Some(_)), None))
}

fn no_active_buffs(d: &Slot<'_, '_>) -> std::result::Result<(), Problem> {
    d.value("_activeBuffs")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        .then_some(())
        .ok_or(("_activeBuffs", "require empty buff list"))
}

const NO_PRE: &str = "Torappu.Battle.Abilities.NoPreOneshotAnimation";
const EVENTLESS_END: &str = "require empty or one _animations row whose clip has no events";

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
    ) -> std::result::Result<Self, Problem> {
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
            let key = text(&c.data, "_animKey").filter(|key| !key.is_empty());
            let rule = "require an animation key, or NoPreOneshotAnimation on an enemy";
            let key = key.ok_or(("_animKey", rule))?;
            return Ok(Self::Own { key, cap: own_cap });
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
        Ok(Self::NoPre {
            first: key("_animWithPre")?,
            next: key("_animNoPre")?,
            end: text(d, "_endAnim").ok_or(("_endAnim", "require a string"))?,
            cap: cap(d)?,
        })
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
            ("_attackType", 1),
            ("_elementDamageType", 0),
            ("_ignoreIfOwnerDead", 0),
            ("_waitForAttackEvent", 1),
            ("_resetCdStrategy", 1),
            ("_selectTargetTiming", 0),
            ("_selectTargetSource", 2),
            ("_interuptIfTargetDead", 0),
            ("_allowNoTarget", 0),
            ("_alwaysIncludeTarget", 1),
            ("_extraDamageType", 0),
            ("_useDynamicAttackType", 0),
        ])?;
        d.zeroes(&["_escapeTime", "_preDelay", "_cooldown", "_epDamageRatio"])?;
        if d.bits("_atkScale").ok() != Some(1f32.to_bits()) {
            return Err(("_atkScale", "require 1"));
        }
        no_active_buffs(d)?;
        let detach = "_interruptAbilityOnDetach";
        let mut basic = Self {
            play: Play::read(h, c, character, cap(d)?),
            interrupt_on_detach: d.flag(detach).map_err(|_| (detach, "require a flag"))? != 0,
            end: end_key(d),
            projectile: None,
            arts: false,
        };
        if c.name == RANGED {
            basic.projectile(d, character)?;
        }
        d.flags(&[("_damageType", if basic.arts { 2 } else { 1 })])?;
        Ok(basic)
    }

    fn projectile(
        &mut self,
        d: &Slot<'_, '_>,
        character: bool,
    ) -> std::result::Result<(), Problem> {
        d.flags(&[
            ("_mountPointType", 2),
            ("_waitForProjectileInvalid", 0),
            ("_projectileDestination", 0),
            ("_useMountGroup", 0),
            ("_useCachedAtkOnly", 0),
            ("_transferSource", 0),
            ("_fireAttackFinishWhenProjectileInvalid", 0),
        ])?;
        let key = d.value("_projectileKey").and_then(Value::as_str);
        let rule = if character {
            "require projectile_arrow or projectile_magic_ball"
        } else {
            "require projectile_crossbow, projectile_mocock, projectile_enemy_magic_ball or projectile_lunmag"
        };
        let &(key, _, arts) = PROJECTILES
            .iter()
            .find(|&&(k, operator, _)| Some(k) == key && operator == character)
            .ok_or(("_projectileKey", rule))?;
        self.projectile = Some(key);
        self.arts = arts;
        Ok(())
    }
}

const MELEE: &str = "Torappu.Battle.Abilities.MeleeAttack";
const RANGED: &str = "Torappu.Battle.Abilities.RangedAttack";
const EMPTY: &str = "Torappu.Battle.Abilities.EmptyAnimatedAbility";

const BLOCKED_OR_ADVANCED: &str = "Torappu.Battle.BlockedOrAdvancedSelector";
const SECONDARY_FILTER: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";

/// The trigger and the rules of its selector.
fn search(
    h: &Hierarchy<'_>,
    mode: &UnitMode,
    basic: &Basic,
    character: bool,
) -> std::result::Result<(i64, Search), Problem> {
    let trigger = mode
        .trigger
        .as_ref()
        .filter(|t| t.class == "Torappu.Battle.SelectorTrigger")
        .ok_or(("class", "require SelectorTrigger"))?;
    let data = |id: i64| &h.components[&h.ids[&id]].data;
    data(trigger.path_id).flags(&[
        ("_keepTarget", 0),
        ("_minTargetNum", 1),
        ("_overrideSearchTargetTick", -1),
    ])?;
    let class = if character && basic.projectile.is_none() {
        BLOCKED_OR_ADVANCED
    } else if character && !basic.arts {
        SECONDARY_FILTER
    } else {
        "Torappu.Battle.AdvancedSelector"
    };
    let selector = trigger
        .selector
        .as_ref()
        .filter(|s| s.class == class)
        .ok_or(("selector", class))?;
    let rules = data(selector.path_id);
    rules.flags(&[
        ("_targetSide", 2),
        (
            "_targetMotion",
            if basic.projectile.is_some() && character {
                3
            } else {
                1
            },
        ),
        ("_targetCategory", 1),
        ("_postFilter", 4),
        ("_limitTargetNum", 1),
        ("_maxNum", 1),
        ("_ignoreTargetFree", 0),
        ("_ignoreMotionMode", 0),
        ("_ignoreHitRange", 0),
        ("_sortByTauntAtLast", 0),
        ("_ignoreAllyTargetFree", 0),
        ("_ignoreHealFree", 0),
        ("_needProfessionMask", 0),
        ("_excludeSomeAbnormalFlags", 0),
        ("_checkUnitType", 0),
        ("_abilityInputTargetAsSortSource", 0),
    ])?;
    let air_first = selector.class == SECONDARY_FILTER;
    if air_first {
        rules.flags(&[
            ("_secondaryFilter", 0),
            ("_withoutThisBuff", 0),
            ("_filterBuffSource", 0),
        ])?;
    }
    let search = Search {
        blocked_first: selector.class == BLOCKED_OR_ADVANCED,
        ground_only: rules.value("_targetMotion").is_some_and(|m| *m == 1),
        air_first,
    };
    Ok((trigger.path_id, search))
}

const IDLE: &str = "require no ability outside _combat and _attack; a run would not execute it";

fn idle(field: &str, ability: &Ability) -> String {
    format!("{field} {} [0,{}]", ability.class, ability.path_id)
}

impl Slots {
    fn read(
        h: &Hierarchy<'_>,
        mode: &UnitMode,
        character: bool,
    ) -> std::result::Result<Self, (String, &'static str)> {
        let read = |slot: &str, ability: &Option<Arc<Ability>>| {
            let Some(a) = ability else {
                return Ok(None);
            };
            let c = &h.components[&h.ids[&a.path_id]];
            let at = |(field, rule): Problem| (format!("{slot}.{field}"), rule);
            let basic = match c.name {
                MELEE | RANGED => Some(Basic::read(h, c, character).map_err(at)?),
                EMPTY if slot == "_combat" && mode.attack.is_none() => {
                    no_active_buffs(&c.data).map_err(at)?;
                    None
                }
                class => {
                    return Err((
                        format!("{slot} {class}"),
                        "require MeleeAttack, RangedAttack, or EmptyAnimatedAbility as Combat without Attack",
                    ));
                }
            };
            Ok(Some(Slotted {
                path_id: a.path_id,
                basic,
            }))
        };
        let combat = read("_combat", &mode.combat)?;
        let attack = read("_attack", &mode.attack)?;
        let search = attack
            .as_ref()
            .and_then(|a| a.basic.as_ref())
            .map(|basic| search(h, mode, basic, character))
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
        [&self.combat, &self.attack]
            .into_iter()
            .flatten()
            .filter_map(|s| s.basic.as_ref())
    }
}

/// The side FaceSwitcher.Reset (26A5B90) leaves the graphic on, right only for 1 (get_faceSign
/// 26A4BFC); InitFaceTo and movement then turn it by the route.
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

fn animations(animator: &Slot<'_, '_>) -> Result<Vec<Animation>> {
    let text = |row: &Slot<'_, '_>, name| -> Result<String> {
        Ok(row.get(name)?.typed("string")?.string()?.to_owned())
    };
    let playing = |row: &Slot<'_, '_>, key: &str| -> Result<Playing> {
        let name = text(row, "animName")?;
        Ok(Playing {
            // GetAnimName (26B041C).
            name: if name.is_empty() { key.into() } else { name },
            looped: row.flag("loop")? != 0,
            speed: f32::from_bits(row.bits("speed")?),
        })
    };
    // No ability can name a row whose key is malformed.
    let read = |row: Slot<'_, '_>| {
        let key = text(&row, "animKey").ok()?;
        let plays = playing(&row, &key).ok();
        Some(Animation { key, plays })
    };
    let rows = animator.get("_animations")?;
    Ok(rows.elements()?.filter_map(read).collect())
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
            .map(|mode| Slots::read(h, mode, character))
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
            self.left = Some(facing(h));
        }
    }

    fn reject(&mut self, field: &str, rule: &'static str) {
        self.invalid.get_or_insert_with(|| (field.into(), rule));
    }

    fn body(&mut self, h: &Hierarchy<'_>) -> std::result::Result<(), Problem> {
        let mut root = h.components.values().filter(|c| c.owner == 0);
        if let Some(c) = root.find(|c| matches!(c.kind, Kind::BasicCharacter)) {
            self.basic = true;
            c.data.flags(&[("_clearProjectileWhenDead", 0)])?;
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
                match animations(&c.data) {
                    Ok(rows) => self.animations.extend(rows),
                    Err(_) => self.reject("_animations", "require an array"),
                }
                let mixes = c.data.value("_mixSettings").and_then(Value::as_array);
                self.mixes |= mixes.is_none_or(|settings| !settings.is_empty());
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
    }
    pub(super) fn spine(&mut self, file: &Path, v: &Value) {
        let mut seen = BTreeSet::new();
        for (name, time) in clips(file, v) {
            let clip = self.clip_mut(name);
            if !seen.insert(name)
                || !time.is_some_and(|t| clip.duration.replace(t).is_none_or(|old| old == t))
            {
                clip.invalid
                    .get_or_insert(("duration", "require matching positive finite durations"));
            }
        }
    }
    /// Whether one readable row answers to `key` and its clip exists without baked events.
    fn eventless(&self, key: &str) -> bool {
        let rows = self.animations.iter().filter(|a| a.key == key);
        match rows.map(|a| &a.plays).collect::<Vec<_>>()[..] {
            [Some(row)] => {
                let clip = self.clips.get(&row.name);
                clip.is_some_and(|c| c.duration.is_some() && c.faces.is_empty())
            }
            _ => false,
        }
    }
    /// What a new state plays instead of the attack clip must have no event, which would reach the
    /// listener of a cast that was cut:
    /// - Idle in IDLE and COMBAT (2B713A8, 2B94CA8);
    /// - Move in MOVE and at the exit, or Idle without that key (2B82258, 2B93F64-70);
    /// - Stun, without which an enemy stops (2B955AC-650) and an operator plays Die (2B74B28-54);
    /// - Die at death (2B930C4, 2B7209C).
    fn check_replacements(&self) -> std::result::Result<(), Problem> {
        if self.mixes {
            return Err(("_mixSettings", "require none on a unit that attacks"));
        }
        let optional: &[_] = if self.basic {
            &["Stun"]
        } else {
            &["Move", "Stun"]
        };
        let has = |key: &&&str| self.animations.iter().any(|a| a.key == **key);
        let mut played = ["Idle", "Die"].iter().chain(optional.iter().filter(has));
        let rule = "require one _animations row whose clip has no events on a unit that attacks";
        let bad = played.find(|key| !self.eventless(key));
        bad.map_or(Ok(()), |&key| Err((key, rule)))
    }
    fn clip_mut(&mut self, name: &str) -> &mut ClipData {
        self.clips.entry(name.into()).or_default()
    }

    pub(super) fn bake(&mut self, file: &Path, v: &Value) {
        let stem = file.file_stem().and_then(|n| n.to_str());
        let skin = stem.is_some_and(|s| s.ends_with("_defaultskin"));
        self.faces = Some(if skin {
            &["Front", "Back"]
        } else {
            &["Default"]
        });
        self.events(file, v);
        self.mount_points(file, v);
    }

    fn events(&mut self, file: &Path, v: &Value) {
        for event in v["events"].as_array().into_iter().flatten() {
            let t = Field::root(file, &event[2][0]).bits().map(f32::from_bits);
            let [face, name] = [0, 1].map(|i| event[i].as_str().unwrap_or_default());
            let clip = self.clip_mut(name);
            if !clip.faces.insert(face.into())
                || event[2].as_array().map(Vec::len) != Some(1)
                || event[3] != serde_json::json!(["OnAttack"])
                || !t.is_ok_and(|t| {
                    t.is_finite() && t > 0. && clip.event.replace(t).is_none_or(|old| old == t)
                })
            {
                clip.invalid
                    .get_or_insert(("events", "require one matching OnAttack per face"));
            }
        }
    }

    fn mount_points(&mut self, file: &Path, v: &Value) {
        // The step interval, then baked x and y samples: one constant, or `frameCount` of each.
        let track = |m: &Value| -> Option<(i32, Vec<[f32; 2]>)> {
            let interval = i32::try_from(m[3].as_i64()?).ok().filter(|&v| v > 0)?;
            let read = |i: usize| {
                let value = Field::root(file, &m[5][i]).bits().map(f32::from_bits);
                value.ok().filter(|v| v.is_finite())
            };
            let size = read(0)? as usize;
            let len = size.checked_sub(4)? / 2;
            if size > m[5].as_array()?.len()
                || size % 2 != 0
                || len == 0
                || (len != 1 && m[4].as_u64()? != len as u64)
            {
                return None;
            }
            let sample = |i| Some([read(4 + i)?, read(4 + len + i)?]);
            Some((interval, (0..len).map(sample).collect::<Option<_>>()?))
        };
        let rows = || v["mountPoints"].as_array().into_iter().flatten();
        // Being hit must not depend on an animation: every track holds the same single point.
        let mut hits = rows().filter(|m| m[2] == 1).map(|m| match track(m)?.1[..] {
            [point] => Some(point),
            _ => None,
        });
        self.hit = hits.next().flatten();
        if hits.any(|p| p != self.hit) {
            self.hit = None;
        }
        for m in rows().filter(|m| m[2] == 2) {
            let [face, name] = [0, 1].map(|i| m[i].as_str().unwrap_or_default());
            let muzzle = &mut self.clip_mut(name).muzzle;
            let track = track(m).map(|(interval, samples)| Arc::new(Track::new(interval, samples)));
            muzzle.insert(face.into(), track);
        }
    }
}
impl PrefabData {
    /// The abilities of one mode, if a run can execute them.
    fn slots(&self, key: &str, mode: usize) -> Result<&Slots> {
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
        Ok(slots)
    }

    /// What a run without a squad requires of a mode.
    pub(in crate::stage) fn check_combat(&self, key: &str, mode: usize) -> Result<&Slots> {
        let slots = self.slots(key, mode)?;
        let f = &self.fighters[key];
        let plays = slots.basics().filter_map(|b| b.play.as_ref().ok());
        for animation in plays.flat_map(Play::keys) {
            let Some(row) = f.animations.iter().find(|a| a.key == animation) else {
                continue;
            };
            let Some(playing) = &row.plays else {
                let rule = "require animName, loop and speed as in the schema";
                return Err(self.reject(key, animation, rule));
            };
            let clip = f.clips.get(&playing.name);
            let reject = |(field, rule): Problem| {
                Err(self.reject(key, &format!("{animation}.{field}"), rule))
            };
            if let Some(problem) = clip.and_then(|c| c.invalid) {
                return reject(problem);
            }
            let complete = |faces: &[&str]| {
                clip.is_some_and(|c| {
                    c.faces.len() == faces.len() && faces.iter().all(|&face| c.faces.contains(face))
                })
            };
            if f.faces.is_some_and(|faces| !complete(faces)) {
                return reject(("events", "require Default or both Front and Back OnAttack"));
            }
            if let Some((event, duration)) = clip.and_then(|c| c.event.zip(c.duration)) {
                if event > duration {
                    return reject(("events", "require OnAttack within the clip"));
                }
            }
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
    /// if it lacks something for it; for a later mode it keeps the reason. `admit` judges what
    /// depends on the unit's own settings.
    pub(in crate::stage) fn combat(
        &self,
        key: &str,
        character: bool,
        admit: impl Fn(usize, &Loaded) -> Result<()>,
    ) -> Result<Combat> {
        let mut abilities = Interned::default();
        let mut triggers = Interned::default();
        let mut add = |index, graphic, slots| -> Result<Mode> {
            let mode = self.read(key, index, graphic, slots)?;
            admit(index, &mode)?;
            let mut ability = |slot| AbilityId(abilities.index(slot));
            let attack = mode.attack.map(&mut ability);
            let trigger = mode.search.map(|search| TriggerId(triggers.index(search)));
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
        let hit = f.hit.ok_or_else(|| {
            let rule = "require one constant hit mount point in the bake record";
            self.bake_error(key, "mountPoints", rule)
        })?;
        let left = f.left.transpose();
        let left = left.map_err(|(field, rule)| self.reject(key, field, rule))?;
        let body = Body {
            radius: f.radius,
            hit: graphic.point(hit, false),
        };
        Ok((graphic, body, left.unwrap_or(false)))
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
            (None, _) if !character => {
                return Err(self.reject(key, "_combat", "require a Combat ability with a squad"));
            }
            _ => (),
        }
        Ok(slots)
    }

    /// The components that `slots`, those of `mode`, refer to.
    fn read(&self, key: &str, mode: usize, graphic: &Graphic, slots: &Slots) -> Result<Loaded> {
        let f = &self.fighters[key];
        let ability = |slot: &str, used: &Option<Slotted>| -> Result<_> {
            let used = used.as_ref();
            let Some((path, basic)) = used.and_then(|s| Some((s.path_id, s.basic.as_ref()?)))
            else {
                return Ok(None);
            };
            let data = AbilityData {
                attack: self.attack(key, slot, f, graphic, basic)?,
                interrupt_on_detach: basic.interrupt_on_detach,
                end_anim: basic.end.as_ref().is_ok_and(|end| !end.is_empty()),
            };
            Ok(Some((path, data)))
        };
        let attack = ability("_attack", &slots.attack)?;
        let combat = ability("_combat", &slots.combat)?;
        if slots.hooked {
            let field = format!("_modes[{mode}]._animatorHooker");
            return Err(self.reject(key, &field, "require null, which keeps the animation keys"));
        }
        if attack.is_some() || combat.is_some() {
            let problem = f.check_replacements();
            problem.map_err(|(field, rule)| self.reject(key, field, rule))?;
        }
        for (slot, used) in [("_attack", &slots.attack), ("_combat", &slots.combat)] {
            if let Some(basic) = used.as_ref().and_then(|s| s.basic.as_ref()) {
                self.check_end_key(key, slot, f, basic)?;
            }
        }
        Ok(Loaded {
            combat,
            attack,
            search: slots.search,
        })
    }

    /// An enemy that can be blocked casts its `_combat` in COMBAT, whatever its class (2B94E20,
    /// 268D79C). A run executes no EmptyAnimatedAbility.
    pub(in crate::stage) fn check_blockable(
        &self,
        key: &str,
        index: usize,
        mode: &Loaded,
    ) -> Result<()> {
        if mode.combat.is_some() {
            return Ok(());
        }
        let field = format!("_modes[{index}]._combat {EMPTY}");
        let rule = "require MeleeAttack or RangedAttack on an enemy that can be blocked";
        Err(self.reject(key, &field, rule))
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
        self.fighters[key].faces.is_none().then(error)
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

    /// The end of a cast must be able to play `_endAnimKey`. A missing row or clip would leave the
    /// attack clip on (26B89E0), and an event would reach the listener of a cast that was cut.
    fn check_end_key(&self, key: &str, slot: &str, f: &FighterData, basic: &Basic) -> Result<()> {
        let (field, rule) = match &basic.end {
            Ok(end) if end.is_empty() || f.eventless(end) => return Ok(()),
            Ok(_) => ("_endAnimKey", EVENTLESS_END),
            Err(problem) => *problem,
        };
        Err(self.reject(key, &format!("{slot}.{field}"), rule))
    }

    fn attack(
        &self,
        key: &str,
        slot: &str,
        f: &FighterData,
        g: &Graphic,
        basic: &Basic,
    ) -> Result<Attack> {
        let clip = |animation: &str| self.clip(key, f, g, basic, animation);
        Ok(match &basic.play {
            Ok(Play::Own { key, cap }) => Attack::Own {
                clip: clip(key)?,
                cap: *cap,
            },
            Ok(Play::NoPre {
                first,
                next,
                end,
                cap,
            }) => {
                let rule = if end.is_empty() {
                    None
                } else if basic.projectile.is_some() {
                    // Starting it replaces the muzzle points of the clip that launches (270267C).
                    Some("require empty on an ability that launches a projectile")
                } else {
                    (!f.eventless(end)).then_some(EVENTLESS_END)
                };
                if let Some(rule) = rule {
                    return Err(self.reject(key, &format!("{slot}._endAnim"), rule));
                }
                Attack::NoPre {
                    first: clip(first)?,
                    next: clip(next)?,
                    cap: *cap,
                    ends: !end.is_empty(),
                }
            }
            Err((field, rule)) => {
                return Err(self.reject(key, &format!("{slot}.{field}"), rule));
            }
        })
    }

    /// What `basic` plays and launches under one animation key.
    fn clip(
        &self,
        key: &str,
        f: &FighterData,
        g: &Graphic,
        basic: &Basic,
        animation: &str,
    ) -> Result<Clip> {
        let rows = f.animations.iter().filter(|a| a.key == animation);
        let row = match rows.map(|a| &a.plays).collect::<Vec<_>>()[..] {
            [Some(row)] if !row.looped && row.speed == 1. => row,
            _ => {
                let rule = "require one _animations row without loop at speed 1";
                return Err(self.reject(key, animation, rule));
            }
        };
        let clip = f.clips.get(&row.name);
        let field = |name: &str| format!("{animation}.{name}");
        let shot = if let Some(projectile) = basic.projectile {
            let (speed, arc) = self.flight(key, projectile)?;
            let rule = "require a muzzle mount point per face in the bake record";
            let error = || self.bake_error(key, &field("mountPoints"), rule);
            let track = |face: &&str| clip?.muzzle.get(*face)?.clone();
            let faces = f.faces.ok_or_else(error)?.iter().map(track);
            let faces = faces.collect::<Option<Vec<_>>>().ok_or_else(error)?;
            Some(Shot {
                key: projectile,
                speed,
                arc,
                arts: basic.arts,
                muzzle: Arc::new(Muzzle { graphic: *g, faces }),
            })
        } else {
            None
        };
        Ok(Clip {
            duration: clip.and_then(|c| c.duration).ok_or_else(|| {
                let own = || {
                    let rule = "require this clip in the unit's own SkeletonDataAsset";
                    self.reject(key, &field("duration"), rule)
                };
                self.missing_skeletons(key).next().unwrap_or_else(own)
            })?,
            event: clip.and_then(|c| c.event).ok_or_else(|| {
                self.bake_error(key, &field("events"), "require one OnAttack per face")
            })?,
            shot,
        })
    }
}
