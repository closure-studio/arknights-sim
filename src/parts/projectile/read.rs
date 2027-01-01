//! Reads the classes and the parts of a projectile. What only its prefab knows it asks a [`ShotRow`] for.
use super::class::{Bounce, Lasso, Life, LifeType, Link, Simple};
use super::hit::{self, Around, Hit, Hits, Multi, Scaled};
use super::keyframes::Keyframes;
use super::movement::{
    Advanced, AttachTo, Bounced, Flight, Heading, MoveType, Movement, Moving, Paracurve, Reset,
    Spread, Turn, angle::Wave, course::Curves, grid,
};
use super::pull::{Net, Part, PullsTarget};
use super::selector::{self, Scattered, Selected, Selects, Tiles};
use super::{action::Adds, aura::AuraHit, bounce};
use crate::engine::action::ActionList;
use crate::engine::projectile::{ProjectileClass, ProjectilePart};
use crate::engine::{
    Blackboard, BlackboardValue, Forces, Fp, OptionsData, RangeData, Search, Shape, Validator,
};
use crate::entity::{MountKind, ProjectileData, ProjectileEvent};
use crate::parts::COMPARE;
use crate::parts::target::options::target_options;
use crate::parts::target::range::Colliders;
use crate::read::Rule::{self, Data, Projectiles};
use crate::read::{Fields, Result, Topic, Unused};
use std::sync::Arc;

/// A component of a projectile with what lies around it in the prefab.
pub(crate) trait ShotRow: Fields {
    /// Notes the `rule` that the field `name` breaks and reads on.
    fn check(&self, holds: bool, name: &'static str, rule: Rule);
    /// Fields that a run executes with one number only, and those that it executes empty.
    fn flags(&self, topic: Topic, wants: &[(&'static str, i32)]);
    fn unset(&self, topic: Topic, names: &[&'static str]);
    /// As many numbers as there are `axes`.
    fn vector(&self, name: &'static str, axes: &[&'static str]) -> Result<Vec<f32>>;
    /// Whether a turn of the body changes what one of its colliders covers.
    fn turned(&self) -> Result<bool>;
    /// Whether a part searches with colliders that turn with the body.
    fn searches_on_body(&self) -> bool;
    /// Whether its body is an object of its own that has colliders.
    fn has_loose_body(&self) -> Result<bool>;
    /// Whether one of its movements goes on to another target ([`ShotPart::Bounces`]).
    fn has_bounces(&self) -> bool;
    fn component_id(&self) -> i64;
    fn range(&self, name: &'static str) -> Result<Option<RangeData>>;
    /// Those of the component itself.
    fn colliders(&self) -> Result<Colliders>;
    fn wake_shapes(&self) -> Result<Option<Vec<Shape>>>;
    /// The selector of units, or of `tiles`.
    fn search(&self, name: &'static str, tiles: bool) -> Result<Option<Search>>;
    fn validator(&self, name: &'static str) -> Result<Option<Validator>>;
    fn buffs(&mut self, field: &'static str) -> Result<crate::engine::ability::BuffList>;
    /// Its `_actions`.
    fn actions(&mut self, preprocess: bool) -> Result<ActionList>;
    /// The FuncCurveMovementData on its object.
    fn curves(&self) -> Result<Curves>;
    /// The table with the forces of a pull.
    fn pull_forces(&self) -> Result<Forces>;
    /// The projectile that it launches by itself.
    fn child(&mut self, key: &str) -> Result<Arc<ProjectileData>>;
    fn launched(&mut self, name: &'static str) -> Result<Arc<ProjectileData>> {
        let key = self.word(name)?.unwrap_or_default();
        self.child(&key)
    }
}
pub(crate) type Row<'r> = dyn ShotRow + 'r;
pub(crate) type ClassReader = fn(&mut Row<'_>) -> Result<Arc<dyn ProjectileClass>>;
pub(crate) type PartReader = fn(&mut Row<'_>) -> Result<Arc<dyn ProjectilePart>>;

/// What is to be known of a class of parts before it is read.
#[derive(Clone, Copy)]
pub(crate) enum ShotPart {
    /// It only shows or sounds.
    Shown,
    Acts(PartReader),
    /// A group reads its child components and controller through their prefab references.
    Group,
    TimeSwitch,
    TargetSwitch,
    TileSwitch,
    StageSwitch,
    /// Its numbers go to the movement on the same object.
    Curves,
    /// It has colliders, which its body can turn.
    Shaped(PartReader),
    /// It is a movement that goes on to the next target of a BounceHitBehaviour.
    Bounces(PartReader),
}

impl Row<'_> {
    fn text(&mut self, name: &'static str) -> Result<String> {
        Ok(self.word(name)?.unwrap_or_default())
    }
    /// The number `value` of `name`, or a `rule` that it breaks.
    fn known<T>(&self, name: &'static str, value: Option<T>, rule: Rule) -> Result<T> {
        value.ok_or_else(|| self.reject(name, rule))
    }
    /// Seconds of the battle, which counts them as an FP. Some mean something below zero.
    fn time(&mut self, name: &'static str) -> Result<f32> {
        let time = self.real(name)?;
        let known = Some(time).filter(|time| time.abs() < 2147483648.);
        self.known(name, known, Data("require FP-representable seconds"))
    }
    fn life(&mut self, from_board: bool) -> Result<Life> {
        Ok(Life {
            kind: self.life_type("_lifeTimeType")?,
            time: self.time("_lifeTime")?,
            from_board,
        })
    }
    /// Of a class that can take it from its board.
    fn given_life(&mut self) -> Result<Life> {
        let from_board = self.truth("_getLifeTimeFromBB")?;
        self.life(from_board)
    }
    fn life_type(&mut self, name: &'static str) -> Result<LifeType> {
        Ok(match self.whole(name)? {
            0 => LifeType::Immediately,
            1 => LifeType::Limited,
            2 => LifeType::Infinity,
            // SimpleProjectile 29F03A0/29EFFDC, GetLifeValue<int> 6839D3C: CUSTOM uses the authored cap.
            3 if name == "_hitNumType" => LifeType::Limited,
            3 => return Err(self.reject(name, Projectiles("require no CUSTOM: P6"))),
            _ => return Err(self.reject(name, Data("require a LifeType"))),
        })
    }

    /// The class of BasicMovement around `kind`.
    pub fn movement<K: Moving>(&mut self, kind: K) -> Result<Arc<dyn ProjectilePart>> {
        let flight = self.flight()?;
        Ok(Arc::new(Movement { flight, kind }))
    }
    fn flight(&mut self) -> Result<Flight> {
        let fixed = self.truth("_flyToPredefinedLocation")?;
        let rule = Projectiles("require no predefined location: P6");
        self.check(!fixed, "_flyToPredefinedLocation", rule);
        let ratio = |ratio: f32, angle: f32| Spread::Ratio { ratio, angle };
        // 29DC240, in this order.
        let (part, angle) = (
            self.real("_sourceDirectionArcAngleRatio")?,
            self.real("_sourceToTargetArcAngle")?,
        );
        let by_face = self.truth("_adjustSourceToTargetArcAngleBySourceFace")?;
        let source = self.truth("_useSourceDirection")?;
        let source_random = self.truth("_useSourceDirectionRandomArcAngleStart")?;
        let source_ratio = self.truth("_useSourceDirectionArcAngleWithRatio")?;
        let away = self.truth("_awayFromSourceAsDirection")?;
        let to_random = self.truth("_useSourceToTargetRandomArcAngleStart")?;
        let to_ratio = self.truth("_useSourceToTargetArcAngleWithRatio")?;
        let target = self.truth("_useTargetDirection")?;
        let start = self.truth("_useStartToTarget")?;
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
        let reset = match self.truth("_resetToTracetargetMapPosV3")? {
            true => Reset::Target,
            false => Reset::Plane,
        };
        Ok(Flight {
            heading,
            keeps_heading: to_random || to_ratio,
            flat: self.truth("_flyToTargetLocationOnly")?,
            turns: self.turns()?,
            reaches_at_end: self.truth("_forceReachedWhenTimeup")?,
            reset_always: self.truth("_forceResetToTargetPosWhenReached")?,
            reset_without_target: self.truth("_resetToTargetPosWhenReached")?,
            reset,
            keeps_place: self.truth("_handleWithIBuildableTarget")?,
            checks_when_reached: self.truth("_fixOnProjectileReached")?,
            only_in_time: self.time("_onlyReachedInTime")?,
        })
    }
    /// How its body turns, if that changes what its colliders meet.
    fn turns(&mut self) -> Result<Option<Turn>> {
        let (flat, upright) = (
            self.truth("_freezeRotationXY")?,
            self.truth("_freezeRotationZ")?,
        );
        let exact = self.truth("_exactMatchCameraForward")?;
        let rotates = self.truth("_rotateToTarget")?;
        let turn = match (flat, upright) {
            (true, _) => Turn::Flat,
            (_, true) => Turn::Rising,
            _ if exact => Turn::Exact,
            _ => Turn::Camera,
        };
        let turns = rotates && (self.turned()? || self.searches_on_body());
        Ok(turns.then_some(turn))
    }
    fn wave(&mut self) -> Result<Wave> {
        let mut board = Blackboard::default();
        self.below("_moveTypeData", &mut |d| {
            d.each("data", &mut |row| {
                let key = row.word("key")?.unwrap_or_default();
                board.put(&key, BlackboardValue::Number(row.real("value")?));
                if row.word("valueStr")?.is_some_and(|text| !text.is_empty()) {
                    return Err(row.reject("valueStr", Data("require a number")));
                }
                Ok(())
            })
        })?;
        let number = |key| Fp::from_float(board.number(key).unwrap_or(1.));
        Ok(Wave {
            interval: number("interval"),
            most: board.int("cnt").unwrap_or(3),
            scale: number("speed_scale"),
        })
    }
    fn advanced(&mut self) -> Result<Advanced> {
        let way = match self.whole("_moveType")? {
            0 => MoveType::None,
            1 => MoveType::Trace,
            2 => MoveType::TraceInLifetime,
            3 => MoveType::Line,
            4 => MoveType::Direction,
            5 => MoveType::Distance,
            6 => MoveType::Angle(self.wave()?),
            8 => MoveType::Along(Arc::new(self.curves()?)),
            9 => MoveType::ToTarget(Arc::new(self.curves()?)),
            _ => {
                let rule = Projectiles("require no wave and no spiral: P6");
                return Err(self.reject("_moveType", rule));
            }
        };
        let later = self.real("_delayToReachAfterHit")? == 0.;
        self.check(later, "_delayToReachAfterHit", Projectiles("require 0: P6"));
        // 2ECFE88: by the numbers of UnityEngine.Random, and only of a body that is not the projectile itself.
        let offset = self.vector("_randomOffset", &["x", "y", "z"])?;
        let still = offset.iter().all(|v| *v == 0.) || !self.has_loose_body()?;
        let rule = Projectiles("require no random offset of its colliders");
        self.check(still, "_randomOffset", rule);
        let (step, last) = (self.real("_deltaSpeedPerSec")?, self.real("_finalSpeed")?);
        Ok(Advanced {
            way,
            speed: self.real("_speed")?,
            speed_key: self.word("_speedKey")?.map(Into::into),
            distance: self.real("_distance")?,
            comes_back: self.truth("_comeBack")?,
            back_scale: self.real("_comeBackSpeedScale")?,
            delay_to_start: self.real("_delayToStart")?,
            delay_after: self.time("_delayAfterReached")?,
            untrace: self.truth("_clearTraceTargetWhenReached")?,
            once: self.truth("_updateDelayTimeOnlyOnce")?,
            sharp: self.truth("_skipSmoothLerpDirection")?,
            inertia: self.truth("_addInertia")?,
            turn_speed: self.real("_turnSpeed")?,
            dynamic: self.truth("_useDynamicSpeed")?.then_some((step, last)),
            force_mount: self.truth("_forceUseTargetMountPoint")?,
            turns_early: self.truth("_rotateToTargetOnDelayToStart")?,
            stops_when_reached: self.truth("_fixProjectileHasReached")?,
        })
    }

    /// `contact`: whether they meet others as they fly, which goes by where a circle lies on its object. Those who
    /// look around them go by the object (2A99E38).
    fn around(&mut self, contact: bool) -> Result<Around> {
        if let Some(range) = self.range("_rangeToLoad")? {
            return Ok(Around {
                range: Some(range),
                own: Vec::new(),
            });
        }
        Ok(Around {
            range: None,
            own: self.own_shapes(contact)?,
        })
    }
    fn own_shapes(&mut self, contact: bool) -> Result<Vec<Shape>> {
        let mut own = self.colliders()?;
        let rule = Projectiles("require neither a scale nor a rotation");
        self.check(own.plain || own.shapes.is_empty(), "m_LocalScale", rule);
        if let Some(Shape::Circle { center, .. }) = own.shapes.first_mut().filter(|_| contact) {
            *center = (center.0 + own.offset.0, center.1 + own.offset.1);
        }
        Ok(own.shapes)
    }
    pub fn options(&mut self) -> Result<Arc<OptionsData>> {
        let mut options = None;
        self.below("_targetOptions", &mut |f| {
            options = Some(target_options(f)?);
            Ok(())
        })?;
        Ok(Arc::new(options.expect("it has been read")))
    }
    pub fn hits<K: hit::Dealing>(&mut self, kind: K) -> Result<Arc<dyn ProjectilePart>> {
        let passes = self.truth("_goThroughWall")?;
        let rule = Projectiles("require 1: no wall is modelled");
        self.check(passes, "_goThroughWall", rule);
        let (checks_range, purpose) = (
            self.truth("_checkHitRange")?,
            self.whole("_hitRangePurposeMask")?,
        );
        let rule = Projectiles("require 1, the purpose of the range that a unit is hit in");
        self.check(!checks_range || purpose == 1, "_hitRangePurposeMask", rule);
        let (on_reach, on_stop) = (
            self.truth("_onlyCheckHitWhenReachTarget")?,
            self.truth("_onlyCheckHitWhenStop")?,
        );
        let hit = Hit {
            options: self.options()?,
            around: self.around(!on_reach && !on_stop)?,
            on_reach,
            on_stop,
            own_purpose: self.truth("_overridePurposeMaskWithTargetOptions")?,
            ignores_scale: self.truth("_ignoreRangeScale")?,
            merges_motion: self.truth("_mergeTraceTargetMotion")?,
            passes_border: self.truth("_canFlyThroughTheDeathArea")?,
            takes_camouflaged: self.truth("_ignoreCamouflage")?,
            only_trace: self.truth("_onlyTraceTarget")?,
            except_trace: self.truth("_exceptTraceTarget")?,
            except_source: self.truth("_exceptSource")?,
            except_fliers: self.truth("_exceptFlyCharacter")?,
            only_marks: self.truth("_markReachedOnlyWhenTargetEnter")?,
            ignores_leaving: self.truth("_dontCheckTargetLeft")?,
            checks_range,
        };
        Ok(Arc::new(Hits { hit, kind }))
    }
    pub fn selects<K: selector::Choosing>(
        &mut self,
        kind: K,
        tiles: bool,
    ) -> Result<Arc<dyn ProjectilePart>> {
        let own = self.choice(tiles)?;
        Ok(Arc::new(Selected { own, kind }))
    }
    fn choice(&mut self, tiles: bool) -> Result<Selects> {
        let search = self.search("_selector", tiles)?;
        // Only the tile below the projectile needs none (2ECA464).
        let needs = !tiles || !self.truth("_onlyInputPos")?;
        let rule = Data("require a selector");
        self.check(search.is_some() || !needs, "_selector", rule);
        let shown = [
            "_effectsWhenSelect",
            "_effectsWhenSelectPredict",
            "_playAudioWhenSelect",
            "_selectEffectOnGround",
        ];
        self.ignore(Unused::Battle, &shown);
        Ok(Selects {
            search,
            resets_range: self.truth("_resetRangeSelectorByBB")?,
            ignores_scale: self.truth("_ignoreRangeScale")?,
            interval: self.time("_interval")?,
            interval_key: self.text("_intervalBbKey")?,
            waits_first: self.truth("_waitFirstPeriod")?,
            first: self.time("_firstPeriod")?,
            on_reach: self.truth("_onlyCheckHitWhenReachTarget")?,
            on_stop: self.truth("_onlyCheckHitWhenStop")?,
            except_trace: self.truth("_exceptTraceTarget")?,
            except_source: self.truth("_exceptSource")?,
            passing: self.truth("_hitPasserby")?,
            tolerant: self.truth("_ignoreSmallEps")?,
            times: self.whole("_limitedHitTimes")?,
            times_key: self.text("_limitedHitTimesBbKey")?,
            stops_when_used: self.truth("_stopWhenLimitedHitTimesUsedUp")?,
        })
    }
}

pub(in crate::parts) fn bounce(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(Bounce(r.life(false)?)))
}
pub(in crate::parts) fn simple(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(simple_fields(r)?))
}
/// Thorn2ExtraProjectile, which adds no field.
pub(in crate::parts) fn thorn2_extra(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(super::extra::Extra(simple_fields(r)?)))
}
/// Thorn2PolygonProjectile, which adds none either.
pub(in crate::parts) fn thorn2_polygon(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(super::polygon::Polygon(simple_fields(r)?)))
}
fn simple_fields(r: &mut Row<'_>) -> Result<Simple> {
    let key = r.word("_maxHitNumBBKey")?;
    // 29F0414: an empty one means `max_target`.
    let key = key.unwrap_or_else(|| "max_target".into());
    let from_board = r.truth("_getMaxHitNumFromBB")?;
    let (limited, zero) = (
        r.truth("_limitedMaxHitNumToSourceBlockedCnt")?,
        r.truth("_allowZeroBlockCntLimit")?,
    );
    Ok(Simple {
        life: r.given_life()?,
        hits: (r.life_type("_hitNumType")?, r.whole("_maxHitNum")?),
        hits_key: from_board.then_some(key),
        block_limit: limited.then_some(i32::from(!zero)),
        stops_at_max: r.truth("_stopAfterMaxHit")?,
        stops_at_first: r.truth("_stopAfterFirstHit")?,
        needs_source: r.truth("_stopWhenSourceInvalid")?,
        forces_at_end: r.truth("_alwaysHitTraceTargetInTheEnd")?,
        forces_on_reach: r.truth("_alwaysHitTraceTargetWhenReached")?,
        reaches_at_end: r.truth("_alwaysReachInTheEnd")?,
    })
}
fn link(r: &mut Row<'_>) -> Result<Link> {
    let (split, times) = (r.truth("_splitDamage")?, r.whole("_maxHitTimes")?);
    // 29DA640 divides the damage by the number of its hits, of which one without a limit has none.
    let rule = Projectiles("require no division of its damage by a number of hits: P6");
    r.check(!split || times <= 0, "_splitDamage", rule);
    Ok(Link {
        life: r.given_life()?,
        duration: r.time("_linkDuration")?,
        times,
        silenced: r.truth("_isSilenceable")?,
        keeps_hitting: r.truth("_keepHitTarget")?,
        spares_invincible: r.truth("_dontHitInvincibleTarget")?,
    })
}
pub(in crate::parts) fn harpoon_projectile(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    let delay = r.time("WAIT_CHECK_HIGNLAND")?;
    Ok(Arc::new(super::pull::Harpoon {
        base: link(r)?,
        level: r.whole("_pullForceLevel")?,
        offset: r.real("_pullSourceOffset")?,
        ends: r.truth("_stopAfterPulledBack")?,
        ignores_mass: r.truth("_ignoreTargetMess")?,
        highland: r.truth("_stopWhenCollideWithHighLand")?.then_some(delay),
        ignores_block: r.truth("_notInfluencedByBlock")?,
        from_board: r.truth("_pullToPosInBB")?,
        forces: r.pull_forces()?,
    }))
}

pub(in crate::parts) fn net(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(Net {
        base: link(r)?,
        prefix: r.text("_blackboardPrefix")?,
        level: r.whole("_pullForceLevel")?,
        parts: [
            Part {
                time: r.time("_firstPartTime")?,
                ends: r.truth("_stopAfterFirstPulledBack")?,
            },
            Part {
                time: r.time("_secondPartTime")?,
                ends: r.truth("_stopAfterSecondPulledBack")?,
            },
        ],
        keeps_place: r.truth("_allowInputTargetDead")?,
        offset: r.real("_secondPullSourceOffset")?,
        most_random: r.real("_maxRandomOffset")?,
        forces: r.pull_forces()?,
    }))
}
pub(in crate::parts) fn change_force(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::pull::ChangeForce(r.text("_tag")?)))
}
pub(in crate::parts) fn vortex(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let own = r.choice(false)?;
    // 2ECBFBC: `_castEffect` only shows.
    r.ignore(Unused::Battle, &["_castEffect"]);
    let kind = super::pull::Swirl {
        duration: r.time("_pullDuration")?,
        forces: r.pull_forces()?,
    };
    let base = Selected { own, kind };
    Ok(Arc::new(super::pull::Vortex { base }))
}
pub(in crate::parts) fn change_force_on_hit(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::pull::ChangeForceOnHit {
        radius: r.real("_radius")?,
        delta: r.whole("_deltaForceLevel")?,
    }))
}
pub(in crate::parts) fn pulls(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(PullsTarget {
        offset: r.real("_pullSourceOffset")?,
        duration: r.time("_pullDuration")?,
        forces: r.pull_forces()?,
    }))
}
pub(in crate::parts) fn laser_projectile(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(super::class::Laser {
        base: link(r)?,
        unlimited: r.truth("_unlimitedAlreadyHit")?,
        ignore_dead: r.truth("_ignoreTargetDead")?,
        immediate: r.truth("_hitIgnoreAttached")?,
    }))
}

pub(in crate::parts) fn lasso(r: &mut Row<'_>) -> Result<Arc<dyn ProjectileClass>> {
    Ok(Arc::new(Lasso {
        base: link(r)?,
        keeps_after_switch: r.truth("_keepWhenRallyPointLikeSwitch")?,
    }))
}

pub(in crate::parts) fn harpoon(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(
        Projectiles,
        &[
            ("_keepUpdateDirection", 0),
            ("_independentUpdateAfterReached", 0),
            ("_extendToLenth", 0),
        ],
    );
    r.ignore(Unused::Native, &["_keepUpdateTargetpos", "_extendLenth"]);
    let kind = super::movement::Harpoon {
        speed: r.real("_speed")?,
        acceleration: r.real("_acceleration")?,
        stay: r.truth("_stayWhenReached")?,
    };
    r.movement(kind)
}

pub(in crate::parts) fn net_catcher(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::NetCatcher {
        speed: r.real("_speed")?,
        acceleration: r.real("_acceleration")?,
    };
    r.movement(kind)
}

/// 2ED4EBC, 2ED50BC: RandomUtil.RandomVector3 drives the visual child, not either battle stream.
pub(in crate::parts) fn random_body(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(Projectiles, &[("_moveType", 1)]);
    r.vector("_randomRange", &["x", "y", "z"])?;
    advanced(r)
}

pub(in crate::parts) fn with_offset(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // The deferred return of AdvancedMovement would forget the offset.
    r.flags(Projectiles, &[("_comeBack", 0)]);
    let kind = super::movement::offset::WithOffset(r.advanced()?);
    r.movement(kind)
}

pub(in crate::parts) fn amiya(r: &mut Row<'_>, s2: bool) -> Result<Arc<dyn ProjectilePart>> {
    if s2 {
        // 2ED64F8: the prefab reader requires a visual-only body.
        r.ignore(Unused::Battle, &["_yAnimateOffset", "_yAnimateSpeed"]);
    }
    let time = r.real("_time")?;
    r.check(
        time > 0.,
        "_time",
        Projectiles("require positive tracking time"),
    );
    let kind = super::movement::Amiya {
        s2,
        time,
        duration: crate::engine::Fp::from_float(r.time("_startDuration")?),
        distance: r.real("_startDistance")?,
        z: r.real("_zOffset")?,
    };
    r.movement(kind)
}

pub(in crate::parts) fn bombd(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let base = r.advanced()?;
    // Comeback calls virtual OnInit (2ED2450), restarting the fall (2ED8B7C).
    r.check(
        !base.comes_back,
        "_comeBack",
        Projectiles("a second fall on return is not supported"),
    );
    let kind = super::movement::Bombd {
        base,
        time: r.real("_fallingTime")?,
        speed: r.real("_fallingSpeed")?,
    };
    r.movement(kind)
}

pub(in crate::parts) fn orbit(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(Projectiles, &[("_stopIfTargetDead", 1)]);
    let moving = r.truth("_rotateAndMoving")?;
    let world = r.truth("_rotateWithWorldPosition")?;
    r.check(
        !moving || world,
        "_rotateWithWorldPosition",
        Projectiles("require world position for a moving orbit"),
    );
    r.check(
        !r.turned()?,
        "_bodyTransform",
        Projectiles("require centered circles: orbit rotates the transform"),
    );
    r.ignore(Unused::Battle, &["_pointYAxisToTraceTarget"]);
    let radius = r.real("_projectileAroundRadius")?;
    let orbit = super::movement::Orbit {
        speed: r.real("_aroundSpeed")?,
        clockwise: r.truth("_clockwise")?,
        moving: moving.then_some(radius),
    };
    r.movement(orbit)
}

pub(in crate::parts) fn slowdown(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::movement::orbit::SlowDown {
        factor: 1. - r.real("_slowDownRatio")?,
        limit: r.real("_MaxRotateAngle")?,
    }))
}

pub(in crate::parts) fn cooldown_hit(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(Projectiles, &[("_exceptTraceTarget", 0)]);
    r.ignore(
        Unused::Battle,
        &[
            "_coolDownEffect",
            "_hitEffectOnProjectilePos",
            "_coolDownReadyEffectOnProjectilePos",
            "_allowEmptyMainEffect",
            "_setAsHitEffectParent",
            "_setBodyTransformAsCoolDownEffectParent",
        ],
    );
    Ok(Arc::new(hit::Cooldown {
        period: crate::parts::card::fixed(r, "_coolDown")?,
        options: r.options()?,
        validator: r.validator("_targetValidator")?,
        shapes: r.own_shapes(true)?,
        camouflage: r.truth("_ignoreCamouflage")?,
    }))
}

pub(in crate::parts) fn highland(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // 2EA0BCC/2EA0C5C: start and end are bits of TileTypesMask.
    let kinds =
        (i32::from(r.truth("_checkTileStart")?) << 3) | (i32::from(r.truth("_checkTileEnd")?) << 2);
    Ok(Arc::new(super::movement::Highland {
        turn: r.truth("_changeDirectionWhenHit")?,
        clear: r.truth("_clearTargetsAlreadyHitListWhenHit")?,
        distance: r.real("_hitDistance")?,
        eps: r.real("_hitEps")?,
        highland: r.truth("_checkHitHighland")?,
        edge: r.truth("_checkHitMapEdge")?,
        kinds,
    }))
}

pub(in crate::parts) fn grid_stop(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = grid::Conditional {
        base: r.advanced()?,
        highland: r.real("_highlandCheckOffset")?,
        hole: r.real("_holeCheckOffset")?,
    };
    r.movement(kind)
}
pub(in crate::parts) fn increase(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(grid::Increase(r.real("_initAtkScale")?)))
}
fn constant_direction(r: &mut Row<'_>) -> Result<Option<u8>> {
    if !r.truth("_useConstDirection")? {
        r.ignore(Unused::Native, &["_constDirection"]);
        return Ok(None);
    }
    let d = r.whole("_constDirection")?;
    r.check(
        (0..=4).contains(&d),
        "_constDirection",
        Projectiles("require a cardinal direction or E_NUM"),
    );
    Ok(Some(d as u8))
}

pub(in crate::parts) fn wall_bottom(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::wall::WallBottom {
        base: curve(r)?,
        own_grid: r.truth("_includeSourceGrid")?,
    };
    r.movement(kind)
}
pub(in crate::parts) fn edges(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::edges::Edges {
        base: r.advanced()?,
        rightwards: r.truth("_isLeftToRight")?,
        adjustable: r.truth("_overrideMovementAdjustable")?,
    };
    r.movement(kind)
}
pub(in crate::parts) fn on_new_tiles(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let shot = r.launched("_projectileKey")?;
    Ok(Arc::new(selector::OnNewTiles(shot)))
}
pub(in crate::parts) fn farthest(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = farthest_kind(r)?;
    r.movement(kind)
}
pub(in crate::parts) fn rebound(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::rebound::Rebound {
        base: farthest_kind(r)?,
        at_source: r.truth("_reboundWithCharSourceRoot")?,
        at_clone: r.truth("_reboundWithCharSourceClone")?,
    };
    r.movement(kind)
}
fn farthest_kind(r: &mut Row<'_>) -> Result<super::movement::farthest::Farthest> {
    r.flags(Projectiles, &[("_useEightWaysDirection", 0)]);
    let height = if r.truth("_withinAbilityRange")? {
        let height = r.whole("_targetHeightType")?;
        r.check(
            (0..=3).contains(&height),
            "_targetHeightType",
            Data("require a target height type from 0 to 3"),
        );
        Some(height as u8)
    } else {
        r.ignore(Unused::Native, &["_targetHeightType"]);
        None
    };
    Ok(super::movement::farthest::Farthest {
        base: r.advanced()?,
        direction: constant_direction(r)?,
        start_face: r.truth("_useStartDirection")?,
        target_face: r.truth("_useTargetDirection")?,
        toward: r.truth("_useDirToTarget")?,
        vertical: r.truth("_useVerticalDir")?,
        horizontal: r.truth("_useHorizontalDir")?,
        trace: r.truth("_useTraceTargetDirection")?,
        remove: r.truth("_removeTraceTargetAtStart")?,
        height,
    })
}

pub(in crate::parts) fn sector(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // All shipped sectors fly in a direction without consulting RangeDB (2EF27D8, 2EF2EAC).
    r.flags(Projectiles, &[("_moveType", 4), ("_withinAbilityRange", 0)]);
    r.check(
        !r.turned()?,
        "_bodyTransform",
        Projectiles("require centered circles: the sector rotates the root"),
    );
    let direction = constant_direction(r)?;
    r.ignore(
        Unused::Native,
        &[
            "_targetHeightType",
            "_useStartDirection",
            "_useDirToTarget",
            "_useVerticalDir",
            "_useHorizontalDir",
            "_removeTraceTargetAtStart",
            "_useEightWaysDirection",
            "_useTraceTargetDirection",
        ],
    );
    let mut base = r.advanced()?;
    // 2EF2F00, 2EF32F0: no _UpdateDynamicSpeed, always smooth after the step.
    base.dynamic = None;
    base.sharp = false;
    r.movement(super::movement::sector::Sector { base, direction })
}
pub(in crate::parts) fn scan(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::Scan(r.advanced()?);
    r.movement(kind)
}
pub(in crate::parts) fn scan_hits(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(selector::Scan {
        search: r.search("_scanSelector", false)?,
        interval: r.time("_interval")?,
    }))
}
pub(in crate::parts) fn advanced(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(plain(r)?)
}
/// An AdvancedMovement by its own class.
pub(crate) fn plain(r: &mut Row<'_>) -> Result<Arc<Movement<Advanced>>> {
    let (kind, flight) = (r.advanced()?, r.flight()?);
    Ok(Arc::new(Movement { flight, kind }))
}
/// 2EDE360 and 2EDE3B0: a serialized curve is never null, so it never is their default.
pub(crate) fn curves(d: &mut dyn Fields) -> Result<Curves> {
    let mut one = |curve, scale| Ok((Keyframes::read(d, curve, true)?, d.real(scale)?));
    Ok(Curves {
        speed: one("_curve", "_speed")?,
        offset: one("_offsetCurve", "_offsetScale")?,
        height: one("_zOffsetCurve", "_zOffsetScale")?,
        distance: d.real("_distanceX")?,
    })
}
pub(in crate::parts) fn token_relay(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::TokenRelay {
        base: r.advanced()?,
        token_height: r.real("_tokenHeight")?,
    };
    r.movement(kind)
}
pub(in crate::parts) fn thorn2_s2(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let mut base = r.advanced()?;
    // get_comeBack 2EF3B2C is always false.
    base.comes_back = false;
    let kind = super::movement::Thorn2S2 {
        base,
        speed: r.real("_extraMoveSpeed")?,
    };
    r.movement(kind)
}
fn curve(r: &mut Row<'_>) -> Result<Paracurve> {
    let (waits, delay) = (r.truth("_delayAfterReached")?, r.time("_delayTime")?);
    let raise = r.truth("_useRandomHeight")?;
    let heights = r.vector("_randomHeightRange", &["x", "y"])?;
    let kind = Paracurve {
        speed: r.real("_speed")?,
        raise: r.real("_raiseHeight")?,
        threshold: r.real("_noRaiseHeightThreshold")?,
        delay: waits.then_some(delay),
        once: r.truth("_updateDelayTimeOnlyOnce")?,
        comes_back: r.truth("_comeBack")?,
        back_scale: r.real("_comeBackSpeedScale")?,
        inverse: r.truth("_inverseParacurve")?,
        random_inverse: r.truth("_randomInverseParacurve")?,
        random_raise: raise.then_some((heights[0], heights[1])),
    };
    Ok(kind)
}
pub(in crate::parts) fn paracurve(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = curve(r)?;
    r.movement(kind)
}
pub(in crate::parts) fn brigid(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::Brigid {
        base: curve(r)?,
        options: r.options()?,
    };
    r.movement(kind)
}
/// The height and the offset of its body are only seen, as nothing that meets others lies on it.
pub(in crate::parts) fn narant_s3(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let loose = r.has_loose_body()?;
    let rule = Projectiles("require no collider on its body: P6");
    r.check(!loose, "_curveHeight", rule);
    let shown = [
        "_curveHeight",
        "_pitchOffsetBound",
        "_timeWhenReachMaxHeight",
        "_noCurveHeightThreshold",
        "_clockwiseOffset",
    ];
    r.ignore(Unused::Battle, &shown);
    let (waits, delay) = (r.truth("_delayAfterReached")?, r.time("_delayTime")?);
    let kind = super::movement::narant::Boomerang(Paracurve {
        speed: r.real("_speed")?,
        delay: waits.then_some(delay),
        once: r.truth("_updateDelayTimeOnlyOnce")?,
        comes_back: r.truth("_comeBack")?,
        back_scale: r.real("_comeBackSpeedScale")?,
        raise: 0.,
        threshold: 0.,
        inverse: false,
        random_inverse: false,
        random_raise: None,
    });
    r.movement(kind)
}
pub(in crate::parts) fn narant_s2(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::narant::Overshoot {
        base: r.advanced()?,
        time: r.time("_moveAheadTime")?,
        time_key: r.text("_moveAheadTimeKey")?,
        speed: r.real("_moveAheadSpeed")?,
    };
    r.movement(kind)
}
pub(in crate::parts) fn narant_hit(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let scale_key = r.text("m_comebackAtkScaleKey")?;
    r.hits(super::movement::narant::Returning { scale_key })
}
pub(in crate::parts) fn clemnt(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::movement::clemnt::EdgeStop {
        stops: r.truth("_stopProjectileIfNextGridNotPassable")?,
        highland: r.truth("_stopProjectileIfNextGridHighland")?,
        edges: r.truth("_stopProjectileIfBlockedEdge")?,
        distance: r.real("_hitDistance")?,
        eps: r.real("_hitEps")?,
    }))
}
fn fixed(r: &mut Row<'_>, name: &'static str) -> Result<Fp> {
    let mut raw = 0;
    r.below(name, &mut |f| {
        raw = f.wide("_serializedValue")?;
        Ok(())
    })?;
    Ok(Fp::from_raw(raw))
}
pub(in crate::parts) fn yato(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let own = r.choice(false)?;
    let reach = selector::yato::Reach {
        least: fixed(r, "_minDistance")?,
        most: fixed(r, "_maxDistance")?,
        interval: fixed(r, "_intervalDistance")?,
        unit: fixed(r, "_extandUnit")?,
    };
    Ok(Arc::new(selector::yato::Extending { own, reach }))
}
pub(in crate::parts) fn attach(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let (attached, mount) = (r.truth("_attachToMountPoint")?, r.whole("_mountPointType")?);
    let mount = u8::try_from(mount).ok().filter(|kind| *kind < 30);
    let mount = r.known("_mountPointType", mount, Data("require a MountPointType"))?;
    let waits = r.truth("_delayAfterReached")?;
    let delay = (r.time("_delayTime")?, r.time("_extraDelayTime")?);
    let kind = AttachTo {
        keeps: r.truth("_keepUpdate")?,
        mount: attached.then_some(MountKind(mount)),
        flat_mount: r.truth("_ignoreMountPointHeight")?,
        checks: r.truth("_checkReached")?,
        delay: waits.then_some(delay),
        once: r.truth("_updateDelayTimeOnlyOnce")?,
        delay_to_start: r.real("_delayToStart")?,
        at_once: r.truth("_immediatelyReach")?,
        ends_with_target: r.truth("_stopIfTargetDead")?,
        ends_when_gone: r.truth("_stopIfTargetDisappeared")?,
        follows: r.truth("_followTarget")?,
        looks_from_source: r.truth("_rotBySourceToTarget")?,
    };
    r.movement(kind)
}
fn bouncing(r: &mut Row<'_>) -> Result<Bounced> {
    let base = r.advanced()?;
    let kind = Bounced {
        follow: r.truth("_followLogicProjectile")?,
        base,
        later_speed: r.real("_speedAfterFirstReach")?,
        delay: r.real("_delayToBounce")?,
    };
    Ok(kind)
}
pub(in crate::parts) fn bounced(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = bouncing(r)?;
    let rule = Projectiles("require no way back of one that bounces: P6");
    r.check(!kind.base.comes_back, "_comeBack", rule);
    r.movement(kind)
}
pub(in crate::parts) fn bounced_curve(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::BouncedCurve {
        base: bouncing(r)?,
        raise: r.real("_raiseHeight")?,
        first_only: r.truth("_raiseOnlyOnFirstSegment")?,
        fixed: r.truth("_fixBaseOnTick")?,
    };
    r.movement(kind)
}

pub(in crate::parts) fn single_funnel(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::funnel::FunnelHit {
        options: r.options()?,
        single: Some(r.truth("_waitFirstPeriod")?),
        still: false,
        burst: None,
    }))
}
pub(in crate::parts) fn bursting_funnel(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(Projectiles, &[("_waitFirstPeriod", 0)]);
    let keys = r.words("_projectileKeys")?;
    let start = r.whole("_startIndex")? as usize;
    if start >= keys.len() {
        return Err(r.reject(
            "_startIndex",
            Projectiles("require an index into _projectileKeys"),
        ));
    }
    let shots = keys.iter().map(|key| r.child(key)).collect::<Result<_>>()?;
    let actions = r.actions(false)?;
    Ok(Arc::new(super::funnel::FunnelHit {
        options: r.options()?,
        single: None,
        still: false,
        burst: Some(super::funnel::Burst {
            start,
            shots,
            actions,
        }),
    }))
}
pub(in crate::parts) fn funnel(r: &mut Row<'_>, still: bool) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(Projectiles, &[("_waitFirstPeriod", 0)]);
    Ok(Arc::new(super::funnel::FunnelHit {
        options: r.options()?,
        single: None,
        still,
        burst: None,
    }))
}
pub(in crate::parts) fn hover(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let kind = super::movement::hover::Hover {
        speed: r.real("_speed")?,
        radius: r.real("_radius")?,
        keeps: r.truth("_initKeepLastDirection")?,
    };
    r.movement(kind)
}
pub(in crate::parts) fn hit(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.hits(hit::Plain)
}
pub(in crate::parts) fn laser(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let width = r.real("_laserWidth")?;
    r.check(
        width > 0.,
        "_laserWidth",
        Projectiles("require a positive width"),
    );
    let interval = r.time("_updateBoxColliderInterval")?;
    r.check(
        interval <= 0.,
        "_updateBoxColliderInterval",
        Projectiles("require <= 0: periodic 3D laser resize is not modelled"),
    );
    // 2EADDFC/2EAE04C: the same layer, fixed-event priorities and leave callback as HitBehaviour.
    let hit = Hit {
        options: r.options()?,
        around: Around {
            range: None,
            own: Vec::new(),
        },
        own_purpose: r.truth("_overridePurposeMaskWithTargetOptions")?,
        takes_camouflaged: r.truth("_ignoreCamouflage")?,
        except_trace: r.truth("_exceptTraceTarget")?,
        on_reach: false,
        on_stop: false,
        ignores_scale: false,
        merges_motion: false,
        passes_border: false,
        only_trace: false,
        except_source: false,
        except_fliers: false,
        only_marks: false,
        ignores_leaving: false,
        checks_range: false,
    };
    Ok(Arc::new(hit::Laser {
        base: Hits {
            hit,
            kind: hit::Plain,
        },
        width,
        start: r.truth("_useStartMapPosAsSource")?,
        refresh: r.truth("_alsoUpdateStartPosition")?,
    }))
}

pub(in crate::parts) fn multi(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let once_reached = r.truth("_hitAfterReached")?;
    let wake = r.wake_shapes()?;
    r.hits(Multi { once_reached, wake })
}
pub(in crate::parts) fn scaled(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let extra = (
        r.real("_atkScale")?,
        r.text("_atkScaleKey")?,
        r.truth("_updateAppendAtkScaleEachHit")?,
    );
    let (trace, others) = (
        r.text("_atkScaleKeyTraceTgt")?,
        r.text("_atkScaleKeyExcludeTraceTgt")?,
    );
    let (by_number, number) = (
        r.whole("_compareTargetNumType")?,
        r.text("_atkScaleKeyCheckTargetNum")?,
    );
    let by_number = COMPARE.get(by_number as usize).map(|&(_, holds)| holds);
    let by_number = r.known(
        "_compareTargetNumType",
        by_number,
        Data("require a CompareType"),
    )?;
    let kind = Scaled {
        extra: r.truth("_applyExtraAtkScale")?.then_some(extra),
        valid_key: r.word("_checkValidViaBBKey")?,
        trace: r.truth("_applyAtkScaleTraceTgt")?.then_some(trace),
        others: r.truth("_applyAtkScaleExcludeTraceTgt")?.then_some(others),
        number: r
            .truth("_applyAtkScaleCheckTargetNum")?
            .then_some((by_number, number)),
    };
    r.hits(kind)
}
pub(crate) fn tile_mark(r: &mut (impl Fields + ?Sized)) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(selector::Marker::Target(r.whole("_mask")?)))
}
pub(in crate::parts) fn area_mark(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(selector::Marker::Area {
        env: r.text("_envSystemKey")?,
        range: r.range("_rangeToLoad")?,
        key: r.text("_rangeId")?,
        time: r.text("_timeBlackboardKey")?,
        value: r.whole("_valueToMark")?,
    }))
}
pub(in crate::parts) fn chain(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(
        Projectiles,
        &[
            ("_onlyCheckHitWhenStop", 0),
            ("_selectTargetOnce", 0),
            ("_finishIfNoTarget", 0),
        ],
    );
    let mut own = r.choice(false)?;
    r.below("_rangeToLoad", &mut |ptr| {
        let file = ptr.whole("m_FileID")?;
        let path = ptr.wide("m_PathID")?;
        let range = own.search.as_ref().and_then(|s| s.range.as_ref());
        if file != 0 || path != 0 && range.is_none_or(|r| r.path != path.into()) {
            return Err(ptr.reject(
                "m_PathID",
                Projectiles("require the selector's own range or null"),
            ));
        }
        // 2E9E6A0: the chain's own reset always applies range_scale.
        if path != 0 {
            if own.resets_range {
                return Err(ptr.reject("m_PathID", Projectiles("require only one range reset")));
            }
            own.resets_range = true;
            own.ignores_scale = false;
        }
        Ok(())
    })?;
    r.ignore(
        Unused::Battle,
        &["_playChainEffectAndAudioAfterSelectTarget"],
    );
    let kind = selector::Chain {
        factor: r.real("_atkScale")?,
        prefix: r.truth("_useChainPrefix")?,
    };
    let free = r.validator("_freeJumpValidator")?;
    let boost = r.validator("_atkScaleUpValidator")?;
    if free.is_some() || boost.is_some() {
        let kind = selector::ValidatedChain {
            base: kind,
            free,
            boost,
        };
        return Ok(Arc::new(Selected { own, kind }));
    }
    Ok(Arc::new(Selected { own, kind }))
}

/// RayS2Behaviour.GatherBuffs 2EB8A88.
pub(in crate::parts) fn ray(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(selector::Ray {
        buffs: r.buffs("_buffsToToken")?,
        mark: r.text("_buffkey")?,
    }))
}
pub(in crate::parts) fn shpkg_burst(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.selects(selector::shpkg::Burst, false)
}
pub(in crate::parts) fn shpkg_ray(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.selects(selector::shpkg::Ray, false)
}
pub(in crate::parts) fn selects(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.selects(selector::Plain, false)
}
/// WangStoneHitBehaviour, whose effect only shows.
pub(in crate::parts) fn stone(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.ignore(Unused::Battle, &["_triggeredEffect"]);
    let own = r.choice(false)?;
    // 2ECCD34 asks its base, which no stone tells to wait for the end of its flight.
    let rule = Projectiles("require a stone that checks on its clock");
    r.check(!own.on_reach, "_onlyCheckHitWhenReachTarget", rule);
    let rule = Projectiles("require a stone that checks on its clock");
    r.check(!own.on_stop, "_onlyCheckHitWhenStop", rule);
    Ok(Arc::new(selector::stone::StoneHit {
        own,
        bursts: [
            r.search("_explodeSelector", false)?,
            r.search("_extraExplodeSelector", false)?,
            r.search("_combineExplodeSelector", false)?,
        ],
        on_root: r.truth("_checkTargetRootTile")?,
    }))
}
pub(in crate::parts) fn distance_hits(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let interval = crate::parts::card::fixed(r, "_distanceInterval")?;
    let most = crate::parts::card::fixed(r, "_distanceMax")?;
    // 2EA47D0 never asks the timer of its base.
    let base = Selected {
        own: r.choice(false)?,
        kind: selector::Plain,
    };
    Ok(Arc::new(selector::ByDistance {
        base,
        interval,
        most,
    }))
}
fn allied(r: &mut Row<'_>) -> Result<super::polygon::Allied> {
    let allies = r.search("_allySelector", false)?;
    // 2EBF1F4 asks it without a check.
    allies
        .map(super::polygon::Allied)
        .ok_or_else(|| r.reject("_allySelector", Data("require a selector")))
}
pub(in crate::parts) fn selects_enclosed(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.ignore(Unused::Battle, &["_audioSignal"]);
    let kind = super::polygon::Enclosing(allied(r)?);
    r.selects(kind, false)
}
pub(in crate::parts) fn increase_by_time(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // 2EB5D14 scales the object itself.
    let field = "_syncProjectileScaleBbKey";
    let scaled = r.word(field)?.is_some_and(|key| !key.is_empty());
    r.check(
        !scaled,
        field,
        Projectiles("require no scale from its board: P6"),
    );
    let mut groups = Vec::new();
    r.each("_bbGroups", &mut |f| {
        let mut key = |name| Ok(f.word(name)?.unwrap_or_default());
        groups.push([
            key("blackboardKey")?,
            key("increaseValueKey")?,
            key("maxValueKey")?,
        ]);
        Ok(())
    })?;
    Ok(Arc::new(super::polygon::Increase {
        groups,
        after_reach: r.truth("_onlyIncreaseReached")?,
        interval: (
            r.word("_intervalKey")?.unwrap_or_default(),
            r.real("_interval")?,
        ),
    }))
}
pub(in crate::parts) fn force_hits(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let force = r.truth("_forceHit")?;
    r.selects(selector::Force(force), false)
}
pub(in crate::parts) fn tiles(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let below = r.truth("_onlyInputPos")?;
    r.selects(Tiles(below), true)
}
pub(in crate::parts) fn scattered(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let shot = r.launched("_projectileKey")?;
    r.selects(Scattered(shot), false)
}
pub(in crate::parts) fn bounces(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // Nobody else asks for the next target, and only such a movement goes there.
    let rule = Projectiles("require a movement beside it that bounces: P6");
    r.check(r.has_bounces(), "BounceHitBehaviour", rule);
    let other = r.truth("_dealHitWithOtherSelector")?;
    let rule = Projectiles("require no other selector: P6");
    r.check(!other, "_dealHitWithOtherSelector", rule);
    r.ignore(Unused::Native, &["_hitSelector"]);
    r.ignore(Unused::Battle, &["_overwritedMainEffectAfterFirstHit"]);
    let (chain, key) = (r.truth("_isChainLightingUse")?, r.word("_bounceBBKey")?);
    let key = match chain {
        true => "max_target".into(),
        false => key.unwrap_or_else(|| "times".into()),
    };
    let (repeats, one) = (
        r.truth("_allowRepetitionIfNoTarget")?,
        r.truth("_fixAllowRepetitionIfNoTarget")?,
    );
    let fading = bounce::Fading {
        once: r.truth("_onlyApplyAppendAtkScaleAfterStartBounceOnce")?,
        key: r.word("_bounceAtkScaleBlackboard")?,
        overwrite: r.truth("_overWriteAtkScale")?,
    };
    let kind = bounce::Bounce {
        key,
        interval: r.time("_perDamageInterval")?,
        repeats: r.truth("_bounceTimesAsDamageTimes")?,
        rate: r.real("_atkScaleRatePerBounce")?,
        from_board: r.word("_baseAtkScaleBlackboard")?.is_some(),
        fading: (!r.truth("_notApplyBounceAtkScale")?).then_some(fading),
        only_last: r.truth("_canSelectAllExceptTracetarget")?,
        again: repeats.then_some(if one { 1 } else { 2 }),
        hits_last: r.truth("_hitTraceTargetIfNoOtherTarget")?,
        from_last: r.truth("_useMapPosIfTargetInvalid")?,
        check: r.validator("_bounceConditionValidator")?,
        by_count: r.truth("_sortTargetsByHitCountAsc")?,
        marks: r.truth("_assignHasStartBounceToBB")?,
        only_alive: r.truth("_dontHitWhenTargetDead")?,
    };
    r.selects(kind, false)
}
pub(in crate::parts) fn snapshot(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.ignore(
        Unused::Battle,
        &["_tileEffectKeyOnBorn", "_tileEffectKeyOnStop"],
    );
    Ok(Arc::new(super::aura::Snapshot {
        range: r.range("_targetRange")?,
        reanchor: r.truth("_reanchorWhenMoved")?,
    }))
}
/// SourceGraphicFollowBehaviour (cs 1043225): 2EC44FC shows its source in the place of the projectile.
pub(in crate::parts) fn graphic_follow(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // 2BD0230 → 2BAF888: Unit.OnLateTick turns the follower, once its animator has ticked.
    let turns = r.truth("_faceToMoveDirection")?;
    let rule = Projectiles("require the late tick of a unit");
    r.check(!turns, "_faceToMoveDirection", rule);
    r.ignore(
        Unused::Battle,
        &["_follower", "_priority", "_policy", "_restoreOnEnd"],
    );
    Ok(Arc::new(super::graphic_follow::Carries))
}
pub(in crate::parts) fn reach_condition(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let on = r.whole("_reachOn")?;
    let distance = if on & 1 != 0 {
        Some(fixed(r, "_distanceMax")?)
    } else {
        r.ignore(Unused::Native, &["_distanceMax"]);
        None
    };
    let mut options = None;
    if on & 4 != 0 {
        r.below("_options", &mut |f| {
            options = Some(crate::parts::target::tile::Options::read(f)?);
            Ok(())
        })?;
    } else {
        r.ignore(Unused::Native, &["_options"]);
    }
    Ok(Arc::new(super::condition::Reach {
        distance,
        highland: on & 2 != 0,
        options,
        leaves_first: r.truth("_ignoreInitialTile")?,
    }))
}
pub(in crate::parts) fn with_skill(_: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::condition::WithSkill))
}
pub(in crate::parts) fn respawn(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let range = r.range("_targetRange")?;
    // 2EB8EFC stores the id, but geometry comes from the live character (2EB9B78).
    r.ignore(Unused::Native, &["_replacedRangeIdKey"]);
    let direction = r.text("_sharedBlackboardLocatedDirBBKey")?;
    let track = r.truth("_trackSourceByCardUid")?;
    let verify = r.truth("_checkVerifyTargetOnTick")?;
    let buffs = r.buffs("_buffs")?;
    Ok(Arc::new(super::aura::Respawn {
        base: read_aura(r)?,
        range,
        direction,
        track,
        verify,
        buffs,
    }))
}
#[derive(Debug)]
struct Summon {
    key: String,
    mode: crate::stage::map::MotionMode,
    wait: f32,
    offset: f32,
    avoid: bool,
    harmless: bool,
    killed: bool,
}
pub(in crate::parts) fn summon(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    summon_fields(r)
}
fn summon_fields(r: &mut (impl Fields + ?Sized)) -> Result<Arc<dyn ProjectilePart>> {
    use crate::stage::map::MotionMode;
    let mode = match r.number("_motionMode", &[("WALK", 0), ("FLY", 1)])? {
        0 => MotionMode::Walk,
        1 => MotionMode::Fly,
        _ => return Err(r.reject("_motionMode", Data("require WALK or FLY"))),
    };
    Ok(Arc::new(Summon {
        key: r.word("_enemyKey")?.unwrap_or_default(),
        mode,
        wait: r.real("_waitTime")?,
        offset: r.real("_spawnOffset")?,
        avoid: r.truth("_avoidHighland")?,
        harmless: r.truth("_unharmful")?,
        killed: r.truth("_alwaysCountAsKilled")?,
    }))
}
// [uc]projectiles/projectile_enemy_crgun, component 1958503805336508115 (absent from both small exports).
#[cfg(test)]
pub(crate) fn crgun_summon() -> Arc<dyn ProjectilePart> {
    assert!(matches!(
        crate::parts::find(crate::parts::PROJECTILE_PARTS, "SummonEnemyBehaviour"),
        Some(ShotPart::Acts(_))
    ));
    let file =
        std::path::Path::new("tests/schedule/projectile_enemy_crgun.1958503805336508115.json");
    crate::read::Log::load(|log| {
        let row = log.json(file)?;
        let mut o = crate::read::Field::root(log, file, &row).object()?;
        let part = summon_fields(&mut o)?;
        o.close();
        Ok(part)
    })
    .unwrap()
}

impl ProjectilePart for Summon {
    /// OnProjectileBorn 2EC8020. The host of the summon and the object it follows are different.
    fn born(&self, b: &mut crate::engine::BattleController, me: crate::entity::PartRef) {
        use crate::engine::{
            ObjectPtr,
            scheduler::summon::{RouteSpawn, RuntimeSpawn},
        };
        let shot = me.projectile;
        let board = b.board(Some(&b.shot(shot).payload.board));
        let key = board.text("enemy_key").unwrap_or(&self.key).to_owned();
        if key.is_empty() {
            return;
        }
        let Some(host) = b.shot_source(shot) else {
            eprintln!("SummonEnemyBehaviour: no source");
            return;
        };
        let end = b.shot_target(shot).map(|id| b.grid(id)).or_else(|| {
            b.shot(shot)
                .trace_at
                .map(|(x, y)| crate::stage::GridPosition::from_vector_position(x, y))
        });
        let Some(end) = end else {
            eprintln!("SummonEnemyBehaviour: no destination");
            return;
        };
        let p = RuntimeSpawn {
            host: Some(host),
            start: b.grid(host),
            end,
            mode: self.mode,
            wait: self.wait,
            offset: board.number("offset_bound").unwrap_or(self.offset),
            avoid_highland: self.avoid,
            custom: None,
            grant: None,
            spawn: RouteSpawn {
                harmless: self.harmless,
                always_killed: self.killed,
                summon: true,
                ..Default::default()
            },
        };
        if let Some(id) = b.spawn_runtime(b.current_sid(), &key, p) {
            if !b.unit(id).class.follows_object() {
                eprintln!("{key} is not a BObjectFollowerEnemy");
                return;
            }
            let host = crate::parts::unit::followers::Host(ObjectPtr::new(b, shot));
            b.unit_mut(id).own.add(host);
        }
    }
}

pub(in crate::parts) fn forcer(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(super::aura::Forcer(plain_aura(r)?)))
}
pub(in crate::parts) fn growing(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // OnTick 2EBAE64 grows a CircleRange alone.
    let circle = |radius| Shape::Circle {
        center: (0., 0.),
        radius,
    };
    let grows = r.range("_rangeToLoad")?.is_some_and(|range| {
        range.class.extended(&[circle(1.)], Fp::from(1)) == Some(vec![circle(2.)])
    });
    r.check(
        grows,
        "_rangeToLoad",
        Projectiles("require an extendable CircleRange"),
    );
    Ok(Arc::new(super::aura::Growing {
        base: plain_aura(r)?,
        per_second: r.real("_scalePerSecond")?,
        shown: r.word("_effectKey")?.is_some(),
    }))
}
pub(in crate::parts) fn aura(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(plain_aura(r)?))
}
fn plain_aura(r: &mut Row<'_>) -> Result<AuraHit> {
    let own = [
        ("_checkVerifyTargetOnTick", 0),
        ("_trackSourceByCardUid", 0),
    ];
    r.flags(Projectiles, &own);
    r.unset(Projectiles, &["_buffs"]);
    read_aura(r)
}
fn read_aura(r: &mut Row<'_>) -> Result<AuraHit> {
    let (own, ticks) = (r.truth("_manuallyTickInterval")?, r.whole("_tickInterval")?);
    let ticks = u32::try_from(ticks).ok().filter(|ticks| *ticks > 0);
    let ticks = r.known(
        "_tickInterval",
        ticks,
        Data("require a positive number of ticks"),
    )?;
    Ok(AuraHit {
        options: r.options()?,
        check: r.validator("_targetValidator")?,
        around: r.around(true)?,
        enable_on_reach: r
            .truth("_onlyCheckHitWhenReachTarget")?
            .then(|| r.component_id().into()),
        harmless: r.truth("_hitTargetNoDamage")?,
        ticks: if own { ticks } else { 10 },
    })
}
pub(in crate::parts) fn cache_atk(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    use super::cache_atk::{CacheAtk, Growth};
    let increase = if r.truth("_increaseByTime")? {
        Some(Growth {
            interval: (r.text("_intervalKey")?, r.time("_interval")?),
            value: (r.text("_increaseValueKey")?, r.real("_increaseValue")?),
            max: (
                r.text("_maxIncreaseValueKey")?,
                r.real("_maxIncreaseValue")?,
            ),
        })
    } else {
        r.ignore(
            Unused::Native,
            &[
                "_intervalKey",
                "_interval",
                "_increaseValueKey",
                "_increaseValue",
                "_maxIncreaseValueKey",
                "_maxIncreaseValue",
            ],
        );
        None
    };
    Ok(Arc::new(CacheAtk {
        increase,
        after_reach: r.truth("_onlyIncreaseReached")?,
        offset: r.time("_firstIntervalOffset")?,
    }))
}

pub(in crate::parts) fn adds(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let event = r.whole("_ev")? as usize;
    let event = ProjectileEvent::ALL.get(event).copied();
    let rule = Projectiles("require a projectile event 0..6");
    let event = r.known("_ev", event, rule);
    let caches = r.truth("_preprocessActionsForProjectile")?;
    let actions = r.actions(caches);
    Ok(Arc::new(Adds {
        event: event?,
        actions: actions?,
        additive: !r.truth("_overwriteActions")?,
        caches,
        again: r.truth("_applyOnApplyAtkScaleToDamageNode")?,
    }))
}
