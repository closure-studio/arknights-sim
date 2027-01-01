use super::ability::{ClipTiming, Components, Sources};
use super::animation::Animations;
use super::common::short;
use super::*;
use crate::engine::{Blackboard, Fp, RangeOptions};
use crate::entity::card::{Deployment, Overlap, TokenData};
use crate::entity::{
    Assignment, Body, Clips, Combat, ComponentKey, Family, Graphic, ModeSpec, MountKind, Refusal,
    Searches, Spines,
};
use crate::parts::node::{Templates, User};
use crate::read::Fields;
use crate::read::Rule::{Abilities, Projectiles};
use crate::read::{LoadError, Reported};
use crate::stage::map::MotionMode;
use std::sync::Arc;

#[derive(Default)]
pub(in crate::stage) struct FighterData {
    pub(super) local_graphic: bool,
    pub(super) trap_skin: Option<String>,
    /// MapDependentTrap._skins: the theme of the map and the skin that it selects.
    pub(super) themes: Vec<(String, String)>,
    /// That of its root, if that is a [`Kind::BasicCharacter`], which every operator requires.
    pub(super) class: Option<(&'static str, Arc<dyn UnitClass>)>,
    /// What share of its price a withdrawal gives back.
    refund: f32,
    /// `_blockMode` and `_ignoreBlockMode` of an operator.
    block: (MotionMode, bool),
    pub(super) overlap_buffs: Vec<crate::parts::buff::Request>,
    deployment: Deployment,
    pub(in crate::stage) no_effect_pairs: bool,
    pub(in crate::stage) replacements:
        std::collections::BTreeMap<String, crate::entity::card::ShotPair>,
    /// What no mode of it can do without.
    invalid: Vec<Broken>,
    pub(super) radius: f32,
    /// What its prefab says of an enemy.
    pub(super) enemy: Option<Judged<EnemyPrefab>>,
    /// `_clearProjectileWhenDead`.
    clears_shots: bool,
    /// One for each talent of the graph.
    pub(super) talents: Vec<Judged<TalentPrefab>>,
    /// One for each skill of the graph.
    pub(super) enemy_skills: Vec<Judged<EnemySkillPrefab>>,
    pub(super) graph: Option<std::result::Result<Graph, ReferenceError>>,
    graphic: Option<Graphic>,
    hit: Option<crate::entity::HitTransforms>,
    /// [`animator::holding`] of its skin.
    holder: Option<([f32; 3], [f32; 2])>,
    /// The table that has it.
    kind: Option<AssetKind>,
    facing: Option<Judged<Facing>>,
    /// Scene animation need not supply a HIT transform until the first lookup (27B21DC).
    scene_animator: bool,
    pub(super) animations: Animations,
    // MultiSpineAnimator.Init 26AEBD0 starts at zero, SwitchSpine 26AE844 selects one row.
    spine_index: usize,
    skeletons: Vec<Skeleton>,
    /// Down key -> (attack path, key used for its clock, target-facing down check, required projectile mounts).
    down_attacks: BTreeMap<String, (i64, String, bool, Vec<MountKind>)>,
    down_skin: Option<PathBuf>,
}

struct Skeleton {
    path: String,
    file: i32,
    asset: i64,
    /// Both assets must resolve. The Born animation itself is optional (2B70D78).
    loaded: bool,
}
/// The keys that the `_animatorHooker` of a mode replaces while the mode is current (2BC4B08), each with
/// what the unit plays in its place, once for each request (26F2320-98). It is empty without one.
#[derive(Default)]
struct Hook(Vec<crate::entity::AnimationHook>);
impl Hook {
    fn read(f: &Faults<'_>, h: &Hierarchy<'_>, mode: &Slot<'_, '_>) -> Option<Self> {
        let Some(link) = mode.get("_animatorHooker").ok()?.target(&h.ids).ok()? else {
            return Some(Self::default());
        };
        let c = h.components.get(&link)?;
        let simple = |c: &Component<'_>, when| {
            if c.name != "Torappu.Battle.SimpleUnitAnimatorHooker" {
                return None;
            }
            let hooker = &c.data;
            let text = |pair: &Slot<'_, '_>, name| Some(pair.value(name)?.as_str()?.to_owned());
            let excluded = hooker
                .value("_excludeAnimKeys")?
                .as_array()?
                .iter()
                .map(|k| Some(k.as_str()?.to_owned()))
                .collect::<Option<_>>()?;
            let disabled = hooker
                .get("_disableSwitchSettings")
                .ok()?
                .elements()
                .ok()?
                .map(|p| Some([text(&p, "sourceAnimName")?, text(&p, "targetAnimName")?]))
                .collect::<Option<_>>()?;
            let pairs = hooker
                .get("_replaceAnimPairs")
                .ok()?
                .elements()
                .ok()?
                .map(|p| Some([text(&p, "fromAnimKey")?, text(&p, "toAnimKey")?]))
                .collect::<Option<_>>()?;
            hooker.close(&f.below("SimpleUnitAnimatorHooker."));
            Some(crate::entity::AnimationHook {
                path: c.id,
                when,
                pairs,
                excluded,
                disabled,
            })
        };
        if c.name != "Torappu.Battle.ToggleableAnimatorHooker" {
            return Some(Self(vec![simple(c, None)?]));
        }
        // 26F0A28–AB8: first live checker wins, even if its hook has no replacement.
        let mut hooks = Vec::new();
        for p in c.data.get("_checkerHookerPairs").ok()?.elements().ok()? {
            let linked = |name| h.components.get(&p.get(name).ok()?.target(&h.ids).ok()??);
            let condition = linked("toggleableHookerChecker")?;
            if short(condition.name) != "Act38SideToggleableHookerChecker" {
                return None;
            }
            let mut r = Raw(f, &condition.data);
            let when = crate::parts::env::firework(
                r.word("_eventSystemKey").ok()??,
                r.whole("_level").ok()?,
            );
            condition.data.close(f);
            let mut hook = simple(linked("hooker")?, Some(Arc::new(when)))?;
            // ToggleableAnimatorHooker always allows the transition (26F0B68).
            hook.disabled.clear();
            hooks.push(hook);
        }
        c.data.close(f);
        Some(Self(hooks))
    }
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
/// Requests from a single unit, checked once its abilities and all grants have been read.
#[derive(Default)]
pub(crate) struct AnimationPlan {
    pub changes: Vec<crate::entity::AnimationChange>,
    pub(super) mounts: BTreeMap<Arc<str>, Vec<MountKind>>,
    pub(super) emitted: BTreeSet<Arc<str>>,
    pub(super) required: BTreeSet<Arc<str>>,
}
impl AnimationPlan {
    /// A node plays this clip on the loaded unit and needs its length.
    pub(crate) fn plays(&mut self, key: &str) {
        let key: Arc<str> = key.into();
        self.mounts.entry(key.clone()).or_default();
        self.required.insert(key.clone());
        self.emitted.insert(key);
    }
    pub(in crate::stage) fn check(
        &self,
        log: &Log,
        p: &PrefabData,
        key: &str,
        skin: Option<&FighterData>,
        combat: &Combat,
    ) -> Checked<()> {
        if self.changes.is_empty() && self.emitted.is_empty() {
            return Ok(());
        }
        let model = skin.unwrap_or_else(|| p.fighter(key));
        if let Some(missing) = p.missing_skeletons_for(log, key, model) {
            return Err(missing);
        }
        let clips = &model.animations;
        p.judge(log, key, "animations.", |f| {
            let (mut used, mut timed) = (BTreeSet::new(), BTreeSet::new());
            let check = |from: &str, to: &str, mounts: &[MountKind], pose: bool| {
                clips.check_timing(f, to, mounts, self.required.contains(from), pose);
            };
            // An AnimationEmitBehaviour only plays its clip.
            let waits = |key: &str| self.mounts.contains_key(key) && !self.emitted.contains(key);
            for (index, mode) in combat.modes.iter().enumerate() {
                if mode.refusal.is_some() {
                    continue;
                }
                let hook = mode.animations.iter().find(|h| h.when.is_none());
                let requests = self
                    .mounts
                    .keys()
                    .map(AsRef::as_ref)
                    .chain(animation::STATES);
                for name in requests {
                    if let Some(to) = hook.map_or(Some(name), |h| h.key(name)) {
                        used.insert(to);
                        if waits(name) {
                            timed.insert(to);
                        }
                        if self.emitted.contains(name) {
                            check(name, to, &self.mounts[name], false);
                        }
                    }
                }
                let Some(hook) = hook else { continue };
                for change in &self.changes {
                    if change.mode.is_some_and(|i| i != index) {
                        continue;
                    }
                    for [from, to] in &change.pairs {
                        if hook.excluded.contains(from) {
                            continue;
                        }
                        let mounts = self.mounts.get(from.as_str());
                        // 26B2A14-50: a key that is mapped to itself plays as without a pair, even if it has no clip.
                        if from != to || mounts.is_some() {
                            // 2B8B0D8: unbalance plays Default without using its duration.
                            let pose = from == "Default" && mounts.is_none();
                            check(from, to, mounts.map_or(&[][..], Vec::as_slice), pose);
                        }
                        used.insert(to.as_str());
                        if waits(from) {
                            timed.insert(to.as_str());
                        }
                    }
                    // Overwriting also exposes keys which used to be replaced.
                    if change.overwrite {
                        for [from, _] in &hook.pairs {
                            if hook.excluded.contains(from)
                                || change.pairs.iter().any(|p| p[0] == *from)
                            {
                                continue;
                            }
                            if let Some(mounts) = self.mounts.get(from.as_str()) {
                                check(from, from, mounts, false);
                            }
                            used.insert(from.as_str());
                            if waits(from) {
                                timed.insert(from.as_str());
                            }
                        }
                    }
                }
            }
            clips.check_timed_mixes(f, used.into_iter(), &timed);
            Ok(())
        })
    }
}

/// The mount points from which the ability `d` launches.
pub(super) fn shot_mounts(d: &Slot<'_, '_>) -> Vec<MountKind> {
    if d.value("_projectileKey").is_none() {
        return Vec::new();
    }
    let kind = |value: &Value| Some(MountKind(u8::try_from(value.as_i64()?).ok()?));
    let all = |points: Slot<'_, '_>| -> Vec<_> {
        let points = points.elements().into_iter().flatten();
        points.filter_map(|p| kind(p.field.value)).collect()
    };
    if d.declares("_mountPointForProjectiles") {
        return d.get("_mountPointForProjectiles").map_or(Vec::new(), all);
    }
    let mut mounts = match d.get("_mountGroup") {
        Ok(group) if d.is("_useMountGroup", 1) => group.get("mountPoints").map_or(Vec::new(), all),
        _ => d
            .value("_mountPointType")
            .and_then(kind)
            .into_iter()
            .collect(),
    };
    if let Some(second) = d.value("_duoMountPointType").and_then(kind) {
        mounts.push(second);
        if d.value("_multiProjectilePerTarget")
            .and_then(Value::as_i64)
            .is_some_and(|n| n > 0)
        {
            let extra = d
                .get("_multiProjectileMountPointTypes")
                .map_or(Vec::new(), all);
            if extra.is_empty() {
                mounts.push(MountKind(2)); // 30254B4
            } else {
                mounts.extend(extra);
            }
        }
    }
    // Of the first spells of a MultiRangedAttack.
    if d.is("_enableMountPointGroup", 1) {
        mounts.extend(d.get("_mountPointGroup").map_or(Vec::new(), all));
    }
    mounts
}

pub(super) fn awakes(f: &Faults<'_>, h: &Hierarchy<'_>, node: usize) {
    let awakes = h.chain(node).all(|n| n == 0 || h.nodes[n].active);
    let rule = "require its object and those above it active in the prefab";
    f.check(awakes, "m_IsActive", Abilities(rule));
}

/// What a body or a collider must have, besides what the check of its unit asks for, which has read the
/// `solid` one of its own body. Those of an aura have no material (`search::touched`).
pub(super) fn physical(f: &Faults<'_>, c: &Component<'_>, solid: bool, allow_offset: bool) {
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
        own.check(
            solid || allow_offset || offset.ok() == Some([0; 2]),
            "m_Offset",
            rule,
        );
    }
    if !solid {
        d.unset(own, Abilities, &["m_Material"]);
    }
    d.close(own);
}

/// An ability of the same prefab outside the modes, which a talent or a skill has.
pub(in crate::stage) struct Beside {
    pub path_id: i64,
    pub path: String,
    pub data: Assignment,
}

const ANIMATORS: [&str; 4] = [
    "Torappu.Battle.SingleSpineAnimator",
    "Torappu.Battle.CharacterAnimator",
    "Torappu.Battle.ThreeFaceAnimator",
    "Torappu.Battle.MultiSpineAnimator",
];

/// How the animator of a unit faces.
#[derive(Clone, Copy)]
struct Facing {
    /// FaceSwitcher.Reset (26A5B90) resets only the logical side.
    left: Option<bool>,
    single: bool,
    half_turn: Fp,
}
pub(super) fn root_enemy(h: &Hierarchy<'_>) -> bool {
    let mut root = h.components.values().filter(|c| c.owner == 0);
    root.any(|c| matches!(c.kind, Kind::Enemy(_)))
}
/// Unit.animator 2BC4B04 follows the component link. Without one, Unit.OnAwake takes the first below the root in
/// their order there, also one that is off (2BD0328). A separate skin has no unit root.
pub(super) fn own_animator<'h, 'a>(h: &'h Hierarchy<'a>) -> Option<&'h Component<'a>> {
    let unit = h
        .components
        .values()
        .find(|c| c.owner == 0 && matches!(c.kind, Kind::Enemy(_) | Kind::BasicCharacter { .. }));
    if let Some(unit) = unit.filter(|c| !c.data.empty("_animator")) {
        let key = unit.data.get("_animator").ok()?.target(&h.ids).ok()??;
        return h.components.get(&key);
    }
    h.components
        .values()
        .find(|c| ANIMATORS.contains(&c.name) || animator::is_still(c))
}
fn turning<'h, 'a>(h: &'h Hierarchy<'a>) -> Option<&'h Component<'a>> {
    own_animator(h).filter(|c| ANIMATORS.contains(&c.name))
}
/// How many skeletons its MultiSpineAnimator has, if it has one.
fn many_spines(h: &Hierarchy<'_>) -> Option<usize> {
    let own = turning(h).filter(|c| c.name == ANIMATORS[3])?;
    let faces = own.data.value("_faces").and_then(Value::as_array);
    Some(faces.map_or(0, Vec::len))
}
fn switcher<'h, 'a>(h: &'h Hierarchy<'a>) -> Option<&'h Component<'a>> {
    let own = turning(h)?.data.get("_faceSwitcher").ok()?;
    h.components.get(&own.target(&h.ids).ok()??)
}
fn facing(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Facing> {
    if own_animator(h).is_some_and(animator::is_still) {
        return Ok(Facing {
            left: None,
            single: false,
            half_turn: Fp::default(),
        });
    }
    // 26AFBF8: MultiSpineAnimator also ignores vertical direction changes.
    let single = turning(h).filter(|c| c.name == ANIMATORS[0] || c.name == ANIMATORS[3]);
    if let Some(animator) = single.filter(|c| c.name == ANIMATORS[0]) {
        let flags = &[("_neverImmediatelyFaceSwitcher", 0)];
        animator.data.flags(f, Abilities, flags);
    }
    if !root_enemy(h) && single.is_some_and(|c| c.data.empty("_faceSwitcher")) {
        return Ok(Facing {
            left: None,
            single: true,
            half_turn: Fp::default(),
        });
    }
    let missing = || f.reject("_faceSwitcher", Abilities("require a FaceSwitcher"));
    let switcher = &switcher(h).ok_or_else(missing)?.data;
    let side = switcher.value("_defaultLOrR");
    let side = side.ok_or_else(|| f.reject("_defaultLOrR", Data("require a side")));
    let time = switcher.bits("_switchTime").ok().map(f32::from_bits);
    let time = time.filter(|time| time.is_finite() && *time > 0.);
    let rule = Data("require a positive time");
    let time = time.ok_or_else(|| f.reject("_switchTime", rule))?;
    switcher.close(&f.below("FaceSwitcher."));
    Ok(Facing {
        left: Some(*side? != 1),
        single: single.is_some(),
        half_turn: Fp::from_float(time) / Fp::from(2),
    })
}
pub(super) const RESTS: Rule = Abilities("require no rotation, or one too small for its cosine");
/// Whether a FaceSwitcher or a skeleton rests in a rotation that [`Graphic`] can turn: none, or what the exports
/// have left of a rounded one.
pub(super) fn rests([x, y, z, w]: [u32; 4]) -> bool {
    let [x, y, z, w] = [x, y, z, w].map(f32::from_bits);
    w == 1. && x.abs() < 1e-7 && y.abs() < 1e-7 && z.abs() < 1e-7
}

/// BuildCondition is evaluated against the current tile at deployment, not at replay decode.
fn deployment(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<Deployment> {
    let mut r = Raw(f, d);
    let mut result = Deployment {
        occupy: i32::from(d.on(f, Cards, "_occupiedRemainingCharacterCnt")?),
        fixed: r.truth("_isFixedRotation")?,
        specific_die: r.truth("_useSpecificDeadAnim")?,
        real_born: r.truth("_useRealBornTimeFromAnim")?,
        override_born: Fp::from_float(r.real("m_overrideBornTime")?),
        refund_cap: r.real("_maxWithdrawCostRatioOfRawCost")?,
        ..Deployment::default()
    };
    r.below("_buildCondition", &mut |q| {
        result.buildable = q.whole("buildableType")?;
        if !(0..=3).contains(&result.buildable) {
            return Err(q.reject(
                "buildableType",
                Data("require NONE (0), melee (1), ranged (2) or all (3)"),
            ));
        }
        result.advanced = q.whole("advancedBuildableMask")?;
        result.manual_type = q
            .truth("checkManuallyBuildableType")?
            .then_some(q.whole("manuallyBuildableType")?);
        result.ignore_types = q.whole("ignoreBuildableTypeTileTypes")?;
        result.tile_key = q.word("tileKey")?;
        result.extra_range = q.word("extraLocateRange")?;
        result.try_overlap = q.truth("isTryingOverlapCharacater")?;
        result.needs_target = q.truth("excludeNoTargetTile")?;
        result.forbid_walk = q.truth("_excludeOccupiedByWalkEnemy")?;
        result.allow_walk_in_host = q.truth("allowWalkEnemyInHostRange")?;
        result.in_host = q.truth("limitByHostAttackRange")?;
        result.outside_host = q.truth("canNotBuildInHostAttackRange")?;
        let named = q.truth("limitByHostAbilityRange")?;
        let name = q.word("abilityName")?;
        if named {
            result.host_ability = Some(name.unwrap_or_default());
        }
        result.need_specify_direction = q.truth("needSpecifyDirection")?;
        q.truth("_checkUpdateBuildable")?;
        q.below("overlapOptions", &mut |v| {
            result.overlap = Overlap {
                priority: v.whole("_overlapPriority")?,
                ids: v
                    .truth("_verifySourceId")?
                    .then_some(v.words("_verifySourceIds")?),
                professions: v
                    .truth("_verifySourceProfession")?
                    .then_some(v.whole("_verifySourceProfessions")?),
                linked: v.truth("_verifySourceTargetTokenRelationship")?,
                any: v.truth("_isAllConditionOR")?,
                excluded: if v.truth("_excludeSourceId")? {
                    v.words("_excludeSourceIds")?
                } else {
                    v.ignore(Unused::Native, &["_excludeSourceIds"]);
                    vec![]
                },
                ..Overlap::default()
            };
            v.ignore(Unused::Battle, &["_changeTargetGraphicColor"]);
            Ok(())
        })?;
        q.below("extraBuildConditionArray", &mut |v| {
            let key = "SerializedState";
            let Some(s) = v.word(key)? else {
                return Ok(());
            };
            let invalid = || {
                v.reject(
                    key,
                    Data("require null or a serialized list of build conditions"),
                )
            };
            let entries: Option<Vec<Value>> = serde_json::from_str(&s).map_err(|_| invalid())?;
            for entry in entries.unwrap_or_default() {
                let kind = entry["$type"].as_str().ok_or_else(invalid)?;
                let kind = kind
                    .split(',')
                    .next()
                    .unwrap()
                    .rsplit(['.', '+'])
                    .next()
                    .unwrap();
                let read = crate::parts::tile::BUILD_CONDITIONS
                    .iter()
                    .find(|r| r.0 == kind)
                    .ok_or_else(|| v.reject(key, Cards("require a registered build condition")))?
                    .1;
                let gate = read(&entry).ok_or_else(invalid)?;
                result.conditions.push(gate);
            }
            Ok(())
        })
    })?;
    Ok(result)
}

impl FighterData {
    pub(super) fn unit(&mut self, h: &Hierarchy<'_>, graph: &Graph, kind: AssetKind) {
        self.kind = Some(kind);
        let character = kind != AssetKind::Enemy;
        if !character {
            self.enemy = Some(Faults::read(|f| enemy::read(f, h)));
        } else {
            // 306C6FC–306C83C: a target-facing attack uses faceDirection instead of direction.
            // 3116A40–3116A98: ThreePartOneshotAnimation chooses by its own _faceToTarget.
            for mode in &graph.modes {
                let Some(a) = &mode.attack else { continue };
                let attack = &h.components[&h.ids[&a.path_id]];
                let ranged = attack.name == "Torappu.Battle.Abilities.AbilitySelectableGroup";
                let child = || {
                    let configs = attack.data.get("_abilityConfigs").ok()?;
                    let mut children = configs.elements().ok()?.filter_map(|row| {
                        let id = row.get("_ability").ok()?.target(&h.ids).ok()??;
                        let c = h.components.get(&id)?;
                        (c.name == "Torappu.Battle.Abilities.RangedAttack"
                            && !c.data.value("_downAnimKey")?.as_str()?.is_empty())
                        .then_some(c)
                    });
                    let only = children.next()?;
                    children.next().is_none().then_some(only)
                };
                let mut combat_down = false;
                let mut attack = if ranged {
                    let Some(c) = child() else { continue };
                    c
                } else if matches!(
                    attack.name,
                    "Torappu.Battle.Abilities.MeleeAttack"
                        | "Torappu.Battle.Abilities.RangedAttack"
                ) {
                    attack
                } else {
                    continue;
                };
                if attack
                    .data
                    .value("_downAnimKey")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    if let Some(a) = &mode.combat {
                        let combat = &h.components[&h.ids[&a.path_id]];
                        if combat.name == "Torappu.Battle.Abilities.MeleeAttack"
                            || combat.name == "Torappu.Battle.Abilities.RangedAttack"
                        {
                            attack = combat;
                            combat_down = true;
                        }
                    }
                }
                let d = &attack.data;
                // The down key belongs to a ranged attack itself, whether or not a group chooses it.
                let ranged = ranged
                    || attack.name == "Torappu.Battle.Abilities.RangedAttack"
                        && !d.empty("_downAnimKey");
                let turns = [
                    "_faceToDefault",
                    "_faceToFront",
                    "_faceToFirstCastTarget",
                    "_forceFaceToDirection",
                    "_checkFaceToFirstCastTargetDownAttack",
                ];
                let key = |k| d.value(k).and_then(Value::as_str);
                let (Some(down), Some(base)) = (key("_downAnimKey"), key("_animKey")) else {
                    continue;
                };
                let shots = shot_mounts(d);
                let mut entry = None;
                if !down.is_empty()
                    && (ranged || attack.name == "Torappu.Battle.Abilities.MeleeAttack")
                    && d.is("_waitForAttackEvent", 1)
                    && d.is("_timeMode", 0)
                    && d.bits("_maxAnimScale").ok() == Some(1f32.to_bits())
                    && turns.iter().all(|key| d.is(key, 0))
                    && (combat_down || d.is("_faceToTarget", i32::from(ranged)))
                    && shots.is_empty() != ranged
                {
                    entry = Some((base.to_owned(), down.to_owned(), d.is("_faceToTarget", 1)));
                } else if !ranged
                    && down.is_empty()
                    && base.is_empty()
                    && d.is("_waitForAttackEvent", 1)
                    && d.is("_timeMode", 0)
                    && turns.iter().all(|key| d.is(key, 0))
                {
                    let mut oneshots = h.components.values().filter(|c| {
                        c.owner == attack.owner
                            && c.name == "Torappu.Battle.Abilities.ThreePartOneshotAnimation"
                    });
                    if let (Some(oneshot), None) = (oneshots.next(), oneshots.next()) {
                        let o = &oneshot.data;
                        let targeted = if o.is("_faceToTarget", 1) {
                            Some(true)
                        } else if o.is("_faceToTarget", 0) {
                            Some(false)
                        } else {
                            None
                        };
                        if let (Some(targeted), Ok(bundle)) = (targeted, o.get("_down")) {
                            let same_ends = o.value("_beginAnim") == bundle.value("beginAnim")
                                && o.value("_endAnim") == bundle.value("endAnim");
                            if o.is("m_Enabled", 1)
                                && o.is("_overrideDownAnimation", 1)
                                && (!targeted || same_ends)
                            {
                                if let (Some(base), Some(down)) = (
                                    o.value("_oneshotAnim").and_then(Value::as_str),
                                    bundle.value("oneshotAnim").and_then(Value::as_str),
                                ) {
                                    if !base.is_empty() && !down.is_empty() {
                                        entry = Some((base.to_owned(), down.to_owned(), targeted));
                                    }
                                }
                            }
                        }
                    }
                }
                let Some((base, down, targeted)) = entry else {
                    continue;
                };
                let own = &h.components[&h.ids[&mode.path_id]].data;
                let Ok(Some(Hook(hooks))) = Faults::read(|f| Ok(Hook::read(f, h, own))) else {
                    continue;
                };
                if hooks
                    .iter()
                    .any(|hook| hook.key(&base) != Some(&base) || hook.key(&down) != Some(&down))
                {
                    continue;
                }
                self.down_attacks
                    .insert(down, (attack.id, base, targeted, shots));
            }
        }
        self.check(|this, f| {
            // What this lacks it has reported.
            let _ = this.body(f, h, kind == AssetKind::Token);
            let rule = Data("require at least one mode");
            f.check(!graph.modes.is_empty(), "_modes", rule);
            let class = this.enemy.as_ref().and_then(|own| own.as_ref().ok());
            let asked = class.map_or(&[][..], |own| own.class.refers());
            for UnitAbility { field, ability } in &graph.abilities {
                let bound = field.starts_with("_commonAbilities")
                    || asked.contains(&field.as_str())
                    || character && field == "_traitAbility";
                if !bound {
                    f.reject(
                        &format!("{field} {} [0,{}]", ability.class, ability.path_id),
                        Abilities("require a unit class that binds this ability"),
                    );
                }
            }
        });
        let talents = graph.talents.iter();
        let talents = talents.map(|talent| Faults::read(|f| TalentPrefab::read(f, h, talent)));
        self.talents = talents.collect();
        let skills = graph.enemy_skills.iter();
        let skills = skills.map(|part| Faults::read(|f| EnemySkillPrefab::read(f, h, part)));
        self.enemy_skills = skills.collect();
        self.check(|_, f| {
            let body = enemy::solid_collider(h).filter(|_| !character);
            let aura = |n| {
                let mut beside = h.components.values().filter(|c| c.owner == n);
                beside.any(|c| c.data.declares("_ignoreOwnerFakeDeath"))
            };
            let physics_range = |n| {
                let mut beside = h.components.values().filter(|c| c.owner == n);
                beside.any(|c| c.name == "Torappu.Battle.PhysicsRange")
            };
            for c in h.components.values() {
                let solid = body.is_some_and(|own| own.id == c.id);
                // 2AB1124, 2A9A938: PhysicsRange circles are read by search::colliders.
                let handled = matches!(c.kind, Kind::CircleCollider2D { .. })
                    && h.chain(c.owner).any(physics_range);
                match c.kind {
                    Kind::Enemy(_) | Kind::BasicCharacter { .. } => c.data.close(f),
                    _ => physical(f, c, solid, handled),
                }
                // `BattleController::obstacles` has those of the bodies and of the auras.
                if !character && !solid && enemy::is_solid(c) && !h.chain(c.owner).any(aura) {
                    let rule = Abilities("require a trigger outside the body and the auras");
                    f.reject(&format!("{}.m_IsTrigger", c.name), rule);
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

    fn body(&mut self, f: &Faults<'_>, h: &Hierarchy<'_>, token: bool) -> Checked<()> {
        let mut root = h.components.values().filter(|c| c.owner == 0);
        let basic = root.find_map(|c| match &c.kind {
            Kind::BasicCharacter {
                name,
                class,
                refund,
            } => Some((c, *name, class, *refund)),
            _ => None,
        });
        // Character.OnAwake 2B69150 and Enemy._InitPhysics 2B8C910 both take the first collider,
        // not the first circle. Only a circle supplies a radius.
        let mut colliders = h.components.values().filter(|c| c.owner == 0);
        let collider = colliders.find(|c| c.name.ends_with("Collider2D"));
        let radius = match collider.map(|c| &c.kind) {
            Some(Kind::CircleCollider2D { radius, .. }) => Some(f32::from_bits(*radius)),
            _ => (token || root_enemy(h)).then_some(0.),
        };
        let radius = radius.filter(|v| v.is_finite() && *v >= 0.);
        let rule = Data("require a radius of the trigger of its root");
        let radius = radius.ok_or_else(|| f.reject("m_Radius", rule));
        if let Some((c, name, class, refund)) = basic {
            (self.class, self.refund) = (Some((name, Arc::clone(class))), refund);
            let flags = &[("_motionMode", 0)];
            c.data.flags(f, Cards, flags);
            let mode = Raw(f, &c.data).mask("_blockMode", &[("WALK", 0), ("FLY", 1)])?;
            let mode = if mode == 1 {
                MotionMode::Fly
            } else {
                MotionMode::Walk
            };
            self.block = (mode, Raw(f, &c.data).truth("_ignoreBlockMode")?);
            self.clears_shots = c.data.on(f, Projectiles, "_clearProjectileWhenDead")?;
            // 2BD0328, 2BB5164: a local animator wins; a holder alone does not prevent skin loading.
            let local = token && (!c.data.empty("_animator") || own_animator(h).is_some());
            if token && !local && c.data.declares("_defaultSkin") {
                self.trap_skin = Raw(f, &c.data).word("_defaultSkin")?;
                Raw(f, &c.data).each("_skins", &mut |row| {
                    let (theme, key) = (row.word("theme")?, row.word("skinKey")?);
                    let theme = theme.unwrap_or_default();
                    self.themes.push((theme, key.unwrap_or_default()));
                    Ok(())
                })?;
            }
            self.local_graphic =
                token && (c.data.empty("_skinHolder") || local || self.trap_skin.is_some());
            if self.local_graphic {
                let _ = super::ability::reference(f, h, &c.data, "_animator")?;
            } else {
                c.data.unset(f, Cards, &["_animator"]);
            }
            // With it turns the range of a skill (2B6C898, 27B6C30).
            let turned = "_directionTransform";
            let rule = Abilities("require an object that turns with the operator");
            let turns = !c.data.empty(turned);
            f.check(token || turns, turned, rule);
            // 2B69108 uses the unit's own transform for a null skin holder.
            let holder = c.data.get("_skinHolder").and_then(|own| own.target(&h.ids));
            let holder = holder.map(|k| {
                k.and_then(|k| h.components.get(&k))
                    .map_or(c.owner, |c| c.owner)
            });
            self.holder = holder.ok().and_then(|node| animator::holding(h, node));
            let rule = Abilities("require a character graphic holder that turns only about x");
            f.check(self.holder.is_some(), "_skinHolder", rule);
            self.deployment = deployment(f, &c.data)?;
            if c.data.declares("_willBuildOverlapBuffSource") {
                let mut fields = Raw(f, &c.data);
                let key = "_willBuildOverlapBuffSource";
                if let Some(k) = super::ability::reference(f, h, &c.data, key)? {
                    let source = h
                        .components
                        .get(&k)
                        .ok_or_else(|| f.reject(key, Data("require a local buff ability")))?;
                    self.overlap_buffs = talent::buffs(f, source, "_buffs", talent::anywhere)?;
                }
                self.deployment.overlap_direction =
                    fields.truth("_assignDirectionToBBWhenTryingOverlap")?;
                let state = fields.whole("_newCardStateAfterOverlapLikeSpawn")?;
                if fields.truth("_updateCardStateAfterOverlapLikeSpawn")? {
                    use crate::entity::card::CardState::*;
                    self.deployment.overlap_state = Some(match state {
                        0 => None,
                        1 => Ready,
                        2 => Using,
                        3 => Respawning,
                        4 => Queuing,
                        _ => {
                            return Err(f.reject(
                                "_newCardStateAfterOverlapLikeSpawn",
                                Data("require a card state from 0 to 4"),
                            ));
                        }
                    });
                }
            }
        }
        self.radius = radius?;
        Ok(())
    }

    // 29FD338, 2A0E5AC, 2B6F94C: the skin and its bake use the same form + skin key.
    pub(super) fn bind_graphic(
        &mut self,
        log: &Log,
        p: &PrefabData,
        key: &str,
        h: &Hierarchy<'_>,
        selected: Option<&str>,
    ) -> Checked<()> {
        use AssetKind::*;
        let kind = self.kind.unwrap();
        let default = match kind {
            Character => format!("{key}_defaultskin"),
            Token => format!("{key}_default"),
            _ => key.to_owned(),
        };
        // 2BB4FB0: the theme of the map changes the skin of a trap and not its bake.
        let themed = selected.filter(|_| self.trap_skin.is_some());
        let selected = selected.filter(|_| themed.is_none());
        let bake = selected.unwrap_or(&default);
        let baked = p.load(log, Bake, bake)?;
        if let Some(data) = baked {
            let file = &p.entry(Bake, bake).unwrap().file;
            self.bake(h, Field::root(log, file, &data.value))?;
        }
        let mut bundle = p.entry(kind, key).unwrap().bundle.as_deref();
        let skin = selected
            .or(themed)
            .or(self.trap_skin.as_deref())
            .or((kind == Character).then_some(default.as_str()));
        if let Some(skin) = skin {
            if let Some(data) = p.load(log, Skin, skin)? {
                let source = p.entry(Skin, skin).unwrap();
                bundle = source.bundle.as_deref();
                let seen = Seen::default();
                let mut h = hierarchy(&source.file, &data.value, &p.schema, &seen)
                    .map_err(|e| log.report(e))?;
                // 26A7C84–26A7EBC: no clip clock or events; 26A781C–26A7AB0 use fixed transforms.
                if selected.is_some()
                    && baked.is_none()
                    && own_animator(&h).is_none_or(|c| c.name != "Torappu.Battle.EmptyAnimator")
                {
                    return Err(p.reject(
                        log,
                        bake,
                        "bake",
                        Data("require the selected skin bake"),
                    ));
                }
                // PoolManager.Allocate 4A0279C, MapDependentTrap._TryLoadSkin 2BB5080 → 9A1305C.
                let root = &mut h.nodes[0];
                root.position = [0; 3];
                root.rotation = [0, 0, 0, 1f32.to_bits()];
                root.scale = [1f32.to_bits(); 3];
                if selected.or(themed).is_some() {
                    // 27A00BC → 2BF9C94: only verified draw-free redirects can be elided.
                    self.check(|_, f| {
                        for hook in h
                            .components
                            .values()
                            .filter(|c| c.name == "Torappu.Battle.CharacterSkinHooker")
                        {
                            let _ = Raw(f, &hook.data).each("_replaceEffectPairs", &mut |pair| {
                                let from = pair.word("fromEffect")?.unwrap_or_default();
                                let to = pair.word("toEffect")?.unwrap_or_default();
                                if !p.unit_effects().is_some_and(|index| {
                                    (to.is_empty() || index.visual_only(&to))
                                        && (!index.knows(&from) || index.visual_only(&from))
                                }) {
                                    return Err(pair.reject(
                                        "toEffect",
                                        Data("require indexed visual-only skin redirects"),
                                    ));
                                }
                                Ok(())
                            });
                        }
                    });
                }
                self.graphic(log, &h, kind == Character || selected.is_some(), p, bundle);
            } else if selected.or(themed).is_some() {
                return Err(p.reject(log, skin, "skin", Data("require the selected skin prefab")));
            }
        } else if kind == Enemy || self.local_graphic {
            self.graphic(log, h, false, p, bundle);
        }
        if let Some(bundle) = bundle {
            self.bind_skeletons(log, bundle, p)?;
        }
        Ok(())
    }

    pub(super) fn bake(&mut self, h: &Hierarchy<'_>, record: Field<'_>) -> Checked<()> {
        if let Some(count) = many_spines(h) {
            self.animations
                .bake_selected(record, Some((self.spine_index, count)))
        } else {
            self.animations.bake(record)
        }
    }

    fn graphic(
        &mut self,
        log: &Log,
        h: &Hierarchy<'_>,
        skin: bool,
        data: &PrefabData,
        bundle: Option<&str>,
    ) {
        self.facing = Some(Faults::read(|f| facing(f, h)));
        self.check(|this, f| {
            this.animators(f, h, skin);
            // 2B66A70–AF4: absent or empty hookers yield null, independent of fake projectiles.
            let mut hooks = h
                .components
                .values()
                .filter(|c| c.name == "Torappu.Battle.CharacterSkinHooker");
            this.no_effect_pairs = hooks.clone().all(|hook| {
                hook.data
                    .value("_replaceEffectPairs")
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
            });
            let Some(hook) = hooks.next() else {
                return;
            };
            let mut raw = Raw(f, &hook.data);
            let mut skin_logic = false;
            if hook.data.declares("_battleLogicConfig") {
                let _ = raw.below("_battleLogicConfig", &mut |config| {
                    skin_logic = config.truth("enabled")?;
                    if !skin_logic {
                        return Ok(());
                    }
                    let path = config.word("sourceBakePath")?.unwrap_or_default();
                    let key = path.rsplit('/').next().unwrap();
                    let value = data.value(log, AssetKind::Bake, key)?.ok_or_else(|| {
                        config.reject("sourceBakePath", Data("require the inherited bake record"))
                    })?;
                    let file = &data.entry(AssetKind::Bake, key).unwrap().file;
                    let mut source = Animations::default();
                    source.bake(Field::root(log, file, value))?;
                    this.animations.inherit(f, config, &source)
                });
            }
            if !matches!(raw.truth("_useFakeProjectile"), Ok(true)) {
                return;
            }
            // CharacterSkinHooker.TryHookProjectile 27A01B8 uses the first match, including the spelling of logicProjecitleKey.
            let _ = raw.each("_fakeProjectileConfigs", &mut |v| {
                let mut key = |field| {
                    v.word(field)?
                        .ok_or_else(|| v.reject(field, Data("require a nonempty projectile key")))
                };
                let origin = key("originProjectileKey")?;
                let logic = key("logicProjecitleKey")?;
                let graphic = key("graphicProjectileKey")?;
                let point = v.whole("_fakeMuzzlePoint")?;
                let muzzle = crate::parts::ability::read::mount(v, "_fakeMuzzlePoint", point)?;
                this.replacements
                    .entry(origin)
                    .or_insert(crate::entity::card::ShotPair {
                        logic,
                        graphic,
                        muzzle,
                        skin_logic,
                    });
                Ok(())
            });
        });
        match Faults::read(|f| animator::still(f, h, data, bundle)) {
            Ok(None) => {}
            Ok(Some((points, mesh, scene))) => {
                self.scene_animator = scene;
                self.animations.mesh = mesh;
                self.animations.faces = Some(0);
                self.animations.fixed = points.map(|point| point.map(|point| [point; 2]));
                return;
            }
            Err(broken) => {
                self.invalid.extend(broken);
                return;
            }
        }
        let enemy = root_enemy(h);
        let Some(own) =
            turning(h).filter(|c| !enemy || [ANIMATORS[0], ANIMATORS[3]].contains(&c.name))
        else {
            return;
        };
        let holder = if enemy {
            Some(([0.; 3], [0., 1.]))
        } else if skin || self.trap_skin.is_some() {
            self.holder
        } else {
            h.nodes[own.owner]
                .parent
                .and_then(|n| animator::holding(h, n))
        };
        let read = Faults::read(|f| {
            let rule = Abilities("require an animator whose holder turns only about x");
            let holder = holder.ok_or_else(|| f.reject("_animator", rule))?;
            animator::spine(f, h, own, holder, self.spine_index)
        });
        match read {
            Ok(spine) => {
                for kind in spine.bare {
                    let fixed = &mut self.animations.fixed[usize::from(kind.0)];
                    fixed.get_or_insert([[0.; 3]; 2]);
                }
                self.graphic = Some(spine.graphic);
                self.animations.elsewhere = spine.elsewhere;
            }
            Err(broken) => self.invalid.extend(broken),
        }
    }

    // Clip lookup uses the face's SkeletonDataAsset (26B24FC, 26B2510), not the unit name.
    pub(super) fn bind_skeletons(
        &mut self,
        log: &Log,
        bundle: &str,
        data: &PrefabData,
    ) -> Checked<()> {
        let mut raw = [None; 2];
        for (i, face) in self.skeletons.iter_mut().enumerate() {
            let id = face.asset;
            let key = if face.file == 0 {
                data.local.get(&(bundle.to_owned(), id)).cloned()
            } else {
                let index = usize::try_from(face.file)
                    .ok()
                    .and_then(|i| i.checked_sub(1));
                index.and_then(|i| {
                    let external = data.externals.get(bundle)?.get(i)?;
                    let (cab, name) = external.strip_prefix("archive:/")?.split_once('/')?;
                    (cab == name).then(|| format!("{cab}_{id}"))
                })
            };
            let Some(key) = key else { continue };
            let Some(spine) = data.load(log, AssetKind::Spine, &key)? else {
                continue;
            };
            if id != 0 && spine.value["skeletonDataAsset"]["pathID"].as_i64() == Some(id) {
                let record = data.entry(AssetKind::Spine, &key).unwrap();
                if let Some(mix) = &record.mix {
                    let named = |name: &String| {
                        spine.value["animations"]
                            .as_array()
                            .is_some_and(|rows| rows.iter().any(|a| a[0] == *name))
                    };
                    if !mix
                        .pairs
                        .iter()
                        .all(|(a, bs)| named(a) && bs.keys().all(named))
                    {
                        return Err(log.shape(
                            &record.manifest.with_file_name("spine_mix.json"),
                            format!("{key}.mixes"),
                            "raw animation names on this skeleton",
                        ));
                    }
                    if let Some(slot) = self.animations.spine_mix.get_mut(i) {
                        *slot = Some(mix.clone());
                    }
                }
                self.animations.spine(i, &record.file, &spine.value);
                if face.file == 0 && record.zero_mix {
                    self.animations.zero_mix_faces += 1;
                    if let Some(slot) = raw.get_mut(i) {
                        *slot = Some(&spine.value);
                    }
                }
                face.loaded = true;
            }
        }
        let attacks = std::mem::take(&mut self.down_attacks);
        let ([Some(front), Some(back)], Some(file)) = (raw, self.down_skin.take()) else {
            return Ok(());
        };
        let Some(skin) = file
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|_| self.has_faces())
        else {
            return Ok(());
        };
        if let Some(bake) = data.value(log, AssetKind::Bake, skin)? {
            self.animations
                .down_mixes(&file, &attacks, [front, back], bake);
        }
        Ok(())
    }

    pub(super) fn has_faces(&self) -> bool {
        self.skeletons.len() == self.animations.faces.unwrap_or(0)
            && self.skeletons.iter().enumerate().all(|(i, s)| {
                s.file == 0 && s.loaded && self.skeletons[..i].iter().all(|p| p.asset != s.asset)
            })
    }

    fn animators(&mut self, f: &Faults<'_>, h: &Hierarchy<'_>, skin: bool) {
        let one = |c: &Component<'_>, field| c.data.bits(field).ok() == Some(1f32.to_bits());
        let animator = turning(h);
        let multi = animator.is_some_and(|c| c.name == ANIMATORS[3]);
        let faces = animator.map(|c| Faults::read(|f| animator::faces(f, h, c, self.spine_index)));
        let faces = faces.and_then(|faces| faces.ok()).unwrap_or_default();
        let mut skeletons = Vec::new();
        for (&idx, c) in &h.components {
            if let Kind::Skeleton(file, asset) = c.kind {
                let record = if skin { "defaultskin " } else { "" };
                let path = format!(
                    "{record}SkeletonAnimation [0,{}].skeletonDataAsset [{file},{asset}]",
                    c.id
                );
                skeletons.push((
                    idx,
                    Skeleton {
                        path,
                        file,
                        asset,
                        loaded: false,
                    },
                ));
            }
            if animator.is_some_and(|own| own.id == c.id) {
                let Ok(hit) = animator::hit_transforms(f, h, c, &faces) else {
                    return;
                };
                self.hit = hit;
                if self.local_graphic && c.name == ANIMATORS[0] && self.animations.faces.is_none() {
                    self.animations.local_spine = true;
                    self.animations.faces = Some(1);
                }
                if c.name == ANIMATORS[2] {
                    let Ok(rules) = super::animation::Three::read(&mut Raw(f, &c.data)) else {
                        return;
                    };
                    self.animations.three = Some(rules);
                }
                let mut d = Raw(f, &c.data);
                let mut keys: Vec<Arc<str>> = Vec::new();
                let Ok(reset) = d.truth("_resetSkinToInitial") else {
                    return;
                };
                let mapping = d.each("_spineSkins", &mut |row| {
                    let key = row.word("skinKey")?.unwrap_or_default();
                    f.check(
                        !key.is_empty() && !keys.iter().any(|k| k.as_ref() == key),
                        "_spineSkins.skinKey",
                        Data("require a unique nonempty skin key"),
                    );
                    keys.push(key.into());
                    row.ignore(crate::read::Unused::Battle, &["skinPaths"]);
                    Ok(())
                });
                if mapping.is_err() {
                    return;
                }
                if !keys.is_empty() {
                    let initial: Vec<Arc<str>> = faces
                        .iter()
                        .filter_map(|(i, _)| {
                            let c = h.components.get(i)?;
                            Some(c.data.value("initialSkinName")?.as_str()?.into())
                        })
                        .collect();
                    f.check(
                        !initial.is_empty() && initial.len() == faces.len(),
                        "initialSkinName",
                        Data("require an initial skin for every skeleton"),
                    );
                    self.animations.skins = Some(Arc::new(crate::entity::SpineSkins {
                        initial,
                        keys,
                        reset,
                    }));
                }
                let rows = if multi {
                    c.data.ignore(Unused::Native, &["nextSpineIndex"]);
                    c.data.unset(
                        f,
                        Abilities,
                        &["_animations", "_mixSettings", "_spineSkins"],
                    );
                    c.data.get("_faces").and_then(|list| {
                        for (i, row) in list.elements()?.enumerate() {
                            if i == self.spine_index {
                                self.animations.rows(&row, "animations")?;
                            }
                        }
                        Ok(())
                    })
                } else {
                    self.animations.animator(&c.data)
                };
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
        if multi {
            skeletons.retain(|(i, _)| faces.iter().any(|(k, _)| k == i));
            f.check(
                skeletons.len() == 1,
                "_faces",
                Data("require a selected SkeletonAnimation"),
            );
        }
        skeletons.sort_by_key(|(i, _)| faces.iter().position(|(k, _)| k == i));
        if let (Some(c), true) = (animator, skin && !self.down_attacks.is_empty()) {
            if c.name == ANIMATORS[1]
                && skeletons
                    .iter()
                    .map(|(i, _)| i)
                    .eq(faces.iter().map(|(k, _)| k))
            {
                self.down_skin = Some(c.data.field.file.into());
            }
        }
        self.skeletons.extend(skeletons.into_iter().map(|(_, s)| s));
    }
}
fn read_mode(
    f: &Faults<'_>,
    parts: &mut Components,
    src: &mut Sources<'_, '_>,
    mode: &UnitMode,
    range: RangeOptions,
    (key, index): (&str, usize),
) -> Checked<ModeSpec> {
    let h = src.hierarchy;
    let own = &h.components[&h.ids[&mode.path_id]].data;
    if let Some(t) = src.templates.as_deref_mut() {
        own.visual_keys(
            src.user,
            t,
            &["_overrideStartEffect", "_overrideDeadEffect"],
        );
    }
    // GenerateSignalId 2BC9F10.
    let zero = own.on(f, Abilities, "_includeIndexZero")?;
    let number = match own.on(f, Abilities, "_addIndexToSignalId")? && (index > 0 || zero) {
        true => format!(".{index}"),
        false => String::new(),
    };
    let signals = ["combat", "attack"].map(|slot| Some(format!("{key}.{slot}{number}").into()));
    parts.in_mode = true;
    let mut read = |slot: &str, a: &Arc<Ability>| {
        parts.read(&f.below(&format!("{slot}.")), src, h.ids[&a.path_id])
    };
    let combat = mode.combat.as_ref().map(|a| read("_combat", a)).transpose();
    let attack = mode.attack.as_ref().map(|a| read("_attack", a)).transpose();
    let generals = every(
        mode.general
            .iter()
            .enumerate()
            .map(|(i, a)| read(&format!("_generalAbilities[{i}]"), a)),
    );
    parts.in_mode = false;
    let trigger = mode
        .trigger
        .as_ref()
        .map(|t| {
            search::any_trigger(&f.below("_attackTrigger."), h, t.path_id)
                .map(|t| t.set_up(src.searches))
        })
        .transpose()?;
    let mut display = |s: &super::Slot<'_, '_>| {
        let invalid = || f.reject("_rangeToShow", Data("require a selector of this mode"));
        let Some(k) = s.target(&h.ids).map_err(|_| invalid())? else {
            return Ok(None);
        };
        let component = h.components.get(&k).ok_or_else(invalid)?;
        let selector = search::selector(f, h, Some(component.id), false)?;
        Ok(Some(selector.set_up(src.searches)))
    };
    let primary = own
        .get("_rangeToShow")
        .map_err(|_| f.reject("_rangeToShow", Data("require a range selector or null")))?;
    let primary = display(&primary)?;
    let mut extra_display = Vec::new();
    let invalid = || f.reject("_extraRangesToShow", Data("require range selectors"));
    for slot in own
        .get("_extraRangesToShow")
        .map_err(|_| invalid())?
        .elements()
        .map_err(|_| invalid())?
    {
        if let Some(id) = display(&slot)? {
            extra_display.push(id);
        }
    }
    let follows = own.on(f, Abilities, "_updateAttackRangeExtendByAttributeDirty")?;
    if let Some(t) = trigger.filter(|_| follows) {
        src.searches.follows.push(t);
    }
    let hook = Hook::read(f, h, own).ok_or_else(|| {
        f.reject(
            "_animatorHooker",
            Abilities("require null or a SimpleUnitAnimatorHooker or ToggleableAnimatorHooker with supported switch settings"),
        )
    })?;
    let animations = hook.0.into();
    for key in [
        "_combat",
        "_attack",
        "_attackTrigger",
        "_generalAbilities",
        "_bodyTransform",
    ] {
        let _ = own.get(key);
    }
    let tile = if own.declares("_tileOptions") {
        let mut r = Raw(f, own);
        let keep_pass = r.truth("_keepCurrentPassableMask")?;
        let keep_build = r.truth("_keepCurrentBuildableType")?;
        let rewrite_advanced = r.truth("_rewriteTileAdvancedBuildMask")?;
        let height = r.truth("_rewriteTileHeightType")?;
        let rewrite_height = r.truth("_rewriteTileHeight")?;
        let mut tile = crate::entity::card::TileEdit {
            rewrite_advanced,
            rewrite_height: height,
            height: (height && rewrite_height).then_some(r.real("_rewriteHeight")?),
            category_changed: r.truth("_doCategoryChangedOperation")?,
            ..Default::default()
        };
        r.below("_tileOptions", &mut |q| {
            tile.buildable = (!keep_build).then_some(q.whole("buildableType")?);
            let bits = q.whole("passableMask")?;
            if !(0..=3).contains(&bits) {
                return Err(q.reject(
                    "passableMask",
                    Data("require NONE, WALK_ONLY, FLY_ONLY or ALL"),
                ));
            }
            tile.passable = (!keep_pass).then_some(bits as u8);
            tile.obstacle = q.truth("overrideObstacleLikeMoveCost")?;
            tile.advanced = q.whole("advancedBuildMask")?;
            let force = q.truth("forceSetHeightType")?;
            tile.highland = (height || force).then_some(q.whole("heightType")? == 1);
            Ok(())
        })?;
        Some(tile)
    } else {
        None
    };
    own.close(f);
    Ok(ModeSpec {
        tile,
        path_id: mode.path_id,
        display: primary,
        extra_display,
        refusal: None,
        combat: combat?,
        attack: attack?,
        trigger,
        generals: generals?,
        animations,
        signals,
        data: Assignment {
            family: Family::General,
            signal: Some("".into()), // 2BCAA5C, and of the common ones 2BCAE1C
            board: Arc::new(src.board.clone()),
            range,
        },
    })
}

impl PrefabData {
    /// Whether all is known that no mode of the unit `key` can do without.
    pub(in crate::stage) fn check_unit(&self, log: &Log, key: &str) -> Checked<()> {
        match &*self.fighter(key).invalid {
            [] => Ok(()),
            broken => Err(self.broken(log, key, "", broken)),
        }
    }
    // Keep a selected skin local to the assignment, never in the unit's shared OnceLock.
    pub(in crate::stage) fn dressed(
        &self,
        log: &Log,
        key: &str,
        skin: &str,
    ) -> Checked<Box<FighterData>> {
        let kind = self.unit_kind(key).unwrap();
        let record = self.entry(kind, key).unwrap();
        let value = self.value(log, kind, key)?.unwrap();
        let (Part::Unit(model), _) = self.decode(log, kind, key, record, value, Some(skin))? else {
            unreachable!()
        };
        if !model.invalid.is_empty() {
            return Err(self.broken(log, skin, "", &model.invalid));
        }
        if let Some(missing) = self.missing_skeletons_for(log, skin, &model) {
            return Err(missing);
        }
        if !model.has_faces() {
            return Err(self.reject(
                log,
                skin,
                "skeletonDataAsset",
                Data("require a distinct skeleton for each skin face"),
            ));
        }
        Ok(model)
    }

    fn checked_model<'a>(
        &'a self,
        log: &Log,
        key: &str,
        skin: Option<&'a FighterData>,
    ) -> Checked<&'a FighterData> {
        if let Some(model) = skin {
            return Ok(model);
        }
        if self.unit_kind(key) == Some(AssetKind::Enemy) {
            self.enemy(log, key)?;
        } else {
            self.check_operator(log, key)?;
        }
        self.check_unit(log, key)?;
        Ok(self.fighter(key))
    }
    pub(in crate::stage) fn overlap_buffs(
        &self,
        key: &str,
        board: &Blackboard,
        user: User<'_>,
        templates: &mut Templates<'_>,
    ) -> Checked<crate::engine::ability::BuffList> {
        let buffs = &self.fighter(key).overlap_buffs;
        if buffs.is_empty() {
            return Ok(Arc::default());
        }
        Faults::read(|f| {
            super::ability::resolved(
                f,
                "_willBuildOverlapBuffSource",
                buffs,
                board,
                user,
                Some(templates),
                false,
            )
        })
        .map_err(|why| user.log.broken(user.file, user.path, &why))
    }
    pub(in crate::stage) fn build_mask(&self, log: &Log, key: &str) -> Option<i32> {
        Some(self.unit(log, key).ok()??.deployment.buildable)
    }
    pub(in crate::stage) fn deployment(&self, key: &str) -> Deployment {
        self.fighter(key).deployment.clone()
    }
    /// 279DD78: the card of a token whose class is not Token keeps the values of its constructor.
    pub(in crate::stage) fn token(&self, key: &str) -> Option<TokenData> {
        let token = self.fighter(key).kind == Some(AssetKind::Token);
        token.then(|| {
            self.class(key)
                .1
                .token_data()
                .cloned()
                .unwrap_or(crate::parts::unit::PLAIN)
        })
    }

    /// `_blockMode` and `_ignoreBlockMode` of an operator.
    pub(in crate::stage) fn block(&self, key: &str) -> (MotionMode, bool) {
        self.fighter(key).block
    }

    /// The class of an operator.
    pub(in crate::stage) fn class(&self, key: &str) -> (&'static str, Arc<dyn UnitClass>) {
        self.fighter(key)
            .class
            .clone()
            .expect("an operator has a basic prefab")
    }
    /// The share of its price that an operator which [`Self::combat`] accepts gives back.
    pub(in crate::stage) fn refund(&self, key: &str) -> f32 {
        self.fighter(key).refund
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

    /// What the skeleton `spine_index` of a MultiSpineAnimator plays.
    fn other_spine(
        &self,
        log: &Log,
        kind: AssetKind,
        key: &str,
        h: &Hierarchy<'_>,
        spine_index: usize,
    ) -> Checked<FighterData> {
        let bundle = self.entry(kind, key).unwrap().bundle.as_deref();
        let mut selected = FighterData {
            spine_index,
            local_graphic: true,
            radius: self.fighter(key).radius,
            ..Default::default()
        };
        let name = match kind {
            AssetKind::Enemy => key.to_owned(),
            _ => format!("{key}_default"),
        };
        let bake = self.value(log, AssetKind::Bake, &name)?.ok_or_else(|| {
            self.reject(log, key, "BakeMuzzleData", Data("require this bake record"))
        })?;
        let file = &self.entry(AssetKind::Bake, &name).unwrap().file;
        selected.bake(h, Field::root(log, file, bake))?;
        selected.graphic(log, h, false, self, bundle);
        if !selected.invalid.is_empty() {
            return Err(self.broken(log, key, "", &selected.invalid));
        }
        if let Some(bundle) = bundle {
            selected.bind_skeletons(log, bundle, self)?;
        }
        if let Some(missing) = self.missing_skeletons_for(log, key, &selected) {
            return Err(missing);
        }
        selected.animations.drop_invalid();
        Ok(selected)
    }

    /// Those of a MultiSpineAnimator after the first. select_spine fixes that of a token before the battle.
    fn other_spines(
        &self,
        log: &Log,
        key: &str,
        h: &Hierarchy<'_>,
    ) -> Checked<Option<Vec<FighterData>>> {
        let enemy = self.unit_kind(key) == Some(AssetKind::Enemy);
        let own = many_spines(h).map(|count| if enemy { 1..count } else { 0..0 });
        let read = |i| self.other_spine(log, AssetKind::Enemy, key, h, i);
        own.map(|own| own.map(read).collect()).transpose()
    }
    /// Each skeleton that an enemy can switch to. A token has none.
    fn spines(
        &self,
        log: &Log,
        key: &str,
        (clips, body): (&Clips, &Body),
        others: &[FighterData],
    ) -> Checked<Spines> {
        let enemy = self.unit_kind(key) == Some(AssetKind::Enemy);
        let first = enemy.then(|| Ok((Arc::new(clips.clone()), body.clone())));
        let others = others.iter().map(|own| {
            let (clips, body, _) = self.stand_for(log, key, own)?;
            Ok((Arc::new(clips), body))
        });
        first.into_iter().chain(others).collect()
    }

    /// What it plays, how it can be hit, and its switcher's logical side, if any.
    // 283D698/283DAA8 and 26AE844: this index is fixed for all instances of the preset.
    pub(in crate::stage) fn select_spine(
        &self,
        log: &Log,
        key: &str,
        index: i32,
        combat: &mut Combat,
    ) -> Checked<()> {
        if index == 0 {
            return Ok(());
        }
        let kind = AssetKind::Token;
        if self.entry(kind, key).is_none() {
            return Ok(());
        }
        let raw = self.value(log, kind, key)?.unwrap();
        self.with_hierarchy(log, raw, |h| {
            let spine_index = index as usize;
            if many_spines(h).is_none_or(|count| spine_index >= count) {
                return Ok(());
            }
            let selected = self.other_spine(log, kind, key, h, spine_index)?;
            if !selected.has_faces() {
                let rule = Data("require a local loaded skeleton");
                return Err(self.reject(log, key, "_faces", rule));
            }
            let (clips, body, left) = self.stand_for(log, key, &selected)?;
            // No in-flight synchronization here: only the initial pose is active on allocation.
            let same = combat.clips.0.iter().all(|(key, prev)| {
                let Some(next) = clips.0.get(key) else {
                    return false;
                };
                let (Some(a), Some(b)) = (&prev.faces[0], &next.faces[0]) else {
                    return false;
                };
                prev.speed == next.speed
                    && prev.looping == next.looping
                    && a.markers == b.markers
                    && (a.duration == b.duration || prev.looping && a.markers.is_empty())
                    && prev.mounts.keys().eq(next.mounts.keys())
            });
            if !same {
                return Err(self.reject(
                    log,
                    key,
                    "_faces",
                    Abilities(
                        "require matching timed animations and mount keys across switched spines",
                    ),
                ));
            }
            (combat.clips, combat.body, combat.left) = (clips, body, left);
            Ok(())
        })
    }

    #[cfg(test)]
    fn stand(&self, log: &Log, key: &str) -> Checked<(Clips, Body, Option<bool>)> {
        self.stand_for(log, key, self.fighter(key))
    }
    fn stand_for(
        &self,
        log: &Log,
        key: &str,
        f: &FighterData,
    ) -> Checked<(Clips, Body, Option<bool>)> {
        let there = f.graphic.is_some() || f.animations.still();
        let graphic = there.then(|| f.graphic.clone()).ok_or_else(|| {
            let rule = Abilities("require this node, or FaceSwitcher in the skin");
            self.reject(log, key, "Graphic", rule)
        });
        let mounts = f.animations.fixed;
        // 26A95FC: an empty renderer array fails at lookup. mount_local rejects an absent mesh point.
        let hit = (f.scene_animator || f.animations.has_hit())
            .then_some(())
            .ok_or_else(|| {
                let rule = Projectiles("require a readable hit mount point in the bake record");
                self.bake_error(log, key, "mountPoints", rule)
            });
        let graphic = graphic?;
        let facing = f.facing.as_ref().expect("read with the graphic");
        let facing = facing.as_ref();
        let facing = facing.map_err(|broken| self.broken(log, key, "", broken))?;
        let mut clips = graphic
            .as_ref()
            .map_or_else(Clips::default, |graphic| f.animations.runtime(graphic));
        clips.5 = f.animations.mesh.clone();
        let elsewhere = f.animations.elsewhere.iter().cloned();
        let elsewhere = elsewhere.filter_map(|(kind, frame)| Some((kind, frame?)));
        let body = Body {
            radius: f.radius,
            graphic,
            elsewhere: elsewhere.collect(),
            single: facing.single,
            half_turn: facing.half_turn,
            mounts,
            hit: f.hit.clone(),
        };
        hit?;
        Ok((clips, body, facing.left))
    }

    fn check_clips(
        &self,
        log: &Log,
        (key, fighter): (&str, &FighterData),
        h: &Hierarchy<'_>,
        parts: &mut Components,
        mode: &ModeSpec,
        def: &UnitMode,
    ) -> Checked<()> {
        let clips = &fighter.animations;
        let enemy = fighter.enemy.iter().flatten().next();
        let dead = enemy.is_some_and(|e| e.specific_dead);
        let exit = enemy.is_some_and(|e| e.specific_exit);
        if dead || exit || mode.attack.is_some() || mode.combat.is_some() {
            if let Some(missing) = self.missing_skeletons_for(log, key, fighter) {
                return Err(missing);
            }
        }
        self.judge(log, key, "", |f| {
            let hook = mode.animations.iter().find(|h| h.when.is_none());
            let play = |key: &str| hook.map_or(Some(key), |h| h.key(key)).map(str::to_owned);
            if let Some(mesh) = &clips.mesh {
                // 2B5E1B0, 2B722F0, 2B93104, 2B93EBC: only these clocks need an optional clip's length.
                let timed = [
                    ("Born", fighter.deployment.real_born),
                    ("Die", dead || fighter.deployment.specific_die),
                    ("ReachExit", exit),
                ];
                for (state, needed) in timed {
                    if !needed {
                        continue;
                    }
                    let conditional = mode.animations.iter().filter(|h| h.when.is_some());
                    let names = conditional.filter_map(|h| h.key(state));
                    for name in names.chain(play(state).as_deref()) {
                        if mesh.clips.contains_key(name) {
                            clips.check(f, name, &[]);
                        }
                    }
                }
            }
            let used = &mut parts.played;
            for key in animation::STATES.into_iter().chain(
                parts
                    .animations
                    .values()
                    .flatten()
                    .map(|(key, _)| key.as_ref()),
            ) {
                used.extend(play(key));
                used.extend(
                    mode.animations
                        .iter()
                        .filter(|h| h.when.is_some())
                        .filter_map(|h| h.key(key).map(str::to_owned)),
                );
            }
            let mut pending: Vec<_> = mode.attack.into_iter().chain(mode.combat).collect();
            let mut seen = BTreeSet::new();
            let mut timed = BTreeSet::new();
            while let Some(ComponentKey(index)) = pending.pop() {
                if !seen.insert(index) {
                    continue;
                }
                let ability = &parts.specs[index];
                pending.extend(ability.children.iter().rev().map(|&(child, _)| child));
                let Some(keys) = parts.animations.get(&ability.path) else {
                    continue;
                };
                // EmptyAnimator has no clock (26A7EA4); NeverTrigger cannot start this attack (2B493E8).
                if mode.attack == Some(ComponentKey(index))
                    && clips.still()
                    && clips.mesh.is_none()
                    && def
                        .trigger
                        .as_ref()
                        .is_some_and(|t| t.class == "Torappu.Battle.NeverTrigger")
                {
                    continue;
                }
                let c = &h.components[&h.ids[&ability.path]];
                let waits = !c.data.empty("_animKey") || !c.data.is("_waitForAttackEvent", 0);
                for (key, timing) in keys {
                    let Some(name) = play(key) else { continue };
                    if *timing != ClipTiming::Untimed {
                        let required = *timing == ClipTiming::Required;
                        let mounts = shot_mounts(&c.data);
                        for hook in mode.animations.iter().filter(|h| h.when.is_some()) {
                            if let Some(to) = hook.key(key) {
                                clips.check_timing(f, to, &mounts, required, false);
                                timed.extend(waits.then(|| to.to_owned()));
                            }
                        }
                        clips.check_timing(f, &name, &mounts, required, false);
                        timed.extend(waits.then_some(name));
                    }
                }
            }
            let timed = timed.iter().map(String::as_str).collect();
            clips.check_timed_mixes(f, used.iter().map(String::as_str), &timed);
            Ok(())
        })
    }

    pub(in crate::stage) fn check_modes(
        &self,
        key: &str,
        graph: &Graph,
        skin: Option<&FighterData>,
    ) -> Vec<Option<LoadError>> {
        Log::load(|log| {
            let model = self.checked_model(log, key, skin)?;
            let record = self.value(log, self.unit_kind(key).unwrap(), key)?.unwrap();
            let (clips, ..) = self.stand_for(log, key, model)?;
            self.with_hierarchy(log, record, |h| {
                let mut searches = Searches::default();
                let mut parts = Components::unit(h, graph);
                let board = Blackboard::default();
                Ok(graph
                    .modes
                    .iter()
                    .enumerate()
                    .map(|(i, def)| {
                        Log::load(|log| {
                            let mut src = Sources {
                                hierarchy: h,
                                searches: &mut searches,
                                prefabs: self,
                                board: &board,
                                user: User {
                                    log,
                                    file: &self.manifest,
                                    path: key,
                                },
                                templates: None,
                                clips: Some(&clips),
                                hooks: &[],
                                skill: None,
                            };
                            let spec = self.judge(log, key, &format!("_modes[{i}]."), |f| {
                                read_mode(
                                    f,
                                    &mut parts,
                                    &mut src,
                                    def,
                                    RangeOptions {
                                        id: None,
                                        radius: -1.,
                                    },
                                    (key, i),
                                )
                            })?;
                            self.check_clips(log, (key, model), h, &mut parts, &spec, def)
                        })
                        .err()
                    })
                    .collect())
            })
        })
        .unwrap_or_else(|e| vec![Some(e); graph.modes.len()])
    }

    pub(super) fn with_hierarchy<T>(
        &self,
        log: &Log,
        value: &Value,
        read: impl FnOnce(&Hierarchy<'_>) -> Checked<T>,
    ) -> Checked<T> {
        let seen = Seen::default();
        let h = hierarchy(&self.manifest, value, &self.schema, &seen).map_err(|e| log.report(e))?;
        read(&h)
    }

    pub(in crate::stage) fn combat(
        &self,
        log: &Log,
        key: &str,
        skin: Option<&FighterData>,
        options: impl Fn(usize) -> (Arc<Blackboard>, RangeOptions),
        mut templates: Option<&mut Templates<'_>>,
        beside: Vec<Beside>,
    ) -> Checked<Combat> {
        let graph = self.graph(log, key)?;
        let model = self.checked_model(log, key, skin)?;
        let (clips, body, left) = self.stand_for(log, key, model)?;
        let record = self.value(log, self.unit_kind(key).unwrap(), key)?.unwrap();
        self.with_hierarchy(log, record, |h| {
            let others = self.other_spines(log, key, h)?;
            let mut searches = Searches::default();
            let mut parts = Components::unit(h, graph);
            let mut modes = Vec::new();
            for (i, def) in graph.modes.iter().enumerate() {
                let (board, range) = options(i);
                // A refused mode never launches its shots or contributes earlier effect draws.
                let first = parts.specs.len();
                let played = parts.played.clone();
                let mut pending = templates.as_deref_mut().filter(|_| i != 0).map(|t| {
                    let mut pending = t.pending();
                    pending.animation = t.animation.take();
                    pending.instance_owner.clone_from(&t.instance_owner);
                    pending
                });
                let mut read = |log: &Log| {
                    let mut src = Sources {
                        hierarchy: h,
                        searches: &mut searches,
                        prefabs: self,
                        board: &board,
                        user: User {
                            log,
                            file: &self.manifest,
                            path: key,
                        },
                        templates: pending.as_mut().or(templates.as_deref_mut()),
                        clips: Some(&clips),
                        hooks: &[],
                        skill: None,
                    };
                    let spec = self.judge(log, key, &format!("_modes[{i}]."), |f| {
                        read_mode(f, &mut parts, &mut src, def, range.clone(), (key, i))
                    })?;
                    for model in std::iter::once(model).chain(others.iter().flatten()) {
                        self.check_clips(log, (key, model), h, &mut parts, &spec, def)?;
                    }
                    Ok(spec)
                };
                let mode = if i == 0 {
                    read(log)?
                } else {
                    Log::load(read).unwrap_or_else(|e| ModeSpec {
                        tile: None,
                        path_id: def.path_id,
                        display: None,
                        extra_display: Vec::new(),
                        refusal: Some(Refusal(Arc::new(e))),
                        combat: None,
                        attack: None,
                        trigger: None,
                        generals: vec![],
                        animations: Arc::default(),
                        signals: [None, None],
                        data: Assignment {
                            family: Family::General,
                            signal: None,
                            board,
                            range,
                        },
                    })
                };
                if mode.refusal.is_some() {
                    // Nor does it play a clip from which, or to which, another mode could mix.
                    parts.played = played;
                }
                if let (Some(t), Some(mut pending)) = (templates.as_deref_mut(), pending) {
                    t.animation = pending.animation.take();
                    if mode.refusal.is_some()
                        && (pending.delays.delayed || !pending.delays.unverified.is_empty())
                    {
                        // Keep the installed parts, but recheck shared references under their next owner.
                        parts.keys.retain(|_, key| key.0 < first);
                        pending.delays = Default::default();
                    }
                    t.merge(pending);
                }
                modes.push(mode);
            }
            let mut commons = Vec::new();
            for own in graph
                .abilities
                .iter()
                .filter(|a| a.field.starts_with("_commonAbilities"))
            {
                let path = format!("{key}._commonAbilities");
                let mut src = Sources {
                    hierarchy: h,
                    searches: &mut searches,
                    prefabs: self,
                    board: &modes[0].data.board,
                    user: User {
                        log,
                        file: &self.manifest,
                        path: &path,
                    },
                    templates: templates.as_deref_mut(),
                    clips: Some(&clips),
                    hooks: &[],
                    skill: None,
                };
                let index = h.ids[&own.ability.path_id];
                commons.push(self.judge(log, key, &own.field, |f| parts.read(f, &mut src, index))?);
            }
            let mut assigned = Vec::new();
            for Beside {
                path_id,
                path,
                data,
            } in beside
            {
                let mut src = Sources {
                    hierarchy: h,
                    searches: &mut searches,
                    prefabs: self,
                    board: &data.board,
                    user: User {
                        log,
                        file: &self.manifest,
                        path: &path,
                    },
                    templates: templates.as_deref_mut(),
                    clips: Some(&clips),
                    hooks: &[],
                    skill: None,
                };
                let index = h.ids[&path_id];
                let field = format!("{} ", path.trim_start_matches(key));
                let part = self.judge(log, key, &field, |f| parts.read(f, &mut src, index))?;
                assigned.push((part, data));
            }
            // The unit is the first component with modes (stage/prefab/enemy.rs).
            let unit = h
                .components
                .values()
                .find(|c| c.owner == 0 && c.data.declares("_modes"));
            if let (Some(c), Some(t)) = (unit, templates.as_deref_mut()) {
                let user = User {
                    log,
                    file: &self.manifest,
                    path: key,
                };
                c.data
                    .visual_keys(user, t, &["_startEffect", "_deadEffect", "_dropEffect"]);
            }
            let own = unit.and_then(|c| match &c.kind {
                Kind::Enemy(own) => Some((own.class.as_ref().ok()?.actions()?, &c.data)),
                _ => None,
            });
            let actions = own.map(|(name, data)| {
                let user = User {
                    log,
                    file: &self.manifest,
                    path: key,
                };
                let board = Blackboard::default();
                self.judge(log, key, "", |f| {
                    super::ability::actions(f, data, name, &board, user, templates)
                })
            });
            let spines = others.map(|own| self.spines(log, key, (&clips, &body), &own));
            Ok(Combat {
                // A unit without fixtures still has a GameObject, but no collider tree.
                root_layer: h.nodes[0].layer,
                tree: self.tree(log, self.unit_kind(key).expect("resolved unit"), key)?,
                modules: vec![],
                actions: actions.transpose()?.unwrap_or_default(),
                refers: Vec::new(),
                abilities: parts.specs,
                searches: Arc::new(searches),
                modes,
                commons,
                strike: None,
                default_mode: 0,
                assigned,
                common_radius: -1.,
                enemy_skills: Vec::new(),
                trait_board: None,
                clips,
                spines: spines.transpose()?,
                body,
                left,
                clears_shots: self.fighter(key).clears_shots,
            })
        })
    }

    /// Talent, module and skill prefabs have their own PPtr namespaces.
    pub(in crate::stage) fn dynamic(
        &self,
        user: User<'_>,
        board: &Blackboard,
        at_root: bool,
        combat: &mut Combat,
        templates: &mut Templates<'_>,
    ) -> Checked<crate::entity::card::DynamicAbility> {
        let key = board.text("key").unwrap();
        let record = self.dynamic_record(user.log, key)?;
        let data = Assignment {
            family: Family::General,
            signal: Some("".into()), // 2BCC3E0, 2BD6064
            board: Arc::new(board.clone()),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        };
        let mut parts = Components::default();
        let root = self.with_hierarchy(user.log, record, |h| {
            let root = h
                .components
                .iter()
                .find(|(_, c)| c.owner == 0 && modes::is_ability(c))
                .map(|(&i, _)| i)
                .ok_or_else(|| {
                    user.log.refuse(
                        user.file,
                        user.path,
                        Data("require the dynamic ability component"),
                    )
                })?;
            let mut src = Sources {
                hierarchy: h,
                searches: Arc::make_mut(&mut combat.searches),
                prefabs: self,
                board,
                user,
                templates: Some(templates),
                clips: Some(&combat.clips),
                hooks: &[],
                skill: None,
            };
            Faults::read(|f| parts.read(f, &mut src, root))
                .map_err(|broken| user.log.broken(user.file, user.path, &broken))
        })?;
        Ok(crate::entity::card::DynamicAbility {
            tree: self.tree(user.log, AssetKind::DynamicAbility, key)?,
            name: key.into(),
            graph: parts.specs.into(),
            root,
            data,
            at_root,
        })
    }
    /// Adds the ability of a skill, a talent or a trait, which attaches in `mode`, or in the default one.
    pub(in crate::stage) fn add_ability(
        &self,
        user: User<'_>,
        key: &str,
        (path, mode): (Option<i64>, Option<usize>),
        data: Assignment,
        combat: &mut Combat,
        templates: &mut Templates<'_>,
    ) -> Checked<ComponentKey> {
        let kind = [
            AssetKind::Character,
            AssetKind::Token,
            AssetKind::Skill,
            AssetKind::Module,
        ]
        .into_iter()
        .find(|&kind| self.contains(kind, key));
        let record = kind
            .map(|kind| self.value(user.log, kind, key))
            .transpose()?
            .flatten()
            .ok_or_else(|| {
                user.log
                    .refuse(user.file, user.path, Data("require an ability prefab"))
            })?;
        let part = self.with_hierarchy(user.log, record, |h| {
            let root = match path {
                Some(id) => h
                    .ids
                    .get(&id)
                    .copied()
                    .filter(|k| h.components.get(k).is_some_and(modes::is_ability)),
                None => h
                    .components
                    .iter()
                    .find(|(_, c)| c.owner == 0 && modes::is_ability(c))
                    .map(|(&i, _)| i),
            }
            .ok_or_else(|| {
                user.log
                    .refuse(user.file, user.path, Data("require the ability component"))
            })?;
            let mut parts = Components::from_specs(std::mem::take(&mut combat.abilities));
            let mut src = Sources {
                hierarchy: h,
                searches: Arc::make_mut(&mut combat.searches),
                prefabs: self,
                board: &data.board,
                user,
                templates: Some(templates),
                clips: Some(&combat.clips),
                hooks: &combat.modes[mode.unwrap_or(combat.default_mode)].animations,
                skill: self.skill(user.log, key).and_then(|s| s.part.as_ref().ok()),
            };
            let result = Faults::read(|f| {
                let class = short(h.components[&root].name);
                let source = if data.family == Family::Skill {
                    format!(" prefab {key}")
                } else {
                    String::new()
                };
                parts.read(&f.below(&format!("{source} {class}.")), &mut src, root)
            });
            combat.abilities = parts.specs;
            result.map_err(|broken| user.log.broken(user.file, user.path, &broken))
        })?;
        combat.assigned.push((part, data));
        Ok(part)
    }

    /// MapDependentTrap._TryLoadSkin 2BB4F24: the first row of this theme, else `_defaultSkin`, which the shared
    /// record has already.
    pub(in crate::stage) fn themed_skin(&self, key: &str, theme: Option<&str>) -> Option<&str> {
        let model = self.unit(&Log::default(), key).ok()??;
        let (_, skin) = model.themes.iter().find(|(own, _)| Some(&**own) == theme)?;
        Some(&**skin).filter(|skin| model.trap_skin.as_deref() != Some(skin))
    }

    fn missing_bake(&self, log: &Log, key: &str) -> Option<Reported> {
        if let Some(skin) = &self.fighter(key).trap_skin {
            if !self.contains(AssetKind::Skin, skin) {
                return Some(self.reject(log, key, skin, Data("require this trap skin")));
            }
        }
        let rule = Data("require this bake record");
        let missing = self.fighter(key).animations.faces.is_none();
        missing.then(|| self.reject(log, key, "BakeMuzzleData", rule))
    }

    /// Names the bake record if it is missing, else the `field` it fails to provide.
    fn bake_error(&self, log: &Log, key: &str, field: &str, rule: Rule) -> Reported {
        let missing = self.missing_bake(log, key);
        missing.unwrap_or_else(|| self.reject(log, key, field, rule))
    }

    /// Reports the SkeletonDataAssets that the unit or its default skin refers to without a record.
    pub(super) fn missing_skeletons(&self, log: &Log, key: &str) -> Option<Reported> {
        self.missing_skeletons_for(log, key, self.fighter(key))
    }
    fn missing_skeletons_for(&self, log: &Log, key: &str, model: &FighterData) -> Option<Reported> {
        let rule = Data("require this SkeletonDataAsset");
        let skeletons = model.skeletons.iter();
        let missing = skeletons.filter(|s| !s.loaded);
        missing.fold(None, |_, s| Some(self.reject(log, key, &s.path, rule)))
    }

    /// Reports every animation resource the unit refers to that has no record.
    pub(in crate::stage) fn missing_animation(&self, log: &Log, key: &str) {
        self.missing_skeletons(log, key);
        self.missing_bake(log, key);
    }
}

#[cfg(test)]
impl shipped::Shipped {
    pub(crate) fn clips(key: &str) -> Arc<Clips> {
        let (clips, ..) = Log::load(|log| shipped::LEVEL_INPUTS.stand(log, key)).unwrap();
        Arc::new(clips)
    }
    /// The unit without the data of a level.
    pub(crate) fn combat(key: &str) -> Combat {
        let options = |_| {
            let range = RangeOptions {
                id: None,
                radius: -1.,
            };
            (Arc::default(), range)
        };
        let read = |log: &Log| shipped::LEVEL_INPUTS.combat(log, key, None, options, None, vec![]);
        Log::load(read).unwrap()
    }
    /// What the skeletons of an enemy play, whatever its abilities need.
    pub(crate) fn spines(key: &str) -> Spines {
        let own = &shipped::LEVEL_INPUTS;
        let read = |log: &Log| {
            let (clips, body, _) = own.stand_for(log, key, own.checked_model(log, key, None)?)?;
            let record = own.value(log, AssetKind::Enemy, key)?.unwrap();
            own.with_hierarchy(log, record, |h| {
                let others = own.other_spines(log, key, h)?.unwrap();
                own.spines(log, key, (&clips, &body), &others)
            })
        };
        Log::load(read).unwrap()
    }
    /// The same as if no legacy clip had been exported.
    pub(crate) fn clips_without_legacy(key: &str) -> Arc<Clips> {
        let mut own = PrefabData::open(Path::new("prefab_data")).unwrap();
        own.legacy = Arc::default();
        let (clips, ..) = Log::load(|log| own.stand(log, key)).unwrap();
        Arc::new(clips)
    }
}

#[test]
fn mesh_mount_distinguishes_a_constant_parent_curve_from_a_moving_bone() {
    let clips = shipped::Shipped::clips("trap_014_tower");
    let mesh = clips.mesh().unwrap();
    // idle_01: (tower × 0x3ec9932e) + (-1, 0, 0), then Mesh's X rotation (Unity 2D38E0–3944).
    assert_eq!(
        mesh.points[&MountKind::HIT].map(f32::to_bits),
        [0x3540_0000, 0x3510_0000, 0xbf3c_dd65]
    );
    for clip in [mesh.automatic.as_ref().unwrap(), &mesh.clips["Idle"]] {
        assert_eq!(clip.moves, [MountKind(5)]);
    }
}

#[test]
fn only_empty_animator_skins_can_omit_the_bake() {
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    for (key, suffix) in [
        ("token_10055_phatm2_mndclv", "sightseer#4"),
        ("token_10039_ulpia_block", "epoque#48"),
    ] {
        let skin = format!("{key}_{key}_{suffix}");
        let (clips, body, _) = Log::load(|log| {
            let model = p.dressed(log, key, &skin)?;
            p.stand_for(log, key, &model)
        })
        .unwrap();
        assert!(clips.0.is_empty() && clips.mesh().is_none());
        assert!(body.mounts[1].is_some() && body.mounts[2].is_some());
        assert_ne!(body.mounts[1], body.mounts[2]);
    }
    let skin = "char_497_ctable_defaultskin";
    p.records
        .get_mut(&AssetKind::Bake)
        .unwrap()
        .remove(skin)
        .unwrap();
    let error = Log::load(|log| p.dressed(log, "char_497_ctable", skin).map(|_| ())).unwrap_err();
    assert!(error.to_string().contains("require the selected skin bake"));
}

#[test]
fn mesh_mount_uses_the_reset_skin_root() {
    for key in ["trap_007_ballis", "trap_214_dqballis", "trap_1644_akbowf"] {
        let clips = shipped::Shipped::clips(key);
        assert_eq!(
            clips.mesh().unwrap().points[&MountKind(2)][2],
            -0.3412,
            "{key}"
        );
    }
}

#[test]
fn a_device_uses_the_animator_it_points_at_not_the_first_mesh() {
    let p = &*shipped::LEVEL_INPUTS;
    let (clips, body, _) = Log::load(|log| p.stand(log, "trap_1518_lhdoor")).unwrap();
    assert!(body.single && clips.mesh().is_none());
    let born = clips.0["Born"].faces[0].as_ref().unwrap();
    assert_eq!((&*born.name, born.duration), ("Start", 1.));
}

#[test]
fn mesh_mount_follows_the_parent_of_the_trap_animator() {
    let clips = shipped::Shipped::clips("trap_218_fttree");
    let points = &clips.mesh().unwrap().points;
    assert_eq!(points[&MountKind(1)], [0., 0.29300004, 0.5074909]);
    assert_eq!(points[&MountKind(3)], [0., 0.00356403, -0.31382686]);
}

/// Its points hang on MountPoint, beside the Graphic with the animator.
#[test]
fn a_mesh_mount_beside_the_animator_follows_the_root() {
    let clips = shipped::Shipped::clips("trap_247_crfilm");
    let points = &clips.mesh().unwrap().points;
    // MountPoint leans by -30 degrees about x: (0.3, -0.5196) and (0.7, -1.2124) in it.
    for (kind, y, z) in [(MountKind::HIT, 0., -0.6), (MountKind(3), 0., -1.4)] {
        let [a, b, c] = points[&kind];
        assert!(a == 0. && (b - y).abs() < 1e-4 && (c - z).abs() < 1e-4);
    }
}

/// 26AA81C: with `_hitTransformStable` the hit point is the animator, not its first renderer like the muzzle and
/// like the hit point of the device above, which does not have the flag.
#[test]
fn the_hit_point_of_a_stable_mesh_is_its_animator() {
    let clips = shipped::Shipped::clips("trap_025_prison");
    let points = &clips.mesh().unwrap().points;
    assert_eq!(points[&MountKind::HIT], [0.; 3]);
    assert_eq!(points[&MountKind(2)], points[&MountKind(3)]);
    assert_ne!(points[&MountKind(2)], [0.; 3]);
}

#[test]
fn b4_parrot_default_replacement_is_a_pose_not_an_ability_clock() {
    use crate::entity::{AnimationChange, AnimationHook};
    let (b, id, _) = crate::engine::edited_neighbours(|_| {});
    let mut combat = (*b.unit(id).combat).clone();
    combat.modes[0].animations = vec![AnimationHook::default()].into();
    let key = "enemy_10045_parrot";
    let p = &*shipped::LEVEL_INPUTS;
    assert_eq!(p.fighter(key).animations.duration("Default_B"), Some(0.));
    let check = |plan: &AnimationPlan| Log::load(|log| plan.check(log, p, key, None, &combat));
    let mut plan = AnimationPlan::default();
    plan.changes.push(AnimationChange {
        mode: Some(0),
        pairs: vec![["Default".into(), "Default_B".into()]],
        overwrite: true,
    });
    check(&plan).unwrap();
    plan.mounts.insert("Default".into(), vec![]);
    assert!(
        check(&plan)
            .unwrap_err()
            .to_string()
            .contains("Default_B.duration")
    );
}

#[test]
fn a_runtime_replacement_checks_the_destination_and_the_launch_mount() {
    use crate::entity::{AnimationChange, AnimationHook};
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    let mut combat = (*b.unit(id).combat).clone();
    combat.modes[0].animations = vec![AnimationHook::default()].into();
    let key = "enemy_1201_sfzhi";
    let unbaked = shipped::with_unbaked_key(key, "missing");
    let check = |plan: &AnimationPlan, data: &PrefabData| {
        Log::load(|log| plan.check(log, data, key, None, &combat))
    };
    let data = &*shipped::LEVEL_INPUTS;
    let mut plan = AnimationPlan::default();
    plan.changes.push(AnimationChange {
        mode: Some(0),
        pairs: vec![["base".into(), "Attack".into()]],
        overwrite: false,
    });
    plan.mounts.insert("base".into(), vec![MountKind(2)]);
    check(&plan, data).unwrap();
    plan.mounts.get_mut("base").unwrap().push(MountKind(255));
    assert!(
        check(&plan, data)
            .unwrap_err()
            .to_string()
            .contains("mountPoints")
    );
    plan.mounts.clear();
    plan.changes[0].pairs[0] = ["Attack".into(), "missing".into()];
    check(&plan, data).unwrap();
    assert!(
        check(&plan, &unbaked)
            .unwrap_err()
            .to_string()
            .contains("missing.duration")
    );
    b.unit_mut(id).clips = shipped::Shipped::clips(key);
    b.unit_mut(id).modes[0].animations = combat.modes[0].animations.clone();
    assert!(b.play_animation(id, "Idle", true));
    assert!(b.clip_time(id, "Attack").is_some());
    assert!(b.change_animation_pairs(id, &plan.changes[0]));
    assert_eq!(b.clip_time(id, "Attack"), None);
    assert!(!b.play_animation(id, "Attack", true));
    assert_eq!(&*b.unit(id).animator_state.as_ref().unwrap().0, "Idle");
    plan.changes[0].pairs[0][0] = "missing".into();
    check(&plan, &unbaked).unwrap();
    plan.changes.clear();
    plan.emitted.insert("missing".into());
    plan.mounts.insert("missing".into(), vec![]);
    check(&plan, data).unwrap();
    assert!(
        check(&plan, &unbaked)
            .unwrap_err()
            .to_string()
            .contains("missing.duration")
    );
}

#[test]
fn r4_b1_toggleable_reads_both_modes_and_evaluates_level_at_playback() {
    use crate::engine::{
        BattleController,
        env::{Component, Manager, Part},
    };
    struct Level(i32);
    impl Component for Level {}
    impl Manager for Level {
        fn firework_level(&self, _: &BattleController, _: Part) -> Option<i32> {
            Some(self.0)
        }
    }
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    let key = "env_020_act38side";
    shipped::Shipped::sample("token/trap_186_cnvfwks", &[], |_, _, h| {
        let modes = h
            .components
            .values()
            .filter(|c| short(c.name) == "TrapMode");
        assert_eq!(modes.clone().count(), 2);
        for m in modes {
            let Hook(hooks) = Faults::read(|f| Ok(Hook::read(f, h, &m.data).unwrap())).unwrap();
            b.unit_mut(id).modes[0].animations = hooks.into();
            for (level, attack, idle) in [
                (0, "Attack_1", "Idle"),
                (1, "Attack_2", "Idle_2"),
                (2, "Attack_3", "Idle_3"),
            ] {
                b.create_env(
                    Arc::new(crate::parts::env::Env {
                        key: key.into(),
                        side: crate::entity::BattleSide::Neutral,
                        defaults: Default::default(),
                        input: Default::default(),
                        managers: vec![Arc::new(Level(level))],
                        executors: vec![],
                        release: None,
                    }),
                    None,
                );
                assert_eq!(
                    Clips::resolve_key("Attack_1", b.unit(id), &b, None),
                    Some(attack)
                );
                assert_eq!(Clips::resolve_key("Idle", b.unit(id), &b, None), Some(idle));
                b.remove_env(key);
            }
        }
    });
}

#[test]
fn r4_b1_multi_graphic_follows_the_indexed_link_not_transform_order() {
    let key = "trap_186_cnvfwks";
    let p = &*shipped::LEVEL_INPUTS;
    let unit = p.fighter(key);
    assert!(unit.invalid.is_empty(), "{:?}", unit.invalid);
    assert!(unit.facing.as_ref().unwrap().as_ref().unwrap().single);
    assert_eq!(unit.animations.duration("Idle"), Some(1.));
    assert_eq!(unit.skeletons.len(), 1);
    assert_eq!(unit.skeletons[0].asset, 2888383763309173890);
    let mut next = FighterData {
        spine_index: 1,
        ..Default::default()
    };
    shipped::Shipped::sample("token/trap_186_cnvfwks", &[], |_, _, h| {
        next.graphic(&Log::default(), h, false, p, None);
    });
    assert!(next.invalid.is_empty(), "{:?}", next.invalid);
    assert_eq!(next.skeletons[0].asset, -1202900908785459464);
}

#[test]
fn a_muzzle_on_the_animator_is_baked_relative_to_the_unit_root() {
    let (clips, body, _) = shipped::LEVEL_INPUTS
        .stand(&Log::default(), "enemy_1191_krgrg")
        .unwrap();
    let (mut b, _, _) = crate::engine::edited_neighbours(|_| {});
    let id = b.enemies().next().unwrap().0;
    b.unit_mut(id).body = Some(body);
    b.unit_mut(id).clips = Arc::new(clips);
    b.enemy_mut(id).holder = (0., -0.2);
    let [x, y, z] = b.root_position(id);
    let (ax, ay) = b.map().anchor();
    let expected = [x + ax - ax, y - 0.2 + ay - ay, z - 0.06];
    b.play_at_speed(id, "Attack", 1.).unwrap();
    b.tick_animation(id, 0.1);
    assert_eq!(b.mount_point(id, MountKind(2)), expected);
    b.unit_mut(id).mount_sample = None;
    b.unit_mut(id).playback = None;
    assert_eq!(b.mount_point(id, MountKind(2)), expected);
}

#[test]
fn mounted_muzzle_uses_the_animator_only_for_a_null_transform() {
    use shipped::{LEVEL_INPUTS, Shipped};
    let p = &*LEVEL_INPUTS;
    for key in ["enemy_1201_sfzhi", "enemy_1201_sfzhi_2"] {
        let graph = p.graph(&Log::default(), key).unwrap();
        let modes = p.check_modes(key, graph, None);
        assert!(modes[0].is_none(), "{key}: {:?}", modes[0]);
        let (clips, body, _) = p.stand(&Log::default(), key).unwrap();
        assert!(!clips.0["Attack"].mounts.contains_key(&MountKind(2)));
        assert_eq!(body.mounts[2], Some([[0.; 3]; 2]));
        assert!(
            matches!(body.frame(MountKind(2)), Some(Graphic::Animator { below, .. }) if below.is_empty())
        );
        assert!(
            matches!(body.frame(MountKind(0)), Some(Graphic::Animator { below, .. }) if !below.is_empty())
        );
        let (mut b, _, _) = crate::engine::edited_neighbours(|_| {});
        let id = b.enemies().next().unwrap().0;
        b.unit_mut(id).body = Some(body);
        b.unit_mut(id).clips = Arc::new(clips);
        b.play_at_speed(id, "Attack", 1.).unwrap();
        assert_ne!(b.mount_point(id, MountKind(2)), b.root_position(id));
        assert_ne!(
            b.mount_point(id, MountKind(2)),
            b.mount_point(id, MountKind::HIT)
        );
    }
    let key = "enemy_1201_sfzhi";
    let muzzle = serde_json::json!([0, 6187183784620833082_i64]);
    Shipped::sample(
        &format!("enemy/{key}"),
        &[("_muzzleTransform", muzzle)],
        |_, _, h| {
            let mut unit = FighterData::default();
            let record = p.entry(AssetKind::Bake, key).unwrap();
            let log = Log::default();
            let bake = p.value(&log, AssetKind::Bake, key).unwrap().unwrap();
            unit.animations
                .bake(Field::root(&log, &record.file, bake))
                .unwrap();
            let bundle = p
                .entry(AssetKind::Enemy, key)
                .unwrap()
                .bundle
                .as_deref()
                .unwrap();
            unit.graphic(&Log::default(), h, false, p, Some(bundle));
            unit.bind_skeletons(&Log::default(), bundle, p).unwrap();
            let bad = Faults::read(|f| {
                unit.animations.check(f, "Attack", &[MountKind(2)]);
                Ok(())
            })
            .unwrap_err();
            assert!(bad.iter().any(|(path, _)| path == "Attack.mountPoints"));
        },
    );
}

#[test]
fn mounted_three_faces_keep_the_front_track_and_their_own_names() {
    let clips = shipped::Shipped::clips("trap_243_tempturn");
    let born = &clips.0["Born"];
    for (i, name) in ["Start", "Start_up", "Start_down"].into_iter().enumerate() {
        assert_eq!(born.faces[i].as_ref().unwrap().name.as_ref(), name);
    }
    let clips = shipped::Shipped::clips("token_10052_radian_tower2");
    for face in &clips.0["Attack"].faces {
        assert_eq!(
            face.as_ref().unwrap().markers.as_ref(),
            &[(0.5, crate::entity::Marker::Attack)]
        );
    }
}

#[test]
fn a_single_skeleton_shares_each_clips_muzzle_with_its_back_timeline() {
    let (clips, body, _) = shipped::LEVEL_INPUTS
        .stand(&Log::default(), "token_10036_lasher_mcbird")
        .unwrap();
    assert!(body.mounts[2].is_none());
    let pose = |back| crate::entity::Pose {
        holder: None,
        left: false,
        back,
        turn: None,
    };
    let [attack, skill] = ["Attack", "Skill"].map(|key| {
        let clip = &clips.0[key];
        assert_eq!(clip.face(1, clips.1), Some(1));
        let muzzle = &clip.mounts[&MountKind(2)];
        let front = muzzle.point(0., pose(false), false).unwrap();
        assert_eq!(muzzle.point(0., pose(true), false), Some(front), "{key}");
        front
    });
    assert_ne!(attack, skill);
}

#[test]
fn a_second_skeleton_does_not_borrow_a_front_only_muzzle() {
    let (clips, ..) = shipped::LEVEL_INPUTS
        .stand(&Log::default(), "char_194_leto")
        .unwrap();
    assert!(clips.0["Attack"].faces[1].is_some());
    let down = &clips.0["Attack_Down"];
    assert!(down.faces[1].is_none());
    let back = crate::entity::Pose {
        holder: None,
        left: false,
        back: true,
        turn: None,
    };
    assert_eq!(down.mounts[&MountKind(2)].point(0., back, false), None);
}

/// GetMountPoint 26B45C0 and 26A5630, PoolManager.Allocate 4A0279C. The points were worked out apart from this
/// reader, in double precision, from the links of each prefab and its bake record.
#[test]
fn mounted_points_go_through_the_nodes_of_devices_and_of_single_faces() {
    let pose = crate::entity::Pose {
        holder: None,
        left: false,
        back: false,
        turn: None,
    };
    for (key, clip, points) in [
        // The prefab of a device has its own animator, below a holder that is turned or not.
        (
            "token_10005_mgllan_drone2",
            "Attack",
            [(1, [0., 0.4662, -0.5846]), (2, [0.0006, 0.4368, -0.5677])],
        ),
        (
            "token_10000_silent_healrb",
            "Idle",
            [(0, [0., -0.1886, -0.2066]), (1, [0., 0.435, -0.5666])],
        ),
        // Its class is Character.
        (
            "token_10003_cgbird_bird",
            "Default",
            [(1, [0., 0.2323, -0.2496]), (3, [0., 0.6298, -0.4791])],
        ),
        (
            "token_10022_kazema_shadow",
            "Attack",
            [(1, [0., 0.2323, -0.2496]), (3, [0., 0.7467, -0.5466])],
        ),
        // The skin of an operator with one face.
        (
            "char_101_sora",
            "Idle",
            [(1, [-0.03, 0.2323, -0.2496]), (3, [-0.03, 0.7467, -0.5466])],
        ),
        (
            "char_4045_heidi",
            "Default",
            [(3, [0., 0.7467, -0.5466]), (5, [0.2057, 0.341, -0.3123])],
        ),
    ] {
        let clips = shipped::Shipped::clips(key);
        for (kind, expected) in points {
            let mount = &clips.0[clip].mounts[&MountKind(kind)];
            let point = mount
                .point(0., pose, false)
                .unwrap()
                .map(crate::math::round4);
            assert_eq!(point, expected, "{key} {clip} {kind}");
        }
    }
}

#[test]
fn a_trap_keeps_its_direction_requirement() {
    let p = &*shipped::LEVEL_INPUTS;
    assert!(p.deployment("trap_080_garage").need_specify_direction);
    assert!(!p.deployment("trap_001_crate").need_specify_direction);
}

/// Character.isToken 2B5B8E8 asks the character table, and TokenCard.OnFetchDataFromPrefab 279DD78 a component of
/// class Token. A device of class Character keeps the values of the constructor (279CDD0).
#[test]
fn a_device_of_class_character_has_the_card_of_a_token() {
    let p = &*shipped::LEVEL_INPUTS;
    let own = p.token("token_10003_cgbird_bird").unwrap();
    assert_eq!(
        (own.side, own.category, own.initial),
        (BattleSide::Ally, 1, 1)
    );
    assert!(matches!(own.policy, crate::entity::card::Policy::Default));
    assert!(!own.no_tile_buff && !own.recharge_once && !own.trap);
    // Of class Token, with values of its own.
    assert!(p.token("token_10005_mgllan_drone2").is_some());
    assert!(p.token("char_101_sora").is_none());
}
