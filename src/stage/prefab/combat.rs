use super::ability::{Components, Sources};
use super::animation::{Animations, ClipData};
use super::common::short;
use super::talent::TraitPrefab;
use super::*;
use crate::engine::{Blackboard, Fp, RangeOptions};
use crate::entity::card::{Deployment, Overlap, TokenData};
use crate::entity::{
    Assignment, Body, Clips, Combat, ComponentKey, Family, Graphic, ModeSpec, MountKind, Refusal,
    Searches,
};
use crate::parts::node::{Templates, User};
use crate::read::Fields;
use crate::read::Rule::{Abilities, Projectiles};
use crate::read::{LoadError, Reported};
use crate::stage::map::MotionMode;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct FighterData {
    pub(super) local_graphic: bool,
    pub(super) trap_skin: Option<String>,
    /// That of its root, if that is a [`Kind::BasicCharacter`], which every operator requires.
    pub(super) class: Option<Arc<dyn UnitClass>>,
    /// What share of its price a withdrawal gives back.
    refund: f32,
    /// `_blockMode` and `_ignoreBlockMode` of an operator.
    block: (MotionMode, bool),
    pub(super) overlap_buffs: Vec<crate::parts::buff::Request>,
    deployment: Deployment,
    replacements: std::collections::BTreeMap<String, crate::entity::card::ShotPair>,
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
    /// Both assets must resolve. The Born animation itself is optional (2B70D78).
    loaded: bool,
}
/// The keys that the `_animatorHooker` of a mode replaces while the mode is current (2BC4B08), each with
/// what the unit plays in its place, once for each request (26F2320-98). It is empty without one.
#[derive(Default)]
struct Hook(Vec<crate::entity::AnimationHook>);
impl Hook {
    fn read(f: &Faults<'_>, h: &Hierarchy<'_>, mode: &Slot<'_, '_>) -> Option<Self> {
        let id = mode.value("_animatorHooker")?[1].as_i64()?;
        if id == 0 {
            return Some(Self::default());
        }
        let c = h.components.get(h.ids.get(&id)?)?;
        let simple = |c: &Component<'_>, when| {
            if c.name != "Torappu.Battle.SimpleUnitAnimatorHooker" {
                return None;
            }
            let hooker = &c.data;
            if !hooker.empty("_excludeAnimKeys") || !hooker.empty("_disableSwitchSettings") {
                return None;
            }
            let text = |pair: &Slot<'_, '_>, name| Some(pair.value(name)?.as_str()?.to_owned());
            let pairs = hooker
                .get("_replaceAnimPairs")
                .ok()?
                .elements()
                .ok()?
                .map(|p| Some([text(&p, "fromAnimKey")?, text(&p, "toAnimKey")?]))
                .collect::<Option<_>>()?;
            hooker.close(&f.below("SimpleUnitAnimatorHooker."));
            Some(crate::entity::AnimationHook { when, pairs })
        };
        if c.name != "Torappu.Battle.ToggleableAnimatorHooker" {
            return Some(Self(vec![simple(c, None)?]));
        }
        let mut hooks = Vec::new();
        for p in c.data.get("_checkerHookerPairs").ok()?.elements().ok()? {
            let linked = |name| h.components.get(&p.get(name).ok()?.target(&h.ids).ok()??);
            let condition = linked("toggleableHookerChecker")?;
            if short(condition.name) != "Act38SideToggleableHookerChecker" {
                return None;
            }
            let mut r = Raw(f, &condition.data);
            let when = (r.word("_eventSystemKey").ok()??, r.whole("_level").ok()?);
            condition.data.close(f);
            hooks.push(simple(linked("hooker")?, Some(when))?);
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
/// The mount points from which the ability `d` launches.
fn shot_mounts(d: &Slot<'_, '_>) -> Vec<MountKind> {
    if d.value("_projectileKey").is_none() {
        return Vec::new();
    }
    let kind = |value: &Value| Some(MountKind(u8::try_from(value.as_i64()?).ok()?));
    let all = |points: Slot<'_, '_>| -> Vec<_> {
        let points = points.elements().into_iter().flatten();
        points.filter_map(|p| kind(p.field.value)).collect()
    };
    let mut mounts = match d.get("_mountGroup") {
        Ok(group) if d.is("_useMountGroup", 1) => group.get("mountPoints").map_or(Vec::new(), all),
        _ => d
            .value("_mountPointType")
            .and_then(kind)
            .into_iter()
            .collect(),
    };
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
/// `solid` one.
pub(super) fn physical(f: &Faults<'_>, c: &Component<'_>, solid: bool) {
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
        own.check(solid || offset.ok() == Some([0; 2]), "m_Offset", rule);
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

const IDLE: &str = "require no ability outside _combat and _attack; a run would not execute it";

fn idle(field: &str, ability: &Ability) -> String {
    format!("{field} {} [0,{}]", ability.class, ability.path_id)
}

const ANIMATORS: [&str; 3] = [
    "Torappu.Battle.SingleSpineAnimator",
    "Torappu.Battle.CharacterAnimator",
    "Torappu.Battle.ThreeFaceAnimator",
];

/// How the animator of a unit faces.
#[derive(Clone, Copy)]
struct Facing {
    /// The side FaceSwitcher.Reset (26A5B90) leaves the graphic on, right only for 1 (get_faceSign
    /// 26A4BFC); an enemy's route and an operator's deployment then turn it.
    left: bool,
    half_turn: Fp,
}
fn root_enemy(h: &Hierarchy<'_>) -> bool {
    let mut root = h.components.values().filter(|c| c.owner == 0);
    root.any(|c| matches!(c.kind, Kind::Enemy(_)))
}
/// The animator that turns the unit, and its FaceSwitcher.
fn turning<'h, 'a>(h: &'h Hierarchy<'a>) -> Option<&'h Component<'a>> {
    let mut components = h.components.values();
    components.find(|c| ANIMATORS.contains(&c.name))
}
fn switcher<'h, 'a>(h: &'h Hierarchy<'a>) -> Option<&'h Component<'a>> {
    let own = turning(h)?.data.get("_faceSwitcher").ok()?;
    h.components.get(&own.target(&h.ids).ok()??)
}
fn facing(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Facing> {
    if h.components.values().any(animator::is_still) {
        return Ok(Facing {
            left: false,
            half_turn: Fp::default(),
        });
    }
    let animator = turning(h);
    if let Some(animator) = animator.filter(|c| c.name == ANIMATORS[0]) {
        let flags = &[("_neverImmediatelyFaceSwitcher", 0)];
        animator.data.flags(f, Abilities, flags);
    }
    if !root_enemy(h)
        && animator.is_some_and(|c| c.name == ANIMATORS[0] && c.data.empty("_faceSwitcher"))
    {
        return Ok(Facing {
            left: false,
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
        left: *side? != 1,
        half_turn: Fp::from_float(time) / Fp::from(2),
    })
}
pub(super) const RESTS: Rule = Abilities("require no rotation, or the known roll about z");
/// Whether a FaceSwitcher rests in a rotation that [`Graphic`] can turn: none, or the one roll that
/// the skins have.
pub(super) fn rests([x, y, z, w]: [u32; 4]) -> bool {
    const ROLL: f32 = f32::from_bits(0xb305_3eb1);
    let [x, y, z, w] = [x, y, z, w].map(f32::from_bits);
    [x, y, w] == [0., 0., 1.] && (z == 0. || z == ROLL)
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
        // Both belong to the interactive placement preview, not CheckBuildable (2BEEE90).
        q.truth("needSpecifyDirection")?;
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
    pub(super) fn unit(&mut self, h: &Hierarchy<'_>, graph: &Graph, character: bool) {
        if !character {
            self.enemy = Some(Faults::read(|f| enemy::read(f, h)));
        }
        self.check(|this, f| {
            // What this lacks it has reported.
            let _ = this.body(f, h);
            let rule = Data("require at least one mode");
            f.check(!graph.modes.is_empty(), "_modes", rule);
            let class = this.enemy.as_ref().and_then(|own| own.as_ref().ok());
            let asked = class.map_or(&[][..], |own| own.class.refers());
            for ability in &graph.abilities {
                // `Loader::enemy` requires the talent or the skill of one that the class asks itself.
                if !asked.contains(&&*ability.field) {
                    let _ = this.beside_modes(f, h, ability, character);
                }
            }
        });
        let talents = graph.talents.iter();
        let talents = talents.map(|talent| Faults::read(|f| TalentPrefab::read(f, h, talent)));
        self.talents = talents.collect();
        let skills = graph.enemy_skills.iter();
        let skills = skills.map(|part| Faults::read(|f| EnemySkillPrefab::read(f, h, part)));
        self.enemy_skills = skills.collect();
        if !character || self.local_graphic && self.trap_skin.is_none() {
            self.graphic(h, false);
        }
        self.check(|_, f| {
            for c in h.components.values() {
                match c.kind {
                    Kind::Enemy(_) | Kind::BasicCharacter { .. } => c.data.close(f),
                    _ => physical(f, c, !character && enemy::is_solid(c)),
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
        if common {
            self.actives.push(ActivePrefab::read(below, h, component)?);
        } else if character && field == "_traitAbility" {
            let below = &f.below(&format!("{} ", idle(field, ability)));
            self.own_trait = TraitPrefab::read(below, h, component)?;
        } else if field.starts_with("_commonAbilities")
            && super::ability::registered(&ability.class)
        {
            // Its component reader handles the effect and validator fields when binding the graph.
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
        let token = basic
            .as_ref()
            .is_some_and(|(_, class, _)| class.token_data().is_some());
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
        if let Some((c, class, refund)) = basic {
            (self.class, self.refund) = (Some(Arc::clone(class)), refund);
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
            self.local_graphic =
                token && (c.data.empty("_skinHolder") || !c.data.empty("_animator"));
            if self.local_graphic {
                // MapDependentTrap 2BB4E0C has no local animator. Without a theme it requests _defaultSkin.
                if c.data.declares("_defaultSkin") && c.data.empty("_animator") {
                    self.trap_skin = Raw(f, &c.data).word("_defaultSkin")?;
                }
                let _ = super::ability::reference(f, h, &c.data, "_animator")?;
            } else {
                c.data.unset(f, Cards, &["_animator"]);
            }
            // With it turns the range of a skill (2B6C898, 27B6C30).
            let turned = "_directionTransform";
            let rule = Abilities("require an object that turns with the operator");
            let turns = !c.data.empty(turned);
            f.check(token || turns, turned, rule);
            let holder = c.data.get("_skinHolder");
            let holder = holder
                .and_then(|holder| holder.target(&h.ids))
                .ok()
                .flatten();
            let holder = holder.and_then(|holder| h.components.get(&holder));
            // 2B69108 uses the unit's own transform for a null skin holder.
            let holder = holder
                .map(|c| c.owner)
                .or_else(|| self.local_graphic.then_some(c.owner));
            self.holder_tilt = holder.map(|holder| {
                let [x, .., w] = h.nodes[holder].rotation;
                (f32::from_bits(x), f32::from_bits(w))
            });
            let rule = Abilities("require a character graphic holder");
            f.check(self.holder_tilt.is_some(), "_skinHolder", rule);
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

    pub(super) fn graphic(&mut self, h: &Hierarchy<'_>, skin: bool) {
        self.facing = Some(Faults::read(|f| facing(f, h)));
        self.check(|this, f| {
            this.animators(f, h, skin);
            let Some(hook) = h
                .components
                .values()
                .find(|c| c.name == "Torappu.Battle.CharacterSkinHooker")
            else {
                return;
            };
            let mut raw = Raw(f, &hook.data);
            if !matches!(raw.truth("_useFakeProjectile"), Ok(true)) {
                return;
            }
            let mut skin_logic = false;
            if hook.data.declares("_battleLogicConfig") {
                let _ = raw.below("_battleLogicConfig", &mut |config| {
                    skin_logic = config.truth("enabled")?;
                    Ok(())
                });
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
        match Faults::read(|f| animator::still(f, h)) {
            Ok(None) => {}
            Ok(Some(points)) => {
                self.animations.faces = Some(&[]);
                self.animations.fixed = points.map(|point| point.map(|point| [point; 2]));
                return;
            }
            Err(broken) => {
                self.invalid.extend(broken);
                return;
            }
        }
        if skin || self.local_graphic {
            let node = if skin { switcher(h) } else { turning(h) };
            self.graphic = node.map(|c| {
                let n = &h.nodes[c.owner];
                Graphic {
                    holder_tilt: self.holder_tilt,
                    offset: n.position.map(f32::from_bits),
                    scale: n.scale.map(f32::from_bits),
                    roll: if skin {
                        f32::from_bits(n.rotation[2])
                    } else {
                        0.
                    },
                    below: [].into(),
                }
            });
            return;
        }
        let Some(own) = turning(h).filter(|c| c.name == ANIMATORS[0]) else {
            return;
        };
        match Faults::read(|f| animator::spine(f, h, own)) {
            Ok(spine) => {
                self.graphic = Some(spine.graphic);
                self.animations.elsewhere = spine.elsewhere;
            }
            Err(broken) => self.invalid.extend(broken),
        }
    }

    // Clip lookup uses the face's SkeletonDataAsset (26B24FC, 26B2510), not the unit name.
    pub(super) fn bind_skeletons(&mut self, bundle: &str, spines: &Spines<'_>) {
        for (i, face) in self.skeletons.iter_mut().enumerate() {
            if let Some((file, data)) = spines.get(bundle, face.file, face.asset) {
                self.animations.spine(i, file, data);
                face.loaded = true;
            }
        }
    }

    pub(super) fn has_faces(&self) -> bool {
        let required = if self.animations.three.is_some() {
            3
        } else {
            2
        };
        self.skeletons.len() == required
            && self.skeletons.iter().enumerate().all(|(i, s)| {
                s.file == 0 && s.loaded && self.skeletons[..i].iter().all(|p| p.asset != s.asset)
            })
    }

    fn animators(&mut self, f: &Faults<'_>, h: &Hierarchy<'_>, skin: bool) {
        let one = |c: &Component<'_>, field| c.data.bits(field).ok() == Some(1f32.to_bits());
        let three = turning(h).filter(|c| c.name == ANIMATORS[2]);
        let order = three.map(|c| {
            ["_front", "_back", "_down"].map(|key| {
                c.data
                    .get(key)
                    .ok()?
                    .get("skeleton")
                    .ok()?
                    .target(&h.ids)
                    .ok()?
            })
        });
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
            if ANIMATORS.contains(&c.name) {
                let scale = "_spineScale";
                f.check(one(c, scale), scale, Abilities("require scale 1"));
                if self.local_graphic && c.name == ANIMATORS[0] && self.animations.faces.is_none() {
                    self.animations.local_spine = true;
                    self.animations.faces = Some(&["Default"]);
                    match animator::single(f, h, c) {
                        Ok(points) => self.animations.fixed = points.map(|p| p.map(|v| [v; 2])),
                        Err(_) => return,
                    }
                }
                if c.name == ANIMATORS[2] {
                    let Ok(rules) = super::animation::Three::read(&mut Raw(f, &c.data)) else {
                        return;
                    };
                    self.animations.three = Some(rules);
                }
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
        if let Some(order) = order {
            f.check(
                order
                    .iter()
                    .all(|k| skeletons.iter().any(|(i, _)| Some(*i) == *k)),
                "_down",
                Data("require three local skeletons"),
            );
            skeletons.sort_by_key(|(i, _)| order.iter().position(|k| *k == Some(*i)));
        }
        self.skeletons.extend(skeletons.into_iter().map(|(_, s)| s));
        let switcher = switcher(h).filter(|_| skin);
        let rests = switcher.is_none_or(|c| rests(h.nodes[c.owner].rotation));
        f.check(rests, "FaceSwitcher.m_LocalRotation", RESTS);
    }
}
fn read_mode(
    f: &Faults<'_>,
    parts: &mut Components,
    src: &mut Sources<'_, '_>,
    mode: &UnitMode,
    range: RangeOptions,
) -> Checked<ModeSpec> {
    let h = src.hierarchy;
    let own = &h.components[&h.ids[&mode.path_id]].data;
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
        let advanced = r.truth("_rewriteTileAdvancedBuildMask")?;
        let height = r.truth("_rewriteTileHeightType")?;
        let rewrite_height = r.truth("_rewriteTileHeight")?;
        let mut tile = crate::entity::card::TileEdit {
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
            tile.advanced = advanced.then_some(q.whole("advancedBuildMask")?);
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
        data: Assignment {
            family: Family::General,
            signal: None,
            board: Arc::new(src.board.clone()),
            range,
        },
    })
}

impl PrefabData {
    /// Whether all is known that no mode of the unit `key` can do without.
    pub(in crate::stage) fn check_unit(&self, log: &Log, key: &str) -> Checked<()> {
        match &*self.fighters[key].invalid {
            [] => Ok(()),
            broken => Err(self.broken(log, key, "", broken)),
        }
    }
    pub(in crate::stage) fn replacements(
        &self,
        key: &str,
    ) -> std::collections::BTreeMap<String, crate::entity::card::ShotPair> {
        self.fighters[key].replacements.clone()
    }
    pub(in crate::stage) fn overlap_buffs(
        &self,
        key: &str,
        board: &Blackboard,
        user: User<'_>,
        templates: &mut Templates<'_>,
    ) -> Checked<crate::engine::ability::BuffList> {
        let buffs = &self.fighters[key].overlap_buffs;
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
    pub(in crate::stage) fn build_mask(&self, key: &str) -> Option<i32> {
        Some(self.fighters.get(key)?.deployment.buildable)
    }
    pub(in crate::stage) fn deployment(&self, key: &str) -> Deployment {
        self.fighters[key].deployment.clone()
    }
    pub(in crate::stage) fn token(&self, key: &str) -> Option<TokenData> {
        self.class(key).token_data().cloned()
    }

    /// `_blockMode` and `_ignoreBlockMode` of an operator.
    pub(in crate::stage) fn block(&self, key: &str) -> (MotionMode, bool) {
        self.fighters[key].block
    }

    /// The class of an operator.
    pub(in crate::stage) fn class(&self, key: &str) -> Arc<dyn UnitClass> {
        let class = &self.fighters[key].class;
        Arc::clone(class.as_ref().expect("an operator has a basic prefab"))
    }
    /// The share of its price that an operator which [`Self::combat`] accepts gives back.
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

    /// What it plays, how it can be hit, and whether it starts facing left.
    fn stand(&self, log: &Log, key: &str) -> Checked<(Clips, Body, bool)> {
        let f = &self.fighters[key];
        let there = f.graphic.is_some() || f.animations.still();
        let graphic = there.then(|| f.graphic.clone()).ok_or_else(|| {
            let rule = Abilities("require this node, or FaceSwitcher in the skin");
            self.reject(log, key, "Graphic", rule)
        });
        let mounts = f.animations.fixed;
        let hit = mounts[usize::from(MountKind::HIT.0)].ok_or_else(|| {
            let rule = Projectiles("require one constant hit mount point in the bake record");
            self.bake_error(log, key, "mountPoints", rule)
        });
        let graphic = graphic?;
        let facing = f.facing.as_ref().expect("read with the graphic");
        let facing = facing.as_ref();
        let facing = facing.map_err(|broken| self.broken(log, key, "", broken))?;
        let clips = graphic
            .as_ref()
            .map_or_else(Clips::default, |graphic| f.animations.runtime(graphic));
        let elsewhere = f.animations.elsewhere.iter().cloned();
        let elsewhere = elsewhere.filter_map(|(kind, frame)| Some((kind, frame?)));
        let body = Body {
            radius: f.radius,
            graphic,
            elsewhere: elsewhere.collect(),
            half_turn: facing.half_turn,
            mounts,
        };
        hit?;
        Ok((clips, body, facing.left))
    }

    fn check_clips(
        &self,
        log: &Log,
        key: &str,
        h: &Hierarchy<'_>,
        modes: &[UnitMode],
    ) -> Checked<()> {
        let fighter = &self.fighters[key];
        let clips = &fighter.animations;
        if modes
            .last()
            .is_some_and(|mode| mode.attack.is_some() || mode.combat.is_some())
        {
            if let Some(missing) = self.missing_skeletons(log, key) {
                return Err(missing);
            }
        }
        self.judge(log, key, "", |f| {
            let mut used = BTreeSet::new();
            used.extend(fighter.actives.iter().flat_map(|a|a.animations.iter().cloned()));
            for (i, mode) in modes.iter().enumerate() {
                let current = i + 1 == modes.len();
                let own = &h.components[&h.ids[&mode.path_id]].data;
                let Some(hook) = Hook::read(f, h, own) else { continue };
                let play = |key: &str| hook.0.iter().filter(|h|h.when.is_none()).flat_map(|h|&h.pairs).find(|p| p[0] == key).map_or_else(|| key.to_owned(), |p| p[1].clone());
                let mut animated = false;
                for (slot, a) in [("_combat", &mode.combat), ("_attack", &mode.attack)] {
                    let Some(a) = a else { continue };
                    let c = &h.components[&h.ids[&a.path_id]];
                    let no_pre = h.components.values().find(|p| p.owner == c.owner && short(p.name) == "NoPreOneshotAnimation");
                    let mut keys = Vec::new();
                    let own = &f.below(&format!("{slot}."));
                    let (data, starts, ends): (_, &[_], &[_]) = match no_pre {
                        Some(p) => (&p.data, &["_animWithPre", "_animNoPre"], &["_endAnim"]),
                        None => (&c.data, &["_animKey", "_downAnimKey", "_upAnimKey"], &["_endAnimKey", "_downEndAnimKey", "_upEndAnimKey"]),
                    };
                    for &field in starts {
                        let Some(name) = data.value(field).and_then(Value::as_str) else { continue };
                        if name.is_empty() {
                            if current && no_pre.is_some() { own.reject(field, Abilities("require an animation key")); }
                        } else { keys.push(play(name)); }
                    }
                    for &field in ends {
                        if let Some(name) = data.value(field).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            let name = play(name);
                            if current { clips.check_end(own, field, &name); }
                            used.insert(name);
                        }
                    }
                    animated |= !keys.is_empty();
                    if current {
                        let waits = c.data.is("_waitForAttackEvent", 1);
                        for name in &keys {
                            if waits { clips.check(f, name); }
                            if waits || c.data.is("_timeMode", 1) {
                                let clip = clips.plays(name).map(|p| p.0);
                                f.check(clip.and_then(|clip| clip.duration).is_some(), &format!("{name}.duration"), Data("require this clip in the skeleton"));
                                for kind in shot_mounts(&c.data) {
                                    f.check(clip.is_some_and(|clip| clips.places(clip, kind)), &format!("{name}.mountPoints"), Data("require the mount point of its projectile per face in the bake record"));
                                }
                            }
                        }
                    }
                    used.extend(keys);
                }
                let states = animation::STATES.map(play);
                if current {
                    if animated {
                        clips.check_replacements(f, fighter.class.is_some(), |name| states[animation::STATES.iter().position(|&s| s == name).unwrap()].as_str());
                    } else { clips.check_idle(f, &play("Idle")); }
                }
                used.extend(states);
            }
            clips.check_mixes(f, used.iter().map(String::as_str));
            Ok(())
        })
    }

    /// Stage admission checks components; an assembly additionally needs their playback resources.
    pub(in crate::stage) fn check_combat(
        &self,
        log: &Log,
        key: &str,
        mode: usize,
        resources: bool,
    ) -> Checked<()> {
        let graph = self.graph(log, key)?;
        self.check_unit(log, key)?;
        let def = &graph.modes[mode];
        let text = self
            .enemy_record(key)
            .or_else(|| self.asset_record(AssetKind::Character, key))
            .unwrap();
        self.with_hierarchy(log, text, |h| {
            let mut searches = Searches::default();
            let mut parts = Components::default();
            let clips = if resources {
                let (clips, ..) = self.stand(log, key)?;
                self.check_clips(log, key, h, &graph.modes[..=mode])?;
                Some(clips)
            } else {
                None
            };
            let board = Blackboard::default();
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
                clips: clips.as_ref(),
            };
            self.judge(log, key, &format!("_modes[{mode}]."), |f| {
                read_mode(
                    f,
                    &mut parts,
                    &mut src,
                    def,
                    RangeOptions {
                        id: None,
                        radius: -1.,
                    },
                )
                .map(|_| ())
            })
        })
    }

    pub(in crate::stage) fn check_mode(
        &self,
        key: &str,
        mode: usize,
        character: bool,
    ) -> std::result::Result<(), LoadError> {
        Log::load(|log| {
            if character {
                self.check_operator(log, key)?;
            } else {
                self.enemy(log, key)?;
            }
            self.check_combat(log, key, mode, true)
        })
    }

    pub(super) fn with_hierarchy<T>(
        &self,
        log: &Log,
        text: &str,
        read: impl FnOnce(&Hierarchy<'_>) -> Checked<T>,
    ) -> Checked<T> {
        // Reuse the digest-checked record, never reopen the file during assembly.
        let value = serde_json::from_str(text).expect("validated prefab JSON");
        let seen = Seen::default();
        let h =
            hierarchy(&self.manifest, &value, &self.schema, &seen).map_err(|e| log.report(e))?;
        read(&h)
    }

    pub(in crate::stage) fn combat(
        &self,
        log: &Log,
        key: &str,
        character: bool,
        options: impl Fn(usize) -> (Arc<Blackboard>, RangeOptions),
        mut templates: Option<&mut Templates<'_>>,
        beside: Vec<Beside>,
    ) -> Checked<Combat> {
        let graph = self.graph(log, key)?;
        if character {
            self.check_operator(log, key)?;
        }
        self.check_unit(log, key)?;
        let (clips, body, left) = self.stand(log, key)?;
        let text = if character {
            self.asset_record(AssetKind::Character, key)
        } else {
            self.enemy_record(key)
        };
        self.with_hierarchy(log, text.expect("resolved unit"), |h| {
            let mut searches = Searches::default();
            let mut parts = Components::default();
            let mut modes = Vec::new();
            for (i, def) in graph.modes.iter().enumerate() {
                let (board, range) = options(i);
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
                        templates: templates.as_deref_mut(),
                        clips: Some(&clips),
                    };
                    self.check_clips(log, key, h, &graph.modes[..=i])?;
                    self.judge(log, key, &format!("_modes[{i}]."), |f| {
                        read_mode(f, &mut parts, &mut src, def, range.clone())
                    })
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
                        data: Assignment {
                            family: Family::General,
                            signal: None,
                            board,
                            range,
                        },
                    })
                };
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
            Ok(Combat {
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
                body,
                left,
                clears_shots: self.fighters[key].clears_shots,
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
        let text = &self.dynamics[key];
        let data = Assignment {
            family: Family::General,
            signal: None,
            board: Arc::new(board.clone()),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        };
        let mut parts = Components::default();
        let root = self.with_hierarchy(user.log, text, |h| {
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
            };
            Faults::read(|f| parts.read(f, &mut src, root))
                .map_err(|broken| user.log.broken(user.file, user.path, &broken))
        })?;
        Ok(crate::entity::card::DynamicAbility {
            name: key.into(),
            graph: parts.specs.into(),
            root,
            data,
            at_root,
        })
    }
    pub(in crate::stage) fn add_ability(
        &self,
        user: User<'_>,
        key: &str,
        path: Option<i64>,
        data: Assignment,
        combat: &mut Combat,
        templates: &mut Templates<'_>,
    ) -> Checked<ComponentKey> {
        let text = self
            .asset_record(AssetKind::Character, key)
            .or_else(|| self.asset_record(AssetKind::Skill, key))
            .or_else(|| self.module_records.get(key).map(String::as_str))
            .ok_or_else(|| {
                user.log
                    .refuse(user.file, user.path, Data("require an ability prefab"))
            })?;
        let part = self.with_hierarchy(user.log, text, |h| {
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

    fn missing_bake(&self, log: &Log, key: &str) -> Option<Reported> {
        if let Some(skin) = &self.fighters[key].trap_skin {
            if self.asset_record(AssetKind::Skin, skin).is_none() {
                return Some(self.reject(log, key, skin, Data("require this trap skin")));
            }
        }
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
        let missing = skeletons.filter(|s| !s.loaded);
        missing.fold(None, |_, s| Some(self.reject(log, key, &s.path, rule)))
    }

    /// Reports every animation resource the unit refers to that has no record.
    pub(in crate::stage) fn missing_animation(&self, log: &Log, key: &str) {
        self.missing_skeletons(log, key);
        self.missing_bake(log, key);
    }

    fn played(&self, log: &Log, key: &str, animation: &str) -> Checked<&ClipData> {
        let plays = self.fighters[key].animations.plays(animation);
        let plays = plays.filter(|&(_, plain)| plain);
        let rule = Abilities("require one _animations row without loop at speed 1");
        let missing = || self.reject(log, key, animation, rule);
        plays.map(|(clip, _)| clip).ok_or_else(missing)
    }

    /// How long the clip of an enemy with a switch for that end runs, by which it then stays an object: Die
    /// with `_useSpecificDeadAnim` and ReachExit with `_useSpecificReachExitAnim`. `None` without the
    /// animation, which leaves the delay alone (2B93024, 2B93E48).
    pub(in crate::stage) fn end_time(
        &self,
        log: &Log,
        key: &str,
        animation: &str,
    ) -> Checked<Option<f32>> {
        if !self.fighters[key].animations.has(animation) {
            return Ok(None);
        }
        let clip = self.played(log, key, animation)?;
        self.duration(log, key, animation, clip).map(Some)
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
}
