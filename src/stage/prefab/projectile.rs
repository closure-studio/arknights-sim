//! Reads the prefab of a projectile: a table for its classes and one for its parts, with a line for each.
use super::ability::{actions, reference, resolved, validator};
use super::common::short;
use super::*;
use crate::engine::projectile::{ProjectileClass, ProjectilePart};
use crate::engine::{Blackboard, OptionsData};
use crate::entity::{BaseFields, Controller, MountKind, ProjectileData, ProjectileEvent};
use crate::parts::node::{Templates, User};
use crate::parts::projectile::class::{Bounce, Lasso, Life, LifeType, Link, Simple};
use crate::parts::projectile::hit::{self, Around, Hit, Hits, Multi, Scaled};
use crate::parts::projectile::movement::{
    Advanced, AttachTo, Bounced, Flight, Heading, MoveType, Movement, Moving, Paracurve, Reset,
    Spread,
};
use crate::parts::projectile::selector::{self, Scattered, Selected, Selects, Tiles};
use crate::parts::projectile::{action::Adds, aura::AuraHit, bounce};
use crate::parts::target::options::target_options;
use crate::parts::{COMPARE, find};
use crate::read::Rule::Projectiles;

type ClassReader = fn(&mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectileClass>>;
type PartReader = fn(&mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>>;

const CLASSES: &[(&str, ClassReader)] = &[
    ("BounceProjectile", |r| Ok(Arc::new(Bounce(r.life()?)))),
    ("LassoProjectile", lasso),
    ("SimpleProjectile", simple),
];
const PARTS: &[(&str, PartReader)] = &[
    ("AdvancedMovement", |r| {
        let kind = r.advanced()?;
        r.movement(kind)
    }),
    ("AttachToTarget", attach),
    ("AuraHitBehaviour", aura),
    ("BounceHitBehaviour", bounces),
    ("BouncedAdvancedMovement", bounced),
    ("HitBehaviour", |r| r.hits(hit::Plain)),
    ("MultiHitBehaviour", |r| {
        let once_reached = r.on("_hitAfterReached")?;
        r.hits(Multi { once_reached })
    }),
    ("ParacurveMovement", paracurve),
    ("ProjectileActionBehaviour", adds),
    ("ScaleableHitBehaviour", scaled),
    ("ScatteredProjectileHitBehaviour", scattered),
    ("SelectorHitBehaviour", |r| {
        r.selects(selector::Plain, false)
    }),
    ("TileSelectorHitBehaviour", |r| {
        let below = r.on("_onlyInputPos")?;
        r.selects(Tiles(below), true)
    }),
];
/// What only shows or sounds.
const SHOWN: [&str; 8] = [
    "EffectBehaviour",
    "HarpoonRenderer",
    "PositionBasedLineRenderer",
    "SequenceEffectBehaviour",
    "SpriteRenderer",
    "Transform",
    "TriggerAudioSignalBehaviour",
    "TrailRenderer",
];
/// The parts that have colliders, which turn with the body.
const SHAPED: [&str; 4] = [
    "AuraHitBehaviour",
    "HitBehaviour",
    "MultiHitBehaviour",
    "ScaleableHitBehaviour",
];

/// What a projectile is read for: the board and the templates of whoever launches it.
pub(crate) struct Launcher<'r, 't> {
    pub board: &'r Blackboard,
    pub user: User<'r>,
    pub templates: Option<&'r mut Templates<'t>>,
}
struct Row<'r, 'a, 't> {
    f: &'r Faults<'r>,
    h: &'a Hierarchy<'a>,
    c: &'a Component<'a>,
    prefabs: &'r PrefabData,
    by: &'r mut Launcher<'r, 't>,
}

impl PrefabData {
    /// The projectile `key` with everything that it launches in turn.
    pub(crate) fn projectile(
        &self,
        f: &Faults<'_>,
        key: &str,
        by: Launcher<'_, '_>,
    ) -> Checked<Arc<ProjectileData>> {
        let missing = || f.reject(key, Projectiles("require the prefab of this projectile"));
        let text = self.asset_record(AssetKind::Projectile, key);
        let text = text.ok_or_else(missing)?;
        self.with_hierarchy(by.user.log, text, |h| {
            read(&f.below(&format!("{key} ")), h, key, self, by)
        })
    }
}

fn read(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    key: &str,
    prefabs: &PrefabData,
    mut by: Launcher<'_, '_>,
) -> Checked<Arc<ProjectileData>> {
    let mut root = h.components.values();
    let own = root.find(|c| c.owner == 0 && c.data.declares("_actionController"));
    let own = own.ok_or_else(|| f.reject("class", Data("require a Projectile on the root")))?;
    let name = short(own.name);
    let class = find(CLASSES, name);
    let class = class.ok_or_else(|| f.reject(name, Projectiles("require another class: P6")))?;
    let path = f.below(&format!("{name}."));
    let children = own
        .data
        .on(&path, Projectiles, "_containsChildrenBehaviours")?;
    let mut parts = Vec::new();
    let mut broken = None;
    for c in h.components.values().filter(|c| c.id != own.id) {
        let name = short(c.name);
        let found = c.name.ends_with("Collider2D") || c.name == "Rigidbody2D";
        // Whoever refers to it reads it.
        let read_there = found
            || modes::is_range(c.name)
            || modes::is_selector(c.name)
            || name.ends_with("Validator")
            || name == "CircleColliderOverlapFixed";
        if SHOWN.contains(&name) || read_there {
            continue;
        }
        let Some(read) = find(PARTS, name) else {
            broken = Some(f.reject(name, Projectiles("require another part: P6")));
            continue;
        };
        // GetComponents of the root, or with those below it (29E8D20).
        if c.owner != 0 && !children {
            continue;
        }
        let path = f.below(&format!("{name}[{}].", c.id));
        let part = read(&mut Row {
            f: &path,
            h,
            c,
            prefabs,
            by: &mut reborrow(&mut by),
        });
        match part {
            Ok(part) => {
                c.data.close(&path);
                parts.push(part);
            }
            Err(why) => broken = Some(why),
        }
    }
    let mut row = Row {
        f: &path,
        h,
        c: own,
        prefabs,
        by: &mut reborrow(&mut by),
    };
    let (class, base) = (class(&mut row), row.base());
    if class.is_ok() && base.is_ok() {
        own.data.close(&path);
    }
    match broken {
        Some(why) => Err(why),
        None => Ok(Arc::new(ProjectileData {
            key: key.into(),
            class: class?,
            base: base?,
            parts,
        })),
    }
}
fn reborrow<'s, 't>(by: &'s mut Launcher<'_, 't>) -> Launcher<'s, 't> {
    Launcher {
        board: by.board,
        user: by.user,
        templates: by.templates.as_deref_mut(),
    }
}

impl Row<'_, '_, '_> {
    fn raw(&self) -> Raw<'_> {
        Raw(self.f, &self.c.data)
    }
    fn on(&self, name: &'static str) -> Checked<bool> {
        self.raw().truth(name)
    }
    fn real(&self, name: &'static str) -> Checked<f32> {
        self.raw().real(name)
    }
    fn int(&self, name: &'static str) -> Checked<i32> {
        self.raw().whole(name)
    }
    fn word(&self, name: &'static str) -> Checked<Option<String>> {
        self.raw().word(name)
    }
    fn text(&self, name: &'static str) -> Checked<String> {
        Ok(self.word(name)?.unwrap_or_default())
    }
    /// AUTOMATIC, YES or NO.
    fn outer(&self, name: &'static str) -> Checked<Option<bool>> {
        match self.int(name)? {
            0 => Ok(None),
            1 => Ok(Some(true)),
            2 => Ok(Some(false)),
            _ => Err(self.f.reject(name, Data("require an OuterAdjustable"))),
        }
    }
    /// The number `value` of `name`, or a `rule` that it breaks.
    fn known<T>(&self, name: &'static str, value: Option<T>, rule: Rule) -> Checked<T> {
        value.ok_or_else(|| self.f.reject(name, rule))
    }

    fn base(&mut self) -> Checked<BaseFields> {
        let (delay, delay_key) = (
            self.real("_randomDelayToBorn"),
            self.word("_randomDelayToBornKey"),
        );
        let effect = self.word("_mainEffect")?;
        let (delay, delay_key) = (delay?, delay_key?);
        // The draws of its effects come before that of the delay, from the same numbers, and no effect
        // is exported.
        if delay > 0. || delay_key.is_some() {
            let effect = effect.as_deref().unwrap_or("EffectBehaviour");
            let rule = "require how many numbers this effect draws before the birth";
            return Err(self
                .f
                .reject(&format!("_randomDelayToBorn {effect}"), Projectiles(rule)));
        }
        let kind = self.int("_projectileType")?;
        let rule = Data("require DEFAULT (0) or ALCHEMY_UNIT (1)");
        let kind = self.known(
            "_projectileType",
            u8::try_from(kind).ok().filter(|k| *k < 2),
            rule,
        );
        Ok(BaseFields {
            kind: kind?,
            delay,
            delay_key: delay_key.map(Into::into),
            keep: self.real("_keepAlreadyHitTime")?,
            shown: effect.is_some(),
            fix_left: self.on("_fixDealHitTargetLeft")?,
            reached_event: self.on("_fireProjectileReachedEvent")?,
            eliminatable: self.outer("_eliminatableStatus")?,
            adjustable: self.outer("_movementAdjustableStatus")?,
            managed: self.on("_managedBySource")?,
            repeat: self.on("_canHitSameTargetMultipleTimes")?,
            controller: self.controller()?,
        })
    }
    fn controller(&mut self) -> Checked<Controller> {
        let field = "_actionController";
        let missing = |_| self.f.reject(field, Data("require this record"));
        let d = self.c.data.get(field).map_err(missing)?;
        let f = &self.f.below(&format!("{field}."));
        let list = "_extraBuffsInTheEnd";
        let missing = |_| f.reject(list, Data("require a list"));
        let buffs = d.get(list).map_err(missing)?;
        let buffs = buffs.elements().map_err(missing)?.enumerate();
        let requests = every(buffs.map(|(i, buff)| {
            request(&f.below(&format!("{list}[{i}].")), &buff, talent::anywhere)
        }))?;
        let by = &mut *self.by;
        let templates = by.templates.as_deref_mut();
        let closing = resolved(f, list, &requests, by.board, by.user, templates, false)?;
        let mut own = Raw(f, &d);
        Ok(Controller {
            detach_on_leave: own.truth("_detachBuffsWhenTargetLeave")?,
            detach_on_stop: own.truth("_detachAllBuffsWhenStopped")?,
            only_trace: own.truth("_onlyAddBuffsToTraceTarget")?,
            once: own.truth("_onlyAddBuffsToTargetOnce")?,
            no_buffs: own.truth("_dontAddBuffs")?,
            no_attachments: own.truth("_excludeAttachments")?,
            own_board: own.truth("_useSelfBlackboard")?,
            closing,
            closing_on_hit: own.truth("_useExtraBuffsWhenStopHit")?,
            closing_on_reach: own.truth("_addExtraBuffsWhenReached")?,
            detach_closing: own.truth("_detachAllExtraBuffsWhenStopped")?,
        })
    }
    fn life(&self) -> Checked<Life> {
        Ok(Life {
            kind: self.life_type("_lifeTimeType")?,
            time: self.real("_lifeTime")?,
            from_board: self.on("_getLifeTimeFromBB")?,
        })
    }
    fn life_type(&self, name: &'static str) -> Checked<LifeType> {
        Ok(match self.int(name)? {
            0 => LifeType::Immediately,
            1 => LifeType::Limited,
            2 => LifeType::Infinity,
            // CUSTOM, for which a class has a method of its own.
            _ => return Err(self.f.reject(name, Projectiles("require no CUSTOM: P6"))),
        })
    }

    /// The class of BasicMovement around `kind`.
    fn movement<K: Moving>(&self, kind: K) -> Checked<Arc<dyn ProjectilePart>> {
        let flight = self.flight()?;
        Ok(Arc::new(Movement { flight, kind }))
    }
    fn flight(&self) -> Checked<Flight> {
        let fixed = self.on("_flyToPredefinedLocation")?;
        let rule = Projectiles("require no predefined location: P6");
        self.f.check(!fixed, "_flyToPredefinedLocation", rule);
        let ratio = |ratio: f32, angle: f32| Spread::Ratio { ratio, angle };
        // 29DC240, in this order.
        let (part, angle) = (
            self.real("_sourceDirectionArcAngleRatio")?,
            self.real("_sourceToTargetArcAngle")?,
        );
        let by_face = self.on("_adjustSourceToTargetArcAngleBySourceFace")?;
        let source = self.on("_useSourceDirection")?;
        let source_random = self.on("_useSourceDirectionRandomArcAngleStart")?;
        let source_ratio = self.on("_useSourceDirectionArcAngleWithRatio")?;
        let away = self.on("_awayFromSourceAsDirection")?;
        let to_random = self.on("_useSourceToTargetRandomArcAngleStart")?;
        let to_ratio = self.on("_useSourceToTargetArcAngleWithRatio")?;
        let target = self.on("_useTargetDirection")?;
        let start = self.on("_useStartToTarget")?;
        let heading = if source {
            Heading::Source(match (source_random, source_ratio) {
                (true, _) => Some(Spread::Random),
                (_, true) => Some(ratio(part, 0.)),
                _ => None,
            })
        } else if away {
            Heading::AwayFromSource
        } else if to_random {
            Heading::ToTarget(Spread::Random, false)
        } else if to_ratio {
            Heading::ToTarget(ratio(part, angle), by_face)
        } else if target {
            Heading::TargetFace
        } else if start {
            Heading::StartToTarget
        } else {
            Heading::StartFace
        };
        let reset = match self.on("_resetToTracetargetMapPosV3")? {
            true => Reset::Target,
            false => Reset::Plane,
        };
        Ok(Flight {
            heading,
            flat: self.on("_flyToTargetLocationOnly")?,
            turns: self.turns()?,
            reaches_at_end: self.on("_forceReachedWhenTimeup")?,
            reset_always: self.on("_forceResetToTargetPosWhenReached")?,
            reset_without_target: self.on("_resetToTargetPosWhenReached")?,
            reset,
            keeps_place: self.on("_handleWithIBuildableTarget")?,
            checks_when_reached: self.on("_fixOnProjectileReached")?,
            only_in_time: self.real("_onlyReachedInTime")?,
        })
    }
    /// Whether it turns its colliders, which it does with what is below the `_bodyTransform`.
    fn turns(&self) -> Checked<bool> {
        let (flat, upright) = (self.on("_freezeRotationXY")?, self.on("_freezeRotationZ")?);
        let h = self.h;
        let own = h
            .components
            .values()
            .find(|c| c.data.declares("_bodyTransform"));
        let own = own.expect("a projectile has this field");
        let body = own
            .data
            .get("_bodyTransform")
            .and_then(|body| body.target(&h.ids));
        let missing = |_| {
            self.f
                .reject("_bodyTransform", Data("require a local reference"))
        };
        let body = body.map_err(missing)?;
        if !self.on("_rotateToTarget")? {
            return Ok(false);
        }
        let body = body.map_or(0, |body| h.components[&body].owner);
        let shaped = h
            .components
            .values()
            .filter(|c| SHAPED.contains(&short(c.name)));
        let mut below = every(shaped.map(|c| {
            let range = reference(self.f, h, &c.data, "_rangeToLoad")?;
            let object = range.map_or(c.owner, |range| h.components[&range].owner);
            Ok(h.chain(object).any(|node| node == body))
        }))?
        .into_iter();
        let first = below.next().unwrap_or(false);
        let rule = Projectiles("require all colliders of a projectile to turn, or none");
        self.f
            .check(below.all(|own| own == first), "_bodyTransform", rule);
        // FaceTo3dUpwardMajor 29DE538 tips the body over instead, which changes the width of a box.
        let tips = upright && !flat;
        let boxes = h
            .components
            .values()
            .any(|c| c.name.contains("Box") || c.name.ends_with("GridPositionRange"));
        let rule = Projectiles("require circles for a body that tips over");
        self.f
            .check(!(first && tips && boxes), "_freezeRotationZ", rule);
        Ok(first)
    }
    fn advanced(&self) -> Checked<Advanced> {
        let way = match self.int("_moveType")? {
            0 => MoveType::None,
            1 => MoveType::Trace,
            2 => MoveType::TraceInLifetime,
            3 => MoveType::Line,
            4 => MoveType::Direction,
            5 => MoveType::Distance,
            _ => {
                let rule = Projectiles("require no movement by a function: P6");
                return Err(self.f.reject("_moveType", rule));
            }
        };
        let later = self.real("_delayToReachAfterHit")? == 0.;
        self.f
            .check(later, "_delayToReachAfterHit", Projectiles("require 0: P6"));
        let offset = self.c.data.get("_randomOffset");
        let offset = offset.and_then(|offset| offset.vector(["x", "y", "z"]));
        let rule = Projectiles("require no random offset: P6");
        self.f
            .check(offset.ok() == Some([0; 3]), "_randomOffset", rule);
        let (step, last) = (self.real("_deltaSpeedPerSec")?, self.real("_finalSpeed")?);
        Ok(Advanced {
            way,
            speed: self.real("_speed")?,
            speed_key: self.word("_speedKey")?.map(Into::into),
            distance: self.real("_distance")?,
            comes_back: self.on("_comeBack")?,
            back_scale: self.real("_comeBackSpeedScale")?,
            delay_to_start: self.real("_delayToStart")?,
            delay_after: self.real("_delayAfterReached")?,
            untrace: self.on("_clearTraceTargetWhenReached")?,
            once: self.on("_updateDelayTimeOnlyOnce")?,
            sharp: self.on("_skipSmoothLerpDirection")?,
            inertia: self.on("_addInertia")?,
            turn_speed: self.real("_turnSpeed")?,
            dynamic: self.on("_useDynamicSpeed")?.then_some((step, last)),
            force_mount: self.on("_forceUseTargetMountPoint")?,
            turns_early: self.on("_rotateToTargetOnDelayToStart")?,
            stops_when_reached: self.on("_fixProjectileHasReached")?,
        })
    }

    fn around(&self) -> Checked<Around> {
        let range = reference(self.f, self.h, &self.c.data, "_rangeToLoad")?;
        if let Some(range) = range {
            let owner = self.h.components[&range].owner;
            let (_, range) = search::range(self.f, self.h, owner)?;
            return Ok(Around {
                range: Some(range),
                own: Vec::new(),
            });
        }
        let own = search::colliders(self.f, self.h, self.c.owner)?;
        let rule = Projectiles("require neither a scale nor a rotation");
        self.f
            .check(own.plain || own.shapes.is_empty(), "m_LocalScale", rule);
        Ok(Around {
            range: None,
            own: own.shapes,
        })
    }
    fn options(&self) -> Checked<Arc<OptionsData>> {
        let mut options = None;
        self.raw().below("_targetOptions", &mut |f| {
            options = Some(target_options(f)?);
            Ok(())
        })?;
        Ok(Arc::new(options.expect("it has been read")))
    }
    fn hits<K: hit::Dealing>(&self, kind: K) -> Checked<Arc<dyn ProjectilePart>> {
        let passes = self.on("_goThroughWall")?;
        let rule = Projectiles("require 1: no wall is modelled");
        self.f.check(passes, "_goThroughWall", rule);
        let (checks_range, purpose) = (
            self.on("_checkHitRange")?,
            self.int("_hitRangePurposeMask")?,
        );
        let rule = Projectiles("require 1, the purpose of the range that a unit is hit in");
        self.f
            .check(!checks_range || purpose == 1, "_hitRangePurposeMask", rule);
        let hit = Hit {
            options: self.options()?,
            around: self.around()?,
            on_reach: self.on("_onlyCheckHitWhenReachTarget")?,
            on_stop: self.on("_onlyCheckHitWhenStop")?,
            own_purpose: self.on("_overridePurposeMaskWithTargetOptions")?,
            ignores_scale: self.on("_ignoreRangeScale")?,
            merges_motion: self.on("_mergeTraceTargetMotion")?,
            passes_border: self.on("_canFlyThroughTheDeathArea")?,
            takes_camouflaged: self.on("_ignoreCamouflage")?,
            only_trace: self.on("_onlyTraceTarget")?,
            except_trace: self.on("_exceptTraceTarget")?,
            except_source: self.on("_exceptSource")?,
            except_fliers: self.on("_exceptFlyCharacter")?,
            only_marks: self.on("_markReachedOnlyWhenTargetEnter")?,
            ignores_leaving: self.on("_dontCheckTargetLeft")?,
            checks_range,
        };
        Ok(Arc::new(Hits { hit, kind }))
    }
    fn selects<K: selector::Choosing>(
        &self,
        kind: K,
        tiles: bool,
    ) -> Checked<Arc<dyn ProjectilePart>> {
        let own = self.search(tiles)?;
        Ok(Arc::new(Selected { own, kind }))
    }
    fn search(&self, tiles: bool) -> Checked<Selects> {
        let search = reference(self.f, self.h, &self.c.data, "_selector")?;
        let search = search.map(|index| -> Checked<crate::engine::Search> {
            let (f, id) = (self.f.below("_selector."), self.h.components[&index].id);
            Ok(search::selector(&f, self.h, Some(id), false, tiles)?.search())
        });
        let search = search.transpose()?;
        // Only the tile below the projectile needs none (2ECA464).
        let needs = !tiles || !self.on("_onlyInputPos")?;
        let rule = Data("require a selector");
        self.f.check(search.is_some() || !needs, "_selector", rule);
        let shown = [
            "_effectsWhenSelect",
            "_effectsWhenSelectPredict",
            "_playAudioWhenSelect",
            "_selectEffectOnGround",
        ];
        self.c.data.ignore(Unused::Battle, &shown);
        Ok(Selects {
            search,
            resets_range: self.on("_resetRangeSelectorByBB")?,
            ignores_scale: self.on("_ignoreRangeScale")?,
            interval: self.real("_interval")?,
            interval_key: self.text("_intervalBbKey")?,
            waits_first: self.on("_waitFirstPeriod")?,
            first: self.real("_firstPeriod")?,
            on_reach: self.on("_onlyCheckHitWhenReachTarget")?,
            on_stop: self.on("_onlyCheckHitWhenStop")?,
            except_trace: self.on("_exceptTraceTarget")?,
            except_source: self.on("_exceptSource")?,
            passing: self.on("_hitPasserby")?,
            tolerant: self.on("_ignoreSmallEps")?,
            times: self.int("_limitedHitTimes")?,
            times_key: self.text("_limitedHitTimesBbKey")?,
            stops_when_used: self.on("_stopWhenLimitedHitTimesUsedUp")?,
        })
    }
}

fn simple(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectileClass>> {
    let key = r.word("_maxHitNumBBKey")?;
    // 29F0414: an empty one means `max_target`.
    let key = key.unwrap_or_else(|| "max_target".into());
    let from_board = r.on("_getMaxHitNumFromBB")?;
    let (limited, zero) = (
        r.on("_limitedMaxHitNumToSourceBlockedCnt")?,
        r.on("_allowZeroBlockCntLimit")?,
    );
    Ok(Arc::new(Simple {
        life: r.life()?,
        hits: (r.life_type("_hitNumType")?, r.int("_maxHitNum")?),
        hits_key: from_board.then_some(key),
        block_limit: limited.then_some(i32::from(!zero)),
        stops_at_max: r.on("_stopAfterMaxHit")?,
        stops_at_first: r.on("_stopAfterFirstHit")?,
        needs_source: r.on("_stopWhenSourceInvalid")?,
        forces_at_end: r.on("_alwaysHitTraceTargetInTheEnd")?,
        forces_on_reach: r.on("_alwaysHitTraceTargetWhenReached")?,
        reaches_at_end: r.on("_alwaysReachInTheEnd")?,
    }))
}
fn lasso(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectileClass>> {
    let (split, times) = (r.on("_splitDamage")?, r.int("_maxHitTimes")?);
    // 29DA640 divides the damage by the number of its hits, of which one without a limit has none.
    let rule = Projectiles("require no division of its damage by a number of hits: P6");
    r.f.check(!split || times <= 0, "_splitDamage", rule);
    Ok(Arc::new(Lasso {
        base: Link {
            life: r.life()?,
            duration: r.real("_linkDuration")?,
            times,
            silenced: r.on("_isSilenceable")?,
            keeps_hitting: r.on("_keepHitTarget")?,
            spares_invincible: r.on("_dontHitInvincibleTarget")?,
        },
        keeps_after_switch: r.on("_keepWhenRallyPointLikeSwitch")?,
    }))
}

fn paracurve(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let (waits, delay) = (r.on("_delayAfterReached")?, r.real("_delayTime")?);
    let raise = r.on("_useRandomHeight")?;
    let heights = r.c.data.get("_randomHeightRange");
    let heights = heights.and_then(|heights| heights.vector(["x", "y"]));
    let rule = Data("require two heights");
    let [low, high] = r.known("_randomHeightRange", heights.ok(), rule)?;
    let heights = (f32::from_bits(low), f32::from_bits(high));
    let kind = Paracurve {
        speed: r.real("_speed")?,
        raise: r.real("_raiseHeight")?,
        threshold: r.real("_noRaiseHeightThreshold")?,
        delay: waits.then_some(delay),
        once: r.on("_updateDelayTimeOnlyOnce")?,
        comes_back: r.on("_comeBack")?,
        back_scale: r.real("_comeBackSpeedScale")?,
        inverse: r.on("_inverseParacurve")?,
        random_inverse: r.on("_randomInverseParacurve")?,
        random_raise: raise.then_some(heights),
    };
    r.movement(kind)
}
fn attach(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let (attached, mount) = (r.on("_attachToMountPoint")?, r.int("_mountPointType")?);
    let mount = u8::try_from(mount).ok().filter(|kind| *kind < 30);
    let mount = r.known("_mountPointType", mount, Data("require a MountPointType"))?;
    let waits = r.on("_delayAfterReached")?;
    let delay = (r.real("_delayTime")?, r.real("_extraDelayTime")?);
    let kind = AttachTo {
        keeps: r.on("_keepUpdate")?,
        mount: attached.then_some(MountKind(mount)),
        flat_mount: r.on("_ignoreMountPointHeight")?,
        checks: r.on("_checkReached")?,
        delay: waits.then_some(delay),
        once: r.on("_updateDelayTimeOnlyOnce")?,
        delay_to_start: r.real("_delayToStart")?,
        at_once: r.on("_immediatelyReach")?,
        ends_with_target: r.on("_stopIfTargetDead")?,
        ends_when_gone: r.on("_stopIfTargetDisappeared")?,
        follows: r.on("_followTarget")?,
        looks_from_source: r.on("_rotBySourceToTarget")?,
    };
    r.movement(kind)
}
fn bounced(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let base = r.advanced()?;
    let rule = Projectiles("require no way back of one that bounces: P6");
    r.f.check(!base.comes_back, "_comeBack", rule);
    // Only of a projectile that shows another one (2ED9E08).
    r.c.data.ignore(Unused::T11, &["_followLogicProjectile"]);
    let kind = Bounced {
        base,
        later_speed: r.real("_speedAfterFirstReach")?,
        delay: r.real("_delayToBounce")?,
    };
    r.movement(kind)
}

fn scaled(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let extra = (
        r.real("_atkScale")?,
        r.text("_atkScaleKey")?,
        r.on("_updateAppendAtkScaleEachHit")?,
    );
    let (trace, others) = (
        r.text("_atkScaleKeyTraceTgt")?,
        r.text("_atkScaleKeyExcludeTraceTgt")?,
    );
    let (by_number, number) = (
        r.int("_compareTargetNumType")?,
        r.text("_atkScaleKeyCheckTargetNum")?,
    );
    let by_number = COMPARE.get(by_number as usize).map(|&(_, holds)| holds);
    let by_number = r.known(
        "_compareTargetNumType",
        by_number,
        Data("require a CompareType"),
    )?;
    let kind = Scaled {
        extra: r.on("_applyExtraAtkScale")?.then_some(extra),
        valid_key: r.word("_checkValidViaBBKey")?,
        trace: r.on("_applyAtkScaleTraceTgt")?.then_some(trace),
        others: r.on("_applyAtkScaleExcludeTraceTgt")?.then_some(others),
        number: r
            .on("_applyAtkScaleCheckTargetNum")?
            .then_some((by_number, number)),
    };
    r.hits(kind)
}
fn scattered(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let key = r.text("_projectileKey")?;
    let shot = r.prefabs.projectile(r.f, &key, reborrow(r.by))?;
    r.selects(Scattered(shot), false)
}
fn bounces(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    // Only BounceHitBehaviour asks for the next target, and only this movement goes there.
    let moves = |c: &Component<'_>| short(c.name) == "BouncedAdvancedMovement";
    let rule = Projectiles("require a BouncedAdvancedMovement beside it: P6");
    r.f.check(
        r.h.components.values().any(moves),
        "BounceHitBehaviour",
        rule,
    );
    let other = r.on("_dealHitWithOtherSelector")?;
    let rule = Projectiles("require no other selector: P6");
    r.f.check(!other, "_dealHitWithOtherSelector", rule);
    r.c.data.ignore(Unused::Native, &["_hitSelector"]);
    r.c.data
        .ignore(Unused::Battle, &["_overwritedMainEffectAfterFirstHit"]);
    let (chain, key) = (r.on("_isChainLightingUse")?, r.word("_bounceBBKey")?);
    let key = match chain {
        true => "max_target".into(),
        false => key.unwrap_or_else(|| "times".into()),
    };
    let (repeats, one) = (
        r.on("_allowRepetitionIfNoTarget")?,
        r.on("_fixAllowRepetitionIfNoTarget")?,
    );
    let fading = bounce::Fading {
        once: r.on("_onlyApplyAppendAtkScaleAfterStartBounceOnce")?,
        key: r.word("_bounceAtkScaleBlackboard")?,
        overwrite: r.on("_overWriteAtkScale")?,
    };
    let kind = bounce::Bounce {
        key,
        interval: r.real("_perDamageInterval")?,
        repeats: r.on("_bounceTimesAsDamageTimes")?,
        rate: r.real("_atkScaleRatePerBounce")?,
        from_board: r.word("_baseAtkScaleBlackboard")?.is_some(),
        fading: (!r.on("_notApplyBounceAtkScale")?).then_some(fading),
        only_last: r.on("_canSelectAllExceptTracetarget")?,
        again: repeats.then_some(if one { 1 } else { 2 }),
        hits_last: r.on("_hitTraceTargetIfNoOtherTarget")?,
        from_last: r.on("_useMapPosIfTargetInvalid")?,
        check: validator(r.f, r.h, &r.c.data, "_bounceConditionValidator", r.by.user)?,
        by_count: r.on("_sortTargetsByHitCountAsc")?,
        marks: r.on("_assignHasStartBounceToBB")?,
        only_alive: r.on("_dontHitWhenTargetDead")?,
    };
    r.selects(kind, false)
}
fn aura(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let own = [
        ("_checkVerifyTargetOnTick", 0),
        ("_trackSourceByCardUid", 0),
    ];
    r.c.data.flags(r.f, Projectiles, &own);
    r.c.data.unset(r.f, Projectiles, &["_buffs"]);
    let (own, ticks) = (r.on("_manuallyTickInterval")?, r.int("_tickInterval")?);
    let ticks = u32::try_from(ticks).ok().filter(|ticks| *ticks > 0);
    let ticks = r.known(
        "_tickInterval",
        ticks,
        Data("require a positive number of ticks"),
    )?;
    Ok(Arc::new(AuraHit {
        options: r.options()?,
        check: validator(r.f, r.h, &r.c.data, "_targetValidator", r.by.user)?,
        around: r.around()?,
        on_reach: r.on("_onlyCheckHitWhenReachTarget")?,
        harmless: r.on("_hitTargetNoDamage")?,
        ticks: if own { ticks } else { 10 },
    }))
}
fn adds(r: &mut Row<'_, '_, '_>) -> Checked<Arc<dyn ProjectilePart>> {
    let event = r.int("_ev")? as usize;
    let event = ProjectileEvent::ALL.get(event).copied();
    let rule = Projectiles("require an event before ON_PROJECTILE_TRIGGER (6): T14");
    let event = r.known("_ev", event, rule);
    let by = &mut *r.by;
    let templates = by.templates.as_deref_mut();
    let actions = actions(r.f, &r.c.data, by.board, by.user, templates);
    Ok(Arc::new(Adds {
        event: event?,
        actions: actions?,
        additive: !r.on("_overwriteActions")?,
        caches: r.on("_preprocessActionsForProjectile")?,
        again: r.on("_applyOnApplyAtkScaleToDamageNode")?,
    }))
}
