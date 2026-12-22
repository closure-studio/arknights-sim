use super::*;
use crate::entity::{AbilityId, Attack, Body, Combat, Mode, Parabola, Search, Shot, Trigger};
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
    clip: AttackClip,
    /// The path of each `skeletonDataAsset` reference, and the asset it names.
    skeletons: Vec<(String, i64)>,
    baked: bool,
}
/// The `Attack` animation resources, needed only by a unit that attacks.
#[derive(Default)]
struct AttackClip {
    invalid: Option<Problem>,
    duration: Option<f32>,
    event: Option<f32>,
    muzzle: [Option<[f32; 2]>; 2],
}
/// The slots of one mode; `None` is an empty slot.
#[derive(Clone, Copy)]
pub(in crate::stage) struct Slots {
    combat: Option<Slotted>,
    attack: Option<Slotted>,
    /// How the Attack slot finds its target.
    search: Option<Search>,
}
#[derive(Clone, Copy)]
struct Slotted {
    path_id: i64,
    /// `None` for EmptyAnimatedAbility, whose action lists are null (3015C98, 3015D18).
    basic: Option<Basic>,
}
#[derive(Clone, Copy)]
struct Basic {
    /// GetAnimKey (306C66C) always yields `Attack`.
    fixed: bool,
    cap: f32,
    projectile: Option<&'static str>,
    arts: bool,
}
struct Graphic {
    holder_tilt: Option<(f32, f32)>,
    offset: [f32; 3],
    scale: f32,
    roll: f32,
    height: f32,
}
impl Graphic {
    fn point(&self, [x, y]: [f32; 2], left: bool) -> [f32; 3] {
        let [ox, oy, oz] = self.offset;
        // FlipSkeletonAnimation (26B0CA4): -sin(180° in f32) is not zero.
        let (x, z) = if left { (-x, 8.742278e-8 * x) } else { (x, 0.) };
        let (x, y, z) = (x * self.scale, y * self.scale, z * self.scale);
        // 26AF768 → 2779150: camera X = 330°, sin/cos of the f32 half-angle.
        let (q, w) = (0.25881913_f32, -0.9659258_f32);
        // libunity 2D392C–2D3944 adds the quaternion correction before translation.
        let tilt = |y: f32, z: f32, q: f32, w: f32| {
            let s = 2. * q * w;
            let c = -2. * q * q;
            (y + (c * y - s * z), z + (s * y + c * z))
        };
        // SetupSkin (2B683CC): apply inverse(holder) × camera, then holder separately.
        if let Some((g, h)) = self.holder_tilt {
            let px = x - self.roll * y + ox;
            let py = y + self.roll * x + oy;
            let (y, z) = tilt(py, z + oz, h * q - g * w, h * w + g * q);
            let (y, z) = tilt(y, z, g, h);
            [px, y, z]
        } else {
            let (y, z) = tilt(y, z, q, w);
            [x, y, z + oz - self.height]
        }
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
fn clips<'a>(
    file: &'a Path,
    v: &'a Value,
    name: &'static str,
) -> impl Iterator<Item = Option<f32>> + 'a {
    v["animations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |c| c[0] == name)
        .map(|clip| {
            Field::root(file, &clip[1])
                .bits()
                .map(f32::from_bits)
                .ok()
                .filter(|t| t.is_finite() && *t > 0.)
        })
}

pub(super) fn valid_start(file: &Path, v: &Value) -> bool {
    let mut starts = clips(file, v, "Start");
    matches!((starts.next(), starts.next()), (Some(Some(_)), None))
}

fn no_active_buffs(d: &Slot<'_, '_>) -> std::result::Result<(), Problem> {
    d.value("_activeBuffs")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
        .then_some(())
        .ok_or(("_activeBuffs", "require empty buff list"))
}

impl Basic {
    fn read(c: &Component<'_>, character: bool) -> std::result::Result<Self, Problem> {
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
        let key = |name| d.value(name).and_then(Value::as_str);
        let mut basic = Self {
            fixed: ["_animKey", "_downAnimKey", "_upAnimKey"].map(key)
                == [Some("Attack"), Some(""), Some("")],
            cap: d
                .bits("_maxAnimScale")
                .ok()
                .map(f32::from_bits)
                .filter(|v| v.is_finite() && *v != 0.)
                .ok_or(("_maxAnimScale", "require finite nonzero cap"))?,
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

/// The rules of the trigger's selector.
fn search(
    h: &Hierarchy<'_>,
    mode: &UnitMode,
    basic: &Basic,
    character: bool,
) -> std::result::Result<Search, Problem> {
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
    Ok(Search {
        blocked_first: selector.class == BLOCKED_OR_ADVANCED,
        ground_only: rules.value("_targetMotion").is_some_and(|m| *m == 1),
        air_first,
    })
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
                MELEE | RANGED => Some(Basic::read(c, character).map_err(at)?),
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
            .and_then(|a| a.basic)
            .map(|basic| search(h, mode, &basic, character))
            .transpose()
            .map_err(|(field, rule)| (format!("_attackTrigger.{field}"), rule))?;
        if let Some(ability) = mode.general.first() {
            return Err((idle("_generalAbilities", ability), IDLE));
        }
        Ok(Self {
            combat,
            attack,
            search,
        })
    }

    fn basics(self) -> impl Iterator<Item = Basic> {
        [self.combat, self.attack]
            .into_iter()
            .flatten()
            .filter_map(|s| s.basic)
    }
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
            ) && c.data.bits("_spineScale").ok() != Some(1f32.to_bits())
            {
                self.reject("_spineScale", "require scale 1");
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
            holder_tilt: self.holder_tilt.take(),
            offset: n.position.map(f32::from_bits),
            scale: f32::from_bits(n.scale[0]),
            roll: 2. * f32::from_bits(n.rotation[2]) * f32::from_bits(n.rotation[3]),
            height,
        });
    }
    pub(super) fn spine(&mut self, file: &Path, v: &Value) {
        let mut seen = false;
        for time in clips(file, v, "Attack") {
            if std::mem::replace(&mut seen, true)
                || !time.is_some_and(|t| self.clip.duration.replace(t).is_none_or(|old| old == t))
            {
                self.clip.invalid.get_or_insert((
                    "Attack.duration",
                    "require matching positive finite durations",
                ));
            }
        }
    }
    pub(super) fn bake(&mut self, file: &Path, v: &Value) {
        self.baked = true;
        self.events(file, v);
        self.mount_points(file, v);
    }

    fn events(&mut self, file: &Path, v: &Value) {
        let mut faces = BTreeSet::new();
        for event in v["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e[1] == "Attack")
        {
            let t = Field::root(file, &event[2][0]).bits().map(f32::from_bits);
            if !faces.insert(event[0].as_str())
                || event[2].as_array().map(Vec::len) != Some(1)
                || event[3] != serde_json::json!(["OnAttack"])
                || !t.is_ok_and(|t| {
                    t.is_finite() && t > 0. && self.clip.event.replace(t).is_none_or(|old| old == t)
                })
            {
                self.clip
                    .invalid
                    .get_or_insert(("Attack.events", "require one matching OnAttack per face"));
            }
        }
        let expected = if file
            .file_stem()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.ends_with("_defaultskin"))
        {
            BTreeSet::from([Some("Front"), Some("Back")])
        } else {
            BTreeSet::from([Some("Default")])
        };
        if faces != expected {
            self.clip.invalid.get_or_insert((
                "Attack.events",
                "require Default or both Front and Back OnAttack",
            ));
        }
    }

    fn mount_points(&mut self, file: &Path, v: &Value) {
        // One track of baked x then y samples; `index` receives the sample count and step.
        let sample = |m: &Value, index: &dyn Fn(usize, usize) -> Option<usize>| {
            let read = |i: usize| {
                Field::root(file, &m[5][i])
                    .bits()
                    .map(f32::from_bits)
                    .ok()
                    .filter(|v| v.is_finite())
            };
            let size = read(0)? as usize;
            let len = size.checked_sub(4)? / 2;
            if size > m[5].as_array()?.len() || size % 2 != 0 {
                return None;
            }
            let step = usize::try_from(m[3].as_u64()?).ok().filter(|&v| v > 0)?;
            let i = index(len, step).filter(|&i| i < len)?;
            Some([read(4 + i)?, read(4 + len + i)?])
        };
        let rows = || v["mountPoints"].as_array().into_iter().flatten();
        // Being hit must not depend on an animation: every track holds the same single point.
        let mut hits = rows()
            .filter(|m| m[2] == 1)
            .map(|m| sample(m, &|len, _| (len == 1).then_some(0)));
        self.hit = hits.next().flatten();
        if hits.any(|p| p != self.hit) {
            self.hit = None;
        }
        let event = self.clip.event;
        for m in rows().filter(|m| m[1] == "Attack" && m[2] == 2) {
            self.clip.muzzle[usize::from(m[0] == "Back")] = sample(m, &|len, step| {
                if len == 1 {
                    return Some(0);
                }
                // The event fires at the first animation step strictly past its timestamp.
                (((event? * 30.).floor() + 1.) as usize).checked_mul(step)
            });
        }
    }
}
impl PrefabData {
    /// The abilities of one mode, if a run can execute them. Only mode 0 is ever active.
    fn slots(&self, key: &str, mode: usize) -> Result<Slots> {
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
        Ok(*slots)
    }

    /// What a run without a squad requires of a mode.
    pub(in crate::stage) fn check_combat(&self, key: &str, mode: usize) -> Result<Slots> {
        let slots = self.slots(key, mode)?;
        let f = &self.fighters[key];
        if slots.basics().next().is_some() {
            if let Some((field, rule)) = f.clip.invalid {
                return Err(self.reject(key, field, rule));
            }
            if let (Some(event), Some(clip)) = (f.clip.event, f.clip.duration) {
                if event > clip {
                    return Err(self.reject(key, "OnAttack", "require event within clip"));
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

    /// A mode as a run with a squad executes it, or the first component or resource it lacks.
    pub(in crate::stage) fn combat(
        &self,
        key: &str,
        mode: usize,
        character: bool,
    ) -> Result<Combat> {
        if character {
            self.check_operator(key, mode)?;
        }
        let slots = self.check_combat(key, mode)?;
        let f = &self.fighters[key];
        match (slots.combat, slots.attack) {
            (Some(c), Some(a)) if c.path_id != a.path_id => {
                let field = format!("_combat [0,{}] and _attack [0,{}]", c.path_id, a.path_id);
                return Err(self.reject(
                    key,
                    &field,
                    "require one ability in both slots; different abilities are unsupported with a squad",
                ));
            }
            (_, None) if character => {
                return Err(self.reject(key, "_attack", "require an Attack ability"));
            }
            (None, _) if !character => {
                return Err(self.reject(key, "_combat", "require a Combat ability with a squad"));
            }
            _ => (),
        }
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
        // Slots that name one component share one ability.
        let (mut paths, mut abilities) = (Vec::new(), Vec::new());
        let mut intern = |slot: &str, used: Option<Slotted>| -> Result<Option<AbilityId>> {
            let Some((path, basic)) = used.and_then(|s| Some((s.path_id, s.basic?))) else {
                return Ok(None);
            };
            if let Some(known) = paths.iter().position(|&p| p == path) {
                return Ok(Some(AbilityId(known)));
            }
            abilities.push(self.attack(key, slot, f, graphic, basic)?);
            paths.push(path);
            Ok(Some(AbilityId(paths.len() - 1)))
        };
        let attack = intern("_attack", slots.attack)?;
        let combat = intern("_combat", slots.combat)?;
        Ok(Combat {
            body: Body {
                radius: f.radius,
                hit: graphic.point(hit, false),
            },
            abilities,
            mode: Mode {
                combat,
                attack: attack.zip(slots.search.map(|search| Trigger {
                    search,
                    next_search: 0,
                })),
            },
        })
    }

    fn missing_bake(&self, key: &str) -> Option<LoadError> {
        let error = || self.reject(key, "BakeMuzzleData", "require this bake record");
        (!self.fighters[key].baked).then(error)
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

    fn attack(
        &self,
        key: &str,
        slot: &str,
        f: &FighterData,
        g: &Graphic,
        basic: Basic,
    ) -> Result<Attack> {
        if !basic.fixed {
            return Err(self.reject(
                key,
                &format!("{slot}._animKey"),
                "require fixed Attack for combat",
            ));
        }
        let muzzle = |face: usize| {
            let rule = "require an Attack muzzle mount point per face in the bake record";
            f.clip.muzzle[face]
                .map(|p| [false, true].map(|left| g.point(p, left)))
                .ok_or_else(|| self.bake_error(key, "mountPoints", rule))
        };
        let shot = if let Some(projectile) = basic.projectile {
            let (speed, arc) = self.flight(key, projectile)?;
            let front = muzzle(0)?;
            let back = if g.holder_tilt.is_some() {
                muzzle(1)?
            } else {
                front
            };
            Some(Shot {
                key: projectile,
                speed,
                arc,
                arts: basic.arts,
                muzzle: [front, back],
            })
        } else {
            None
        };
        Ok(Attack {
            cap: basic.cap,
            clip: f.clip.duration.ok_or_else(|| {
                let own = || {
                    let rule = "require an Attack clip in the unit's own SkeletonDataAsset";
                    self.reject(key, "Attack.duration", rule)
                };
                self.missing_skeletons(key).next().unwrap_or_else(own)
            })?,
            event: f.clip.event.ok_or_else(|| {
                self.bake_error(key, "Attack.events", "require one OnAttack per face")
            })?,
            shot,
        })
    }
}
