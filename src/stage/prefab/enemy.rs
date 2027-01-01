//! What the prefab of an enemy says of it beside its modes, talents and skills.
use super::common::short;
use super::*;
use crate::engine::RangeData;
use crate::entity::{BodySpec, Pose, Solid};
use crate::math::Vec2;
use crate::parts::controller::MoveControllerClass;
use crate::parts::{ENEMY_SKILL_BEHAVIOURS, ENEMY_SKILLS, MOVE_CONTROLLERS, find};

#[derive(Clone)]
pub(crate) struct EnemyPrefab {
    pub name: &'static str,
    pub class: Arc<dyn UnitClass>,
    pub side: BattleSide,
    pub volume: i32,
    pub controller: Arc<dyn MoveControllerClass>,
    /// Where its animator is from its root.
    pub holder: (f32, f32),
    /// Foot of each skeleton for the two facings. Other animators use GetMountPoint at OnStart.
    pub soles: Vec<[Vec2; 2]>,
    pub body: BodySpec,
    /// `_delayToBorn` and `_onlyDelayToBornOnTileStart`.
    pub delay: f32,
    pub only_on_start: bool,
    /// The abilities that the fields [`UnitClass::refers`] of its class name.
    pub refers: Vec<Option<i64>>,
    /// `_idleWhenBorn`: it plays that before its first step.
    pub idle_born: bool,
    pub keep_move_scale: bool,
    pub scale_by_speed: bool,
    pub move_scale: [f32; 2],
    /// `_canNotExit`.
    pub cannot_exit: bool,
    /// `_alwaysCheckCurrentPoint`.
    pub always_check: bool,
    /// `_useSpecificDeadAnim` and `_useSpecificReachExitAnim`: see [`PrefabData::end_time`].
    pub specific_dead: bool,
    pub specific_exit: bool,
    /// Whether its body only turns left and right with its graphic (`_bodyDirectionPolicy`).
    pub sideways: bool,
    /// `_isFixedRotation`.
    pub fixed: bool,
    /// `_dontSetEnemyFaceByCursorWhenBorn` and `_useMoveDirAsFaceDir`.
    pub born_facing: bool,
    pub faces_motion: bool,
    /// `_allowFalldownWhenReborn`.
    pub falls_reborn: bool,
    /// `_height`, and how much of the height of its tile a flier takes on (`_spineLikeHeightUpdateRatio`)
    /// with `_useSpineLikeHeightUpdate`.
    pub height: f32,
    pub spine: Option<f32>,
    /// `_groundBoundHeightZOffset`: how high above the ground a flier is that is bound to it (2BAFC20).
    pub bound_offset: f32,
    /// `_locateRange`: on which tiles it stands beside its own.
    pub locate: Option<RangeData>,
    pub block: BlockCondition,
    /// `_specificBlockMask`: the sides that it blocks itself, by the bits of [`BattleSide`].
    pub blocks: u8,
}

/// SpecialBlockCondition (2BA128C), what else a blocker needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum BlockCondition {
    #[default]
    None,
    /// Each pair is the buff of the enemy and that of its blocker. Both have those that one of them names. Without
    /// a pair everybody can.
    AnyPair(Vec<[String; 2]>),
    /// Both have each buff or neither has it.
    SamePairs(Vec<[String; 2]>),
    /// The blocker has one of these tags.
    Tag(Vec<String>),
}

impl BlockCondition {
    pub(crate) fn new(kind: i32, pairs: Vec<[String; 2]>, tags: Vec<String>) -> Self {
        match kind {
            1 => Self::AnyPair(pairs),
            2 => Self::SamePairs(pairs),
            3 => Self::Tag(tags),
            _ => Self::None,
        }
    }
}

/// What is there for the eye and the ear. Nothing in a battle asks for it.
const SHOWN: &[&str] = &[
    // 26A030C / 26A31F0: reads buff alpha for a separate Spine track only.
    "BuffBlackboardExtraLayer",
    "CharacterAudioHooker",
    "ConstMuzzle", // 2A75F9C: moves itself below the direction of a Character (2A760A8), never of an enemy.
    "EffectImportData", // 265DE34–9C: import, resource and sorting layer only.
    "EffectWhenPlayAnimation",
    "EmptyAnimator",
    "FaceSwitcher",
    "FixedMountPoint", // 27CC064: constructor only; no runtime binding to the animation.
    "MeshAnimator",
    "ReadyEnemySkillEffect",
    "ShadowController",
    "SimpleUnitAnimatorHooker",
    "SingleSpineAnimator",
    "MultiSpineAnimator",
    "SpineEffectEmitter",
    "SpineMixExtraLayer", // 26A2D04 / 26A30E8
    "SpineSkinAudioHooker",
];

/// SideType (cs 1022279).
const SIDES: &[(&str, i32)] = &[("ALLY", 1), ("ENEMY", 2), ("NEUTRAL", 4)];

fn own<'h, 'a>(h: &'h Hierarchy<'a>, node: usize) -> impl Iterator<Item = &'h Component<'a>> {
    h.components.values().filter(move |c| c.owner == node)
}

const SOLID: &[i32] = &[9, 19, 28, 30];

pub(super) fn is_solid(c: &Component<'_>) -> bool {
    matches!(
        c.kind,
        Kind::CapsuleCollider2D { trigger: false, .. }
            | Kind::CircleCollider2D { trigger: false, .. }
            | Kind::BoxCollider2D { trigger: false, .. }
    )
}

/// Enemy._InitPhysics 2B8CA10-44: the first collider of the body that is no trigger, of whatever shape. The body has
/// none of an object that is off (GetAttachedColliders).
pub(super) fn solid_collider<'h, 'a>(h: &'h Hierarchy<'a>) -> Option<&'h Component<'a>> {
    let body = |n: usize| own(h, n).any(|c| matches!(c.kind, Kind::Rigidbody2D(_)));
    // Another body has the colliders below it.
    let ours = |c: &&Component<'_>| {
        let mut above = h.chain(c.owner);
        let mut below = h.chain(c.owner).take_while(|&n| n != 0);
        above.find(|&n| body(n)) == Some(0) && below.all(|n| h.nodes[n].active)
    };
    h.components.values().filter(|c| is_solid(c)).find(ours)
}

fn solid(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Option<Solid>> {
    let Some(c) = solid_collider(h) else {
        return Ok(None);
    };
    let below = &f.below(&format!("{} {}.", h.nodes[c.owner].name, short(c.name)));
    let (frame, _) = h.frame(c.owner, 0, |_| None);
    let (frame, layer) = (&frame, h.nodes[c.owner].layer);
    let rule = Enemies("require a supported solid layer");
    below.check(SOLID.contains(&layer), "m_Layer", rule);
    let material = common::material(below, &c.data)?;
    let real = |v: [u32; 2]| v.map(f32::from_bits).into();
    match c.kind {
        Kind::CapsuleCollider2D {
            offset,
            size,
            direction,
            ..
        } => {
            // CapsuleDirection2D: Vertical and Horizontal.
            let (offset, size, long) = (real(offset), real(size), direction != 0);
            Ok(Solid::capsule(frame, offset, size, long, material, layer))
        }
        Kind::CircleCollider2D { offset, radius, .. } => {
            let (offset, radius) = (real(offset), f32::from_bits(radius));
            Ok(Some(Solid::circle(frame, offset, radius, material, layer)))
        }
        _ => Err(below.reject("m_Size", Enemies("require a circle or a capsule"))),
    }
}

/// What moves it when a force acts on it, which is nothing unless its body is dynamic.
fn body(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<BodySpec> {
    const DYNAMIC: i32 = 0;
    const KINEMATIC: i32 = 1;
    let found = own(h, 0).find_map(|c| match &c.kind {
        Kind::Rigidbody2D(body) => Some(body),
        _ => None,
    });
    let missing = || f.reject("Rigidbody2D", Data("require a body"));
    let body = found.ok_or_else(missing)?;
    let own = &f.below("Rigidbody2D.");
    if body.simulated {
        own.check(
            matches!(body.kind, DYNAMIC | KINEMATIC),
            "m_BodyType",
            Enemies("require a dynamic or kinematic enemy root"),
        );
        own.check(
            body.interpolate == 0,
            "m_Interpolate",
            Enemies("interpolated bodies do not sync every stored position"),
        );
    }
    let dynamic = body.kind == DYNAMIC && body.simulated;
    if dynamic {
        // b2Island::Solve (libunity 58DDCC) applies gravity; constraint 4 freezes rotation.
        for (passes, column) in [
            (!body.auto_mass, "m_UseAutoMass"),
            (body.gravity == 0, "m_GravityScale"),
            (body.constraints == 4, "m_Constraints"),
        ] {
            let rule = Enemies("require a body that only forces along the ground move");
            own.check(passes, column, rule);
        }
    }
    let (mass, drag) = (f32::from_bits(body.mass), f32::from_bits(body.drag));
    let rule = Data("require a positive mass");
    own.check(mass > 0. && mass.is_finite(), "m_Mass", rule);
    let solid = solid(f, h)?;
    Ok(BodySpec {
        simulated: body.simulated,
        dynamic,
        mass,
        drag,
        continuous: body.continuous,
        solid,
    })
}

/// Where its animator is from its root, and where its foot is from there: that of the skeleton while its graphic looks
/// right, and left, or the foot of an animator without one as far as the prefab tells.
fn stand(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<(Vec2, Vec<[Vec2; 2]>)> {
    let shape = || f.reject("_animator", Enemies("no reader of this animator"));
    let animator = super::combat::own_animator(h).ok_or_else(shape)?;
    let [x, y, _] = animator::holder(f, h, animator.owner)?;
    if animator::is_still(animator) {
        return Ok(((x, y), vec![]));
    }
    let count = match short(animator.name) {
        "SingleSpineAnimator" => 1,
        "MultiSpineAnimator" => {
            // What the others play is read with each of them.
            let faces = animator.data.get("_faces").map_err(|_| shape())?;
            let rows = faces.elements().map_err(|_| shape())?;
            let others = rows.skip(1);
            1 + others
                .map(|row| row.ignore(Unused::Battle, &["animations"]))
                .count()
        }
        _ => return Err(shape()),
    };
    let own = &f.below(&format!("{}.", short(animator.name)));
    let foot = |face| {
        let graphic = animator::spine(own, h, animator, ([0.; 3], [0., 1.]), face)?.graphic;
        Ok([false, true].map(|left| {
            let pose = Pose {
                holder: None,
                left,
                back: false,
                turn: None,
            };
            let [u, v, _] = graphic.point([0.; 3], pose);
            (u, v)
        }))
    };
    let soles = (0..count).map(foot).collect::<Checked<_>>()?;
    Ok(((x, y), soles))
}

fn block(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<BlockCondition> {
    let name = "_specialBlockCondition";
    let read = || -> Result<_> {
        let own = d.get(name)?;
        let kind = own.get("_type")?.typed("int")?.int()?;
        let pairs = own.get("_buffKeyPairs")?;
        let key = |pair: &Slot<'_, '_>, name| -> Result<String> {
            Ok(pair.get(name)?.typed("string")?.string()?.to_owned())
        };
        let pairs = pairs.elements()?;
        let pairs: Vec<_> = pairs
            .map(|p| Ok([key(&p, "blockeeBuffKey")?, key(&p, "blockerBuffKey")?]))
            .collect::<Result<_>>()?;
        let tags = own.get("_filterTags")?;
        let tags = tags.elements()?.map(|t| Ok(t.field.string()?.to_owned()));
        let tags = tags.collect::<Result<_>>()?;
        Ok(BlockCondition::new(kind, pairs, tags))
    };
    read().map_err(|_| f.reject(name, Data("require a SpecialBlockCondition")))
}

// A base MonoBehaviour without a MonoScript or any serialized script fields.
fn null_script(name: &str, data: &serde_json::Value) -> bool {
    name == "md4:00000000000000000000000000000000"
        && data.as_array().is_some_and(|fields| {
            fields.len() == 4 && fields[2] == serde_json::json!([0, 0]) && fields[3] == ""
        })
}

#[test]
fn missing_script_requires_an_empty_component_and_null_pointer() {
    let name = "md4:00000000000000000000000000000000";
    assert!(null_script(
        name,
        &serde_json::json!([[0, 42], 1, [0, 0], ""])
    ));
    assert!(!null_script(
        name,
        &serde_json::json!([[0, 42], 1, [1, 0], ""])
    ));
    assert!(!null_script(
        name,
        &serde_json::json!([[0, 42], 1, [0, 0], "", 1])
    ));
}

pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<EnemyPrefab> {
    let unit = own(h, 0).find(|c| c.data.declares("_modes"));
    let unit = unit.expect("the graph has found it");
    let Kind::Enemy(own) = &unit.kind else {
        let rule = Enemies("no registered class of enemies");
        return Err(f.reject(unit.name, rule));
    };
    let class = own.class.as_ref().map_err(|broken| f.reject_all(broken))?;
    // 49FC6AC / 29FC974 replace the enemy root's rotation and scale before _InitPhysics.
    let controller = self::own(h, 0).find(|c| c.name.ends_with("MoveController"));
    // What a run does with the others depends on who refers to them.
    for c in h.components.values().filter(|c| c.mono) {
        let name = short(c.name);
        let main = [Some(unit), controller].into_iter().flatten();
        let referred = is_part(c) || main.map(|own| own.id).any(|id| id == c.id);
        let known = referred
            || SHOWN.contains(&name)
            || c.name.starts_with("Spine.Unity.")
            || null_script(c.name, c.data.field.value);
        f.check(known, c.name, Enemies("no reader of this component"));
    }
    let controller =
        controller.ok_or_else(|| f.reject("MoveController", Data("require a move controller")));
    let controller = controller.and_then(|c| {
        let class = short(c.name);
        let read = find(MOVE_CONTROLLERS, class);
        let read = read.ok_or_else(|| f.reject(class, Enemies("no registered controller")))?;
        let below = &f.below(&format!("{class}."));
        let read = read(&mut Raw(below, &c.data));
        c.data.close(below);
        let read = read?;
        // 2BB61B0 and 269B530: each asks for the other.
        let marbles = short(unit.name) == "MarblesLikeEnemy";
        let rule = Enemies("require a MarblesLikeEnemy and its controller together");
        f.check(marbles == read.marbles().is_some(), class, rule);
        Ok(read)
    });
    let (stand, body) = (stand(f, h), body(f, h));
    let block = block(f, &unit.data);
    // No export has another. The mode that a blocker is asked for is its own with it (2B800C8).
    unit.data.flags(f, Enemies, &[("_ignoreBlockMode", 0)]);
    let real = |name| Raw(f, &unit.data).real(name);
    let truth = |name| Raw(f, &unit.data).truth(name);
    let (leans, ratio) = (
        truth("_useSpineLikeHeightUpdate")?,
        real("_spineLikeHeightUpdateRatio")?,
    );
    let locate = unit
        .data
        .get("_locateRange")
        .and_then(|own| own.target(&h.ids));
    let locate = locate.map_err(|_| f.reject("_locateRange", Data("require a range or null")))?;
    let locate = locate.and_then(|own| h.components.get(&own));
    let locate = locate.map(|own| search::range(&f.below("_locateRange "), h, own.owner));
    let refers = every(class.refers().iter().map(|&name| {
        let own = unit.data.get(name).and_then(|own| own.target(&h.ids));
        let own = own.map_err(|_| f.reject(name, Data("require an ability or null")))?;
        Ok(own.and_then(|own| h.components.get(&own)).map(|own| own.id))
    }));
    if let Some(name) = class.actions() {
        // `PrefabData::combat` reads its nodes, which need the templates of the battle.
        let there = unit.data.get(name).is_ok();
        f.check(there, name, Data("require an ActionArray"));
    }
    let (holder, soles) = stand?;
    Ok(EnemyPrefab {
        name: own.name,
        class: Arc::clone(class),
        side: own.side,
        volume: own.block,
        controller: controller?,
        holder,
        soles,
        body: body?,
        delay: real("_delayToBorn")?,
        only_on_start: truth("_onlyDelayToBornOnTileStart")?,
        idle_born: truth("_idleWhenBorn")?,
        keep_move_scale: truth("_keepMoveAnimScale")?,
        scale_by_speed: truth("_scaleMoveBySpeed")?,
        move_scale: unit
            .data
            .get("_scaleMoveAnimationRange")
            .and_then(|v| v.vector(["x", "y"]))
            .map_err(|_| {
                f.reject(
                    "_scaleMoveAnimationRange",
                    Data("require a pair of numbers"),
                )
            })?
            .map(f32::from_bits),
        cannot_exit: truth("_canNotExit")?,
        always_check: truth("_alwaysCheckCurrentPoint")?,
        specific_dead: truth("_useSpecificDeadAnim")?,
        specific_exit: truth("_useSpecificReachExitAnim")?,
        sideways: own.sideways,
        fixed: truth("_isFixedRotation")?,
        born_facing: !truth("_dontSetEnemyFaceByCursorWhenBorn")?,
        faces_motion: truth("_useMoveDirAsFaceDir")?,
        falls_reborn: truth("_allowFalldownWhenReborn")?,
        height: f32::from_bits(own.height),
        spine: leans.then_some(ratio),
        bound_offset: real("_groundBoundHeightZOffset")?,
        locate: locate.transpose()?.map(|(_, range)| range),
        block: block?,
        refers: refers?,
        blocks: Raw(f, &unit.data).mask("_specificBlockMask", SIDES)? as u8,
    })
}

/// A component that a mode, a talent, a skill or another part refers to, whose reader judges it.
fn is_part(c: &Component<'_>) -> bool {
    let name = short(c.name);
    modes::is_ability(c)
        || modes::is_selector(c.name)
        || find(crate::parts::TRIGGERS, name).is_some_and(|(_, read)| read.is_some())
        || modes::is_range(c.name)
        || c.name.starts_with("Torappu.Battle.Abilities.")
        || ["Trigger", "Validator", "UnitMode"]
            .iter()
            .any(|kind| name.ends_with(kind))
        // One that no table has is refused by whoever needs it.
        || c.data.declares("_overwriteTalentKey")
        || find(ENEMY_SKILLS, name).is_some()
        || find(ENEMY_SKILL_BEHAVIOURS, name).is_some()
}

#[cfg(test)]
mod tests;
