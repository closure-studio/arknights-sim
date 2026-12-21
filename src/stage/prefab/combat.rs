use super::*;
use crate::entity::{Attack, Combat, Shot};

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
pub(super) type Flight = std::result::Result<(f32, bool), Problem>;
#[derive(Default)]
pub(super) struct AttackData {
    invalid: Option<Problem>,
    dynamic: bool,
    cap: f32,
    clip: Option<f32>,
    event: Option<f32>,
    radius: f32,
    arts: bool,
    aerial: bool,
    projectile: Option<&'static str>,
    graphic: Option<Graphic>,
    hit: Option<[f32; 2]>,
    muzzle: [Option<[f32; 2]>; 2],
}
struct Graphic {
    skin: bool,
    offset: [f32; 3],
    scale: f32,
    height: f32,
}
impl Graphic {
    fn point(&self, [x, y]: [f32; 2]) -> [f32; 3] {
        // Graphic tilts -30 degrees. Skin offsets are children of that rotation.
        let [ox, oy, oz] = self.offset;
        let (y, z) = if self.skin {
            (y * self.scale + oy, oz)
        } else {
            (y * self.scale, 0.)
        };
        let cos = 0.8660254;
        [
            ox + x * self.scale,
            y * cos + z * 0.5 + if self.skin { 0. } else { oy },
            z * cos - y * 0.5 + if self.skin { 0. } else { oz } - self.height,
        ]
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
    let tracks_height = match m.name.rsplit('.').next() {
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
            true
        }
        Some("ParacurveMovement") => {
            d.flags(&[
                ("_useRandomHeight", 0),
                ("_randomInverseParacurve", 0),
                ("_delayAfterReached", 0),
            ])?;
            d.zeroes(&["_delayTime"])?;
            false
        }
        _ => return Err(("movement", "require ParacurveMovement or AdvancedMovement")),
    };
    d.bits("_speed")
        .ok()
        .map(f32::from_bits)
        .filter(|v| v.is_finite() && *v > 0.)
        .map(|speed| (speed, tracks_height))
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

impl AttackData {
    pub(super) fn unit(&mut self, h: &Hierarchy<'_>, character: bool) {
        if let Err(e) = self.ability(h, character) {
            self.invalid.get_or_insert(e);
        }
        if !character {
            self.graphic(h, false);
        }
    }
    fn ability(&mut self, h: &Hierarchy<'_>, character: bool) -> std::result::Result<(), Problem> {
        if character {
            h.components
                .values()
                .find(|c| matches!(c.kind, Kind::BasicCharacter))
                .ok_or(("Character", "require basic Character"))?
                .data
                .flags(&[("_clearProjectileWhenDead", 0)])?;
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
        let a = self.attack_component(h, character)?;
        let ranged = a.name.ends_with(".RangedAttack");
        if ranged {
            self.projectile(&a.data, character)?;
        }
        a.data
            .flags(&[("_damageType", if self.arts { 2 } else { 1 })])?;
        if !character && !ranged {
            return Ok(());
        }
        self.selector(h, a.owner, ranged, character)
    }

    fn attack_component<'h, 'a>(
        &mut self,
        h: &'h Hierarchy<'a>,
        character: bool,
    ) -> std::result::Result<&'h Component<'a>, Problem> {
        let mut attacks = h.components.values().filter(|c| {
            matches!(
                c.name,
                "Torappu.Battle.Abilities.MeleeAttack" | "Torappu.Battle.Abilities.RangedAttack"
            ) && h.nodes[c.owner]
                .parent
                .and_then(|i| h.nodes[i].parent)
                .is_some_and(|i| h.nodes[i].name == "Default")
                && c.data
                    .value("_animKey")
                    .is_some_and(|v| v == "Attack" || (!character && v == ""))
        });
        let (Some(a), None) = (attacks.next(), attacks.next()) else {
            return Err(("_animKey", "require one basic Attack"));
        };
        let d = &a.data;
        if d.value("_animKey").unwrap() == "" {
            self.dynamic = true;
        }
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
        if !d
            .value("_activeBuffs")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            return Err(("_activeBuffs", "require empty buff list"));
        }
        self.cap = d
            .bits("_maxAnimScale")
            .ok()
            .map(f32::from_bits)
            .filter(|v| v.is_finite() && *v != 0.)
            .ok_or(("_maxAnimScale", "require finite nonzero cap"))?;
        Ok(a)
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
        let &(key, operator, arts) = PROJECTILES
            .iter()
            .find(|&&(k, operator, _)| Some(k) == key && operator == character)
            .ok_or(("_projectileKey", rule))?;
        self.projectile = Some(key);
        self.arts = arts;
        self.aerial = operator && !arts;
        Ok(())
    }

    fn selector(
        &self,
        h: &Hierarchy<'_>,
        owner: usize,
        ranged: bool,
        character: bool,
    ) -> std::result::Result<(), Problem> {
        let children = h
            .components
            .values()
            .filter(|c| h.nodes[c.owner].parent == Some(owner));
        let mut triggers = children
            .clone()
            .filter(|c| c.name.ends_with(".SelectorTrigger"));
        let (Some(trigger), None) = (triggers.next(), triggers.next()) else {
            return Err(("trigger", "require exactly one SelectorTrigger"));
        };
        trigger.data.flags(&[
            ("_keepTarget", 0),
            ("_minTargetNum", 1),
            ("_overrideSearchTargetTick", -1),
        ])?;
        let class = if !ranged {
            "BlockedOrAdvancedSelector"
        } else if self.aerial {
            "SecondaryFilterAdvancedSelector"
        } else {
            "AdvancedSelector"
        };
        let mut selectors =
            children.filter(|c| c.owner == trigger.owner && c.name.ends_with("Selector"));
        let (Some(s), None) = (selectors.next(), selectors.next()) else {
            return Err(("selector", "require exactly one target selector"));
        };
        if s.name.rsplit('.').next() != Some(class) {
            return Err(("selector", class));
        }
        s.data.flags(&[
            ("_targetSide", 2),
            ("_targetMotion", if ranged && character { 3 } else { 1 }),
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
        if self.aerial {
            s.data.flags(&[
                ("_secondaryFilter", 0),
                ("_withoutThisBuff", 0),
                ("_filterBuffSource", 0),
            ])?;
        }
        Ok(())
    }
    pub(super) fn graphic(&mut self, h: &Hierarchy<'_>, skin: bool) {
        for c in h.components.values() {
            if matches!(
                c.name,
                "Torappu.Battle.SingleSpineAnimator" | "Torappu.Battle.CharacterAnimator"
            ) && c.data.bits("_spineScale").ok() != Some(1f32.to_bits())
            {
                self.invalid
                    .get_or_insert(("_spineScale", "require scale 1"));
            }
            if c.name == "Spine.Unity.SkeletonAnimation"
                && c.data.bits("timeScale").ok() != Some(1f32.to_bits())
            {
                self.invalid
                    .get_or_insert(("timeScale", "require spine speed 1"));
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
            skin,
            offset: n.position.map(f32::from_bits),
            scale: f32::from_bits(n.scale[0]),
            height,
        });
    }
    pub(super) fn spine(&mut self, file: &Path, v: &Value) {
        let mut seen = false;
        for time in clips(file, v, "Attack") {
            if std::mem::replace(&mut seen, true)
                || !time.is_some_and(|t| self.clip.replace(t).is_none_or(|old| old == t))
            {
                self.invalid.get_or_insert((
                    "Attack.duration",
                    "require matching positive finite durations",
                ));
            }
        }
    }
    pub(super) fn bake(&mut self, file: &Path, v: &Value) {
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
                    t.is_finite() && t > 0. && self.event.replace(t).is_none_or(|old| old == t)
                })
            {
                self.invalid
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
            self.invalid.get_or_insert((
                "Attack.events",
                "require Default or both Front and Back OnAttack",
            ));
        }
    }

    fn mount_points(&mut self, file: &Path, v: &Value) {
        for m in v["mountPoints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m[1] == "Attack")
        {
            let read = |i: usize| {
                Field::root(file, &m[5][i])
                    .bits()
                    .map(f32::from_bits)
                    .ok()
                    .filter(|v| v.is_finite())
            };
            let point = || {
                let size = read(0)? as usize;
                let len = size.checked_sub(4)? / 2;
                if size > m[5].as_array()?.len() || size % 2 != 0 {
                    return None;
                }
                let step = usize::try_from(m[3].as_u64()?).ok().filter(|&v| v > 0)?;
                // The event fires at the first animation step strictly past its timestamp.
                let index = if len == 1 {
                    0
                } else {
                    (((self.event? * 30.).floor() + 1.) as usize).checked_mul(step)?
                };
                if index >= len {
                    return None;
                }
                Some([read(4 + index)?, read(4 + len + index)?])
            };
            match m[2].as_i64() {
                Some(1) => self.hit = point(),
                Some(2) => self.muzzle[usize::from(m[0] == "Back")] = point(),
                _ => (),
            }
        }
    }
}
impl PrefabData {
    pub(in crate::stage) fn check_combat(
        &self,
        key: &str,
    ) -> Result<Option<(&'static str, f32, bool)>> {
        let a = &self.attacks[key];
        let fail =
            |(field, rule): Problem| unsupported(&self.manifest, &format!("{key}.{field}"), rule);
        if let Some(e) = a.invalid {
            return Err(fail(e));
        }
        let shot = if let Some(k) = a.projectile {
            let (speed, tracks_height) = self
                .shots
                .get(k)
                .ok_or_else(|| fail(("_projectileKey", "require a projectile record")))?
                .map_err(fail)?;
            Some((k, speed, tracks_height))
        } else {
            None
        };
        if let (Some(event), Some(clip)) = (a.event, a.clip) {
            if event > clip {
                return Err(fail(("OnAttack", "require event within clip")));
            }
        }
        Ok(shot)
    }
    pub(in crate::stage) fn attack(&self, key: &str) -> Result<Attack> {
        let projectile = self.check_combat(key)?;
        let a = &self.attacks[key];
        let error = || {
            unsupported(
                &self.manifest,
                key,
                "require Spine Attack duration, OnAttack, graphic and mount points",
            )
        };
        if a.dynamic {
            return Err(unsupported(
                &self.manifest,
                &format!("{key}._animKey"),
                "require fixed Attack for combat",
            ));
        }
        let g = a.graphic.as_ref().ok_or_else(error)?;
        let shot = if let Some((k, speed, tracks_height)) = projectile {
            let front = a.muzzle[0].ok_or_else(error)?;
            Some(Shot {
                key: k,
                speed,
                tracks_height,
                arts: a.arts,
                muzzle: [
                    g.point(front),
                    g.point(if g.skin {
                        a.muzzle[1].ok_or_else(error)?
                    } else {
                        front
                    }),
                ],
            })
        } else {
            None
        };
        Ok(Attack {
            cap: a.cap,
            clip: a.clip.ok_or_else(error)?,
            event: a.event.ok_or_else(error)?,
            combat: Combat {
                radius: a.radius,
                hit: g.point(a.hit.ok_or_else(error)?),
                aerial: a.aerial,
                shot,
            },
        })
    }
}
