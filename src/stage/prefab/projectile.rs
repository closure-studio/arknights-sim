//! Reads the prefab of a projectile. The registry has a line for each class and part, and `parts` reads them.
use super::ability::{component_actions, resolved, validator};
use super::common::short;
use super::*;
use crate::engine::action::ActionList;
use crate::engine::projectile::ProjectilePart;
use crate::engine::{Blackboard, Forces, RangeData, Search, Shape, Validator};
use crate::entity::{BaseFields, Controller, ProjectileData};
use crate::math::EPS;
use crate::parts::node::{Templates, User};
use crate::parts::projectile::Shown;
use crate::parts::projectile::movement::course::Curves;
use crate::parts::projectile::read::{ShotPart, ShotRow};
use crate::parts::registry::named;
use crate::parts::target::range::Colliders;
use crate::parts::{PROJECTILE_PARTS, PROJECTILES};
use crate::read::Rule::Projectiles;

mod grouped;

/// The components of the engine that only show.
const NATIVE: [&str; 3] = ["SpriteRenderer", "TrailRenderer", "Transform"];

/// What a projectile is read for: the board and the templates of whoever launches it.
pub(crate) struct Launcher<'r, 't> {
    pub board: &'r Blackboard,
    pub user: User<'r>,
    pub templates: Option<&'r mut Templates<'t>>,
    /// The projectiles that launch it by themselves, the last one first.
    pub within: Option<&'r Within<'r>>,
}
pub(crate) struct Within<'r> {
    key: &'r str,
    by: Option<&'r Within<'r>>,
}
struct Row<'r, 'a, 't> {
    f: &'r Faults<'r>,
    h: &'a Hierarchy<'a>,
    c: &'a Component<'a>,
    /// The object of its `_bodyTransform`.
    body: usize,
    key: &'r str,
    prefabs: &'r PrefabData,
    ranges: &'r std::cell::RefCell<std::collections::BTreeMap<i64, RangeData>>,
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
        let mut within = std::iter::successors(by.within, |own| own.by);
        if within.any(|own| own.key == key) {
            return Err(f.reject(key, Data("require no projectile that launches itself")));
        }
        let missing = || f.reject(key, Projectiles("require the prefab of this projectile"));
        let record = self
            .value(by.user.log, AssetKind::Projectile, key)?
            .ok_or_else(missing)?;
        self.with_hierarchy(by.user.log, record, |h| {
            read(&f.below(&format!("{key} ")), h, key, self, by)
        })
    }
}

/// The registered part that a component is.
fn part(c: &Component<'_>) -> Option<(&'static str, ShotPart)> {
    let name = match c.name {
        "Torappu.Battle.CacheAtkToBBBehaviour" => "CacheAtkToBBBehaviour",
        "Torappu.Battle.ScaleAtkScaleViaTimeRatioBehaviour" => "ScaleAtkScaleViaTimeRatioBehaviour",
        "Torappu.Battle.ProjectileTileMarkBehaviour" => "ProjectileTileMarkBehaviour",
        name => name.strip_prefix(PARTS)?,
    };
    named(PROJECTILE_PARTS, name)
}
const PARTS: &str = "Torappu.Battle.Projectiles.";
// 2EA6844: gathered independently of the projectile's own _mainEffect.
const EFFECTS: &[&str] = &[
    "_effectsWhenStart",
    "_effectsWhenReached",
    "_effectsWhenHit",
    "_effectsToTargetWhenStart",
    "_effectsToTileWhenStart",
    "_effectsWhenStop",
    "_effectOnTrigger",
];
/// Whether the part that refers to it reads it, or nothing that decides the battle does.
fn read_elsewhere(name: &str) -> bool {
    let validates = |name: &str| !name.contains('.') && name.ends_with("Validator");
    NATIVE.contains(&name)
        || name.ends_with("Collider2D")
        || name == "CircleColliderOverlapFixed"
        // 2B49374: a disabled search, not a behaviour of the projectile (29E8D20).
        || name == "Torappu.Battle.NeverTrigger"
        // 29E8D20, 2B49758, 2B4A46C: not a projectile behaviour; hit parts read the selector.
        || name == "Torappu.Battle.SelectorTrigger"
        || !name.starts_with(PARTS) && (modes::is_range(name) || modes::is_selector(name))
        || name.strip_prefix("Torappu.Battle.").is_some_and(validates)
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
    let (name, class) =
        named(PROJECTILES, name).ok_or_else(|| f.reject(name, Projectiles("not registered")))?;
    let path = f.below(&format!("{name}."));
    let children = own
        .data
        .on(&path, Projectiles, "_containsChildrenBehaviours")?;
    // Whether or not anything moves it.
    let body = own.data.get("_bodyTransform");
    let body = body.and_then(|body| body.component(h, "Transform", |c| c.name == "Transform"));
    let rule = Data("require the Transform of an object of this prefab");
    let body = body.map_err(|_| path.reject("_bodyTransform", rule));
    let mut broken = body.as_ref().err().copied();
    let body = body.ok().flatten().map_or(0, |body| body.owner);
    let ranges = Default::default();
    let mut parts: Vec<(&str, Arc<dyn ProjectilePart>)> = Vec::new();
    let mut shape_nodes = Vec::new();
    let visual = |node| {
        node != 0
            && !h.components.values().any(|c| {
                (c.name.ends_with("Collider2D") || modes::is_range(c.name))
                    && h.chain(c.owner).any(|p| p == node)
            })
    };
    let mut has_body = false;
    for c in h.components.values().filter(|c| c.id != own.id) {
        if let Kind::Rigidbody2D(rigid) = &c.kind {
            f.check(
                c.owner == 0 && rigid.simulated && rigid.kind == 1,
                "Rigidbody2D",
                Projectiles("require a simulated kinematic root body"),
            );
            has_body = true;
            continue;
        }
        // 3E78CD0–3E78F14: TweenRotate animates its Transform; it is not a Projectile.Behaviour.
        if c.name == "Torappu.TweenRotate" {
            f.check(
                visual(c.owner),
                "TweenRotate.m_GameObject",
                Projectiles("require a visual child without collision geometry"),
            );
            continue;
        }
        if matches!(
            c.name,
            "Torappu.Battle.Projectiles.AmiyaDefaultMovement"
                | "Torappu.Battle.Projectiles.AmiyaS2Movement"
        ) {
            f.check(
                by.within.is_none(),
                short(c.name),
                Projectiles("require a launch mount, not a parent projectile position"),
            );
        }
        if matches!(
            c.name,
            "Torappu.Battle.Projectiles.AdvancedMovementWithRandomBodyOffset"
                | "Torappu.Battle.Projectiles.AmiyaS2Movement"
                | "Torappu.Battle.Projectiles.BombdMovement"
        ) {
            path.check(
                visual(body),
                "_bodyTransform",
                Projectiles("require a separate visual body without collision geometry"),
            );
        }
        let Some((part_name, part)) = part(c) else {
            if !read_elsewhere(c.name) {
                let rule = Projectiles("not registered");
                broken = Some(f.reject(short(c.name), rule));
            }
            continue;
        };
        // A movement controller is a FriendComponent, not a Projectile.Behaviour, and the curves are neither.
        if matches!(
            part,
            ShotPart::TimeSwitch
                | ShotPart::TargetSwitch
                | ShotPart::TileSwitch
                | ShotPart::StageSwitch
                | ShotPart::Curves
        ) {
            continue;
        }
        if matches!(part, ShotPart::Group) && children {
            return Err(path.reject(
                "_containsChildrenBehaviours",
                Projectiles("require group children outside the shot's own behaviour list"),
            ));
        }
        // GetComponents of the root, or with those below it (29E8D20).
        if c.owner != 0 && !children {
            continue;
        }
        let path = f.below(&format!("{}[{}].", short(c.name), c.id));
        if part_name == "Hsgma2SlowDownBehaviour" {
            for required in ["RotateAroundMovement", "AuraHitBehaviour"] {
                path.check(
                    h.components
                        .values()
                        .any(|p| p.owner == 0 && short(p.name) == required),
                    required,
                    Projectiles("require orbit and aura on the projectile root"),
                );
            }
        }
        if part_name == "RandomHitEffectBehaviour" {
            // 2EB7A34 / 2EB8178: base lists empty, every possible random hit must be cosmetic.
            c.data.unset(&path, Projectiles, EFFECTS);
            c.data
                .each_effect(&["_randomEffectsWhenHit"], |field, key| {
                    path.check(
                        prefabs
                            .unit_effects()
                            .is_some_and(|i| i.visual_on_any_unit(key)),
                        &format!("{field}.{key}"),
                        Projectiles("require a draw-free hit effect in effect_index.json"),
                    );
                });
        }
        if let Some(t) = by.templates.as_deref_mut() {
            let user = User {
                file: c.data.field.file,
                path: key,
                ..by.user
            };
            match part_name {
                "EffectBehaviour" | "SequenceEffectBehaviour" => {
                    c.data.visual_keys(user, t, EFFECTS);
                    if c.data.is("_replaceHitEffectAfterFirstHit", 1) {
                        c.data.visual_keys(user, t, &["_repalceEffectsWhenHit"]);
                    }
                    if c.data.is("_replaceMainEffectWhenReach", 1) {
                        c.data.visual_keys(user, t, &["_mainEffectToReplace"]);
                    }
                    for group in ["_effectGroups", "_overloadGroups"] {
                        let Ok(groups) = c.data.get(group) else {
                            continue;
                        };
                        if let Ok(items) = groups.elements() {
                            for item in items {
                                item.visual_keys(user, t, &["effectsWhenHit"]);
                            }
                        }
                    }
                }
                "ChainLightningEffectBehaviour" => {
                    c.data
                        .visual_keys(user, t, &["_mainEffect", "_specialHitEffect"])
                }
                "TokenRelayEffectBehaviour" => {
                    if c.data.is("_replaceMainEffectWhenReachToken", 1) {
                        c.data.visual_keys(user, t, &["_mainEffectToReplace"]);
                    }
                }
                "SnsantSkill2ProjectileEffectBehaviour" => {
                    c.data.visual_keys(
                        user,
                        t,
                        &[
                            "_harpoonEffect",
                            "_effectsWhenReached",
                            "_movingEffectsWhenReached",
                        ],
                    );
                }
                _ => c.data.visual_keys(
                    user,
                    t,
                    &[
                        "_effectsWhenSelect",
                        "_coolDownEffect",
                        "_hitEffectOnProjectilePos",
                        "_coolDownReadyEffectOnProjectilePos",
                        "_overwritedMainEffectAfterFirstHit",
                        "_tileEffectKeyOnBorn",
                        "_tileEffectKeyOnStop",
                    ],
                ),
            }
        }
        let mut row = Row {
            ranges: &ranges,
            f: &path,
            h,
            c,
            body,
            key,
            prefabs,
            by: &mut reborrow(&mut by),
        };
        shape_nodes.push(if matches!(part, ShotPart::Shaped(_)) {
            row.shaped(c)?
        } else {
            c.owner
        });
        let result = match part {
            ShotPart::TimeSwitch
            | ShotPart::TargetSwitch
            | ShotPart::TileSwitch
            | ShotPart::StageSwitch
            | ShotPart::Curves => unreachable!(),
            ShotPart::Group => grouped::read(&mut row),
            ShotPart::Shown => {
                parts.push((short(part_name), Arc::new(Shown)));
                continue;
            }
            ShotPart::Acts(read) | ShotPart::Shaped(read) | ShotPart::Bounces(read) => {
                read(&mut row)
            }
        };
        match result {
            Ok(part) => {
                c.data.close(&path);
                parts.push((short(part_name), part));
            }
            Err(why) => broken = Some(why),
        }
    }
    let mut row = Row {
        ranges: &ranges,
        f: &path,
        h,
        c: own,
        body,
        key,
        prefabs,
        by: &mut reborrow(&mut by),
    };
    let (class, base) = (class(&mut row), row.base());
    if class.is_ok() && base.is_ok() {
        own.data.close(&path);
    }
    if let Some(why) = broken {
        return Err(why);
    }
    let shot = Arc::new(ProjectileData {
        name,
        key: key.into(),
        tree: prefabs.tree(by.user.log, AssetKind::Projectile, key)?,
        has_body,
        shape_nodes,
        class: class?,
        base: base?,
        parts,
    });
    if let Some(t) = by.templates {
        t.delays.delayed |= shot.base.delay > EPS || shot.base.delay_key.is_some();
    }
    Ok(shot)
}
fn reborrow<'s, 't>(by: &'s mut Launcher<'_, 't>) -> Launcher<'s, 't> {
    Launcher {
        board: by.board,
        user: by.user,
        templates: by.templates.as_deref_mut(),
        within: by.within,
    }
}

impl<'a> Row<'_, 'a, '_> {
    fn raw(&self) -> Raw<'_> {
        Raw(self.f, &self.c.data)
    }
    /// The component that the field `name` of `c` refers to, if its class is one that `accepts` takes.
    fn beside(
        &self,
        c: &Component<'a>,
        name: &'static str,
        kind: &'static str,
        accepts: fn(&str) -> bool,
    ) -> Checked<Option<&'a Component<'a>>> {
        let found = c.data.get(name);
        let found = found.and_then(|slot| slot.component(self.h, kind, |c| accepts(c.name)));
        let rule = Data("require a component of this prefab of the right class, or null");
        found.map_err(|_| self.f.reject(name, rule))
    }
    /// The object that has the colliders of the part `c`.
    fn shaped(&self, c: &Component<'a>) -> Checked<usize> {
        if c.name == "Torappu.Battle.Projectiles.LaserHitBehaviour" {
            let mut colliders = self
                .h
                .components
                .values()
                .filter(|part| part.name.ends_with("Collider2D"));
            let single = colliders
                .next()
                .is_some_and(|part| part.name == "BoxCollider2D" && part.owner == c.owner)
                && colliders.next().is_none();
            self.f.check(
                single && self.body == c.owner && c.owner == 0,
                "BoxCollider2D",
                Projectiles("require one box on the projectile root and body"),
            );
            return Ok(c.owner);
        }
        if c.name == "Torappu.Battle.Projectiles.CoolDownAfterHitBehaviour" {
            return Ok(c.owner);
        }
        let range = self.beside(c, "_rangeToLoad", "Range", modes::is_range)?;
        Ok(range.map_or(c.owner, |range| range.owner))
    }
    fn shapes(&self) -> impl Iterator<Item = Checked<usize>> {
        let mut parts = self.h.components.values();
        let shaped = parts
            .by_ref()
            .filter(|c| matches!(part(c), Some((_, ShotPart::Shaped(_)))));
        shaped
            .map(|c| self.shaped(c))
            .collect::<Vec<_>>()
            .into_iter()
    }
    fn on_body(&self, c: &Component<'_>) -> bool {
        self.h.chain(c.owner).any(|n| n == self.body)
    }
    /// Nothing reads where an object lies below the projectile.
    fn check_place(&self, object: usize) {
        let place = |n: usize| self.h.nodes[n].position.map(f32::from_bits);
        let mut below = self.h.chain(object).filter(|&n| n != 0);
        let near = below.all(|n| place(n)[..2].iter().all(|v| v.abs() <= EPS));
        let rule = Projectiles("require colliders around the projectile itself");
        self.f.check(near, "m_LocalPosition", rule);
    }

    /// AUTOMATIC, YES or NO.
    fn outer(&self, name: &'static str) -> Checked<Option<bool>> {
        match self.raw().whole(name)? {
            0 => Ok(None),
            1 => Ok(Some(true)),
            2 => Ok(Some(false)),
            _ => Err(self.f.reject(name, Data("require an OuterAdjustable"))),
        }
    }
    // 2EA4CC8: without a global index, prove every effect of a delayed shot is draw-free.
    fn check_delay_effects(&self, main: Option<&str>) -> Checked<()> {
        let missing = || {
            let key = main.unwrap_or("EffectBehaviour");
            self.f.reject(
                &format!("_randomDelayToBorn {key}"),
                Projectiles("require effect_index.json"),
            )
        };
        if self.prefabs.action_effects.is_none()
            || main.is_some_and(|key| !self.prefabs.visual_action(key))
        {
            return Err(missing());
        }
        for c in self
            .h
            .components
            .values()
            .filter(|c| c.mono && c.id != self.c.id)
        {
            // 29EB0D8: none of these creates an effect on birth. Registered actions
            // (2EB3854) have their own effect checks in the node readers.
            if matches!(
                c.name,
                "Torappu.Battle.Projectiles.ParacurveMovement"
                    | "Torappu.Battle.Projectiles.AdvancedMovement"
                    | "Torappu.Battle.CircleRange"
                    | "Torappu.Battle.CacheAtkToBBBehaviour"
                    | "Torappu.Battle.Projectiles.HitBehaviour"
                    | "Torappu.Battle.Projectiles.ProjectileActionBehaviour"
            ) {
                continue;
            }
            if c.name != "Torappu.Battle.Projectiles.EffectBehaviour" {
                return Err(missing());
            }
            let mut row = Raw(self.f, &c.data);
            if row.truth("_replaceMainEffectWhenReach")? {
                return Err(missing());
            }
            for field in EFFECTS.iter().copied().chain(
                row.truth("_replaceHitEffectAfterFirstHit")?
                    .then_some("_repalceEffectsWhenHit"),
            ) {
                for key in row.words(field)? {
                    if !key.is_empty() && !self.prefabs.visual_action(&key) {
                        return Err(self.f.reject(
                            &format!("EffectBehaviour.{field}.{key}"),
                            Projectiles(
                                "require a purely visual effect in actions/effect_index.json",
                            ),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
    fn base(&mut self) -> Checked<BaseFields> {
        let (delay, delay_key) = (
            self.raw().real("_randomDelayToBorn"),
            self.raw().word("_randomDelayToBornKey"),
        );
        let effect = self.raw().word("_mainEffect")?;
        let (delay, delay_key) = (delay?, delay_key?);
        if let Some(t) = self
            .by
            .templates
            .as_deref_mut()
            .filter(|_| self.prefabs.effects.is_none())
        {
            let user = User {
                file: self.c.data.field.file,
                path: self.key,
                ..self.by.user
            };
            self.c.data.visual_keys(user, t, &["_mainEffect"]);
        }
        match &self.prefabs.effects {
            None if delay > 0. || delay_key.is_some() => {
                self.check_delay_effects(effect.as_deref())?
            }
            Some(index) => {
                if let Some(key) = effect.as_ref().filter(|key| !index.knows(key)) {
                    return Err(self.f.reject(
                        &format!("_mainEffect {key}"),
                        Projectiles("require an entry in effect_index.json"),
                    ));
                }
            }
            None => {}
        }
        let kind = self.raw().whole("_projectileType")?;
        let rule = Data("require DEFAULT (0) or ALCHEMY_UNIT (1)");
        let known = u8::try_from(kind).ok().filter(|kind| *kind < 2);
        let kind = known.ok_or_else(|| self.f.reject("_projectileType", rule));
        Ok(BaseFields {
            kind: kind?,
            delay,
            delay_key: delay_key.map(Into::into),
            keep: self.time("_keepAlreadyHitTime")?,
            main: effect.map(Into::into),
            fix_left: self.raw().truth("_fixDealHitTargetLeft")?,
            reached_event: self.raw().truth("_fireProjectileReachedEvent")?,
            stops_graphic: self
                .raw()
                .truth("_stopGraphicProjectileWhenClearMainEffect")?,
            clears_on_reach: self.raw().truth("_clearMainEffectWhenReached")?,
            eliminatable: self.outer("_eliminatableStatus")?,
            adjustable: self.outer("_movementAdjustableStatus")?,
            managed: self.raw().truth("_managedBySource")?,
            repeat: self.raw().truth("_canHitSameTargetMultipleTimes")?,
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
    fn time(&self, name: &'static str) -> Checked<f32> {
        let time = self.raw().real(name)?;
        let rule = Data("require FP-representable seconds");
        let known = Some(time).filter(|time| time.abs() < 2147483648.);
        known.ok_or_else(|| self.f.reject(name, rule))
    }
}

raw_fields!(Row<'_, '_, '_>);
impl ShotRow for Row<'_, '_, '_> {
    fn check(&self, holds: bool, name: &'static str, rule: Rule) {
        self.f.check(holds, name, rule);
    }
    fn flags(&self, topic: Topic, wants: &[(&'static str, i32)]) {
        self.c.data.flags(self.f, topic, wants);
    }
    fn unset(&self, topic: Topic, names: &[&'static str]) {
        self.c.data.unset(self.f, topic, names);
    }
    fn vector(&self, name: &'static str, axes: &[&'static str]) -> Checked<Vec<f32>> {
        let read = self.c.data.get(name).and_then(|vector| {
            let axes = axes.iter().map(|axis| vector.bits(axis));
            axes.collect::<Result<Vec<_>>>()
        });
        let read = read.map(|bits| bits.into_iter().map(f32::from_bits).collect::<Vec<_>>());
        let read = read.ok().filter(|all| all.iter().all(|v| v.is_finite()));
        read.ok_or_else(|| self.f.reject(name, Data("require a vector")))
    }
    fn turned(&self) -> Checked<Option<bool>> {
        let h = self.h;
        let (mut turns, mut stays) = (None, false);
        for object in self.shapes() {
            let object = object?;
            let of = |c: &&Component<'_>| h.chain(c.owner).any(|n| n == object);
            // Those that make boxes of tiles.
            let tiles = |c: &Component<'_>| {
                modes::is_range(c.name)
                    && (c.name.contains("Box") || c.name.ends_with(".GridPositionRange"))
            };
            let mut below = h.components.values().filter(of);
            // Whoever reads the part reports what is wrong with them.
            let own = Faults::read(|f| search::colliders(f, h, object, true, false));
            let own = own.map_or(Vec::new(), |mut own| {
                if let Some(Shape::Circle { center, .. }) = own.shapes.first_mut() {
                    *center = (center.0 + own.offset.0, center.1 + own.offset.1);
                }
                own.shapes
            });
            let place = |shape: &Shape| match *shape {
                Shape::Circle { center, .. } => center,
                Shape::Box { .. } => (1., 0.),
            };
            let off = |place: &(f32, f32)| place.0.abs() > EPS || place.1.abs() > EPS;
            let beside = |place: (f32, f32)| place.0.abs() > EPS;
            let own: Vec<_> = own.iter().map(place).filter(off).collect();
            let laser = h.components.values().any(|c| {
                c.owner == object && c.name == "Torappu.Battle.Projectiles.LaserHitBehaviour"
            });
            let wide = below.any(tiles) || !laser && own.iter().copied().any(beside);
            if own.is_empty() && !wide {
                continue;
            }
            let shapes = |c: &&Component<'_>| c.name.ends_with("Collider2D") || tiles(c);
            let mut below = h.components.values().filter(of).filter(shapes);
            stays |= !h.chain(object).any(|n| n == self.body);
            if below.any(|c| self.on_body(c)) {
                turns = Some(turns.unwrap_or(false) || wide);
            }
        }
        let rule = Projectiles("require all colliders of a projectile to turn, or none");
        self.f
            .check(turns.is_none() || !stays, "_bodyTransform", rule);
        Ok(turns)
    }
    fn searches_on_body(&self) -> bool {
        let mut parts = self.h.components.values();
        self.body != 0 && parts.any(|c| modes::is_selector(c.name) && self.on_body(c))
    }
    fn has_loose_body(&self) -> Checked<bool> {
        let mut found = false;
        for object in self.shapes() {
            let object = object?;
            let mut all = self.h.components.values();
            found |= all.any(|c| {
                let mut below = self.h.chain(c.owner);
                c.name.ends_with("Collider2D") && below.any(|n| n == object) && self.on_body(c)
            });
        }
        Ok(found && self.body != 0)
    }
    fn has_bounces(&self) -> bool {
        let mut parts = self.h.components.values();
        parts.any(|c| matches!(part(c), Some((_, ShotPart::Bounces(_)))))
    }
    fn component_id(&self) -> i64 {
        self.c.id
    }
    fn range(&self, name: &'static str) -> Checked<Option<RangeData>> {
        let range = self.beside(self.c, name, "Range", modes::is_range)?;
        let range = range.or_else(|| {
            (name == "_targetRange")
                .then(|| {
                    self.h.components.values().find(|c| {
                        short(c.name) == "PhysicsRange"
                            && (c.owner == self.c.owner
                                || short(self.c.name) == "RespawnProjectileAuraBehaviour")
                    })
                })
                .flatten()
        });
        let read = range.map(|range| {
            let mut rows = self.ranges.borrow_mut();
            if let Some(data) = rows.get(&range.id) {
                return Ok(data.clone());
            }
            let data = search::range(self.f, self.h, range.owner)?.1;
            rows.insert(range.id, data.clone());
            Ok(data)
        });
        read.transpose()
    }
    fn colliders(&self) -> Checked<Colliders> {
        self.check_place(self.c.owner);
        search::colliders(self.f, self.h, self.c.owner, true, false)
    }
    /// 2EAF1CC: GetComponents, not GetComponentsInChildren. A circle query can ignore its offset.
    fn wake_shapes(&self) -> Checked<Option<Vec<Shape>>> {
        let range = self.beside(self.c, "_rangeToLoad", "Range", modes::is_range)?;
        if range.is_some_and(|r| r.owner == self.c.owner) {
            return Ok(None);
        }
        self.check_place(self.c.owner);
        Ok(Some(
            search::colliders(self.f, self.h, self.c.owner, false, false)?.shapes,
        ))
    }
    fn search(&self, name: &'static str, tiles: bool) -> Checked<Option<Search>> {
        let found = self.beside(self.c, name, "TargetSelector", modes::is_selector)?;
        let read = found.map(|c| {
            let f = self.f.below(&format!("{name}."));
            Ok(search::selector(&f, self.h, Some(c.id), tiles)?.search())
        });
        read.transpose()
    }
    fn validator(&self, name: &'static str) -> Checked<Option<Validator>> {
        validator(self.f, self.h, &self.c.data, name, self.by.user)
    }
    fn buffs(&mut self, field: &'static str) -> Checked<crate::engine::ability::BuffList> {
        let rows = talent::buffs(self.f, self.c, field, talent::anywhere)?;
        resolved(
            self.f,
            field,
            &rows,
            self.by.board,
            self.by.user,
            self.by.templates.as_deref_mut(),
            false,
        )
    }
    fn actions(&mut self) -> Checked<ActionList> {
        let by = &mut *self.by;
        let templates = by.templates.as_deref_mut();
        // ProjectileActionBehaviour registers only this list with the cache flag (2EB3854).
        let preprocess = self
            .c
            .data
            .on(self.f, Projectiles, "_preprocessActionsForProjectile")?;
        use crate::parts::node::Preprocess;
        component_actions(
            self.f,
            &self.c.data,
            "_actions",
            by.board,
            by.user,
            templates,
            Preprocess::shared(preprocess),
        )
    }
    fn curves(&self) -> Checked<Curves> {
        // 2EDDEFC: GetComponent.
        let mut all = self.h.components.values();
        let found =
            all.find(|c| c.owner == self.c.owner && matches!(part(c), Some((_, ShotPart::Curves))));
        let rule = Projectiles("require a FuncCurveMovementData on the same object");
        let c = found.ok_or_else(|| self.f.reject("_moveType", rule))?;
        let path = self.f.below(&format!("{}[{}].", short(c.name), c.id));
        let read = crate::parts::projectile::read::curves(&mut Raw(&path, &c.data))?;
        c.data.close(&path);
        Ok(read)
    }
    fn pull_forces(&self) -> Checked<Forces> {
        let missing = || {
            let rule = Projectiles("require the constants of the battle");
            self.f.reject("pullForces", rule)
        };
        let templates = self.by.templates.as_ref().ok_or_else(missing)?;
        templates.forces(self.by.user.log, "pullForces", "pullForceZeroIndex")
    }
    fn launched(&mut self, name: &'static str) -> Checked<Arc<ProjectileData>> {
        let key = self.raw().word(name)?.unwrap_or_default();
        let within = Within {
            key: self.key,
            by: self.by.within,
        };
        let by = Launcher {
            within: Some(&within),
            ..reborrow(self.by)
        };
        self.prefabs.projectile(self.f, &key, by)
    }
}
