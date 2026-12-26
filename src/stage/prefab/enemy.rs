//! What the prefab of an enemy says of it beside its modes, talents and skills.
use super::common::short;
use super::*;
use crate::engine::RangeData;
use crate::entity::{BodySpec, Solid};
use crate::parts::controller::{MOVE_CONTROLLERS, MoveControllerClass};
use crate::parts::enemy::skill::ENEMY_SKILL_BEHAVIOURS;

#[derive(Clone)]
pub(crate) struct EnemyPrefab {
    pub class: Arc<dyn UnitClass>,
    pub side: BattleSide,
    pub volume: i32,
    pub controller: Arc<dyn MoveControllerClass>,
    /// Where its animator is from its root, which is where it stands.
    pub foot: (f32, f32),
    pub body: BodySpec,
    /// `_delayToBorn` and `_onlyDelayToBornOnTileStart`.
    pub delay: f32,
    pub only_on_start: bool,
    /// The abilities that the fields [`UnitClass::refers`] of its class name.
    pub refers: Vec<Option<i64>>,
    /// `_idleWhenBorn`: it plays that before its first step.
    pub idle_born: bool,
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

/// What is there for the eye and the ear. Nothing in a battle asks for it.
const SHOWN: &[&str] = &[
    "CharacterAudioHooker",
    "EffectWhenPlayAnimation",
    "EmptyAnimator",
    "FaceSwitcher",
    "MeshAnimator",
    "ReadyEnemySkillEffect",
    "ShadowController",
    "SimpleUnitAnimatorHooker",
    "SingleSpineAnimator",
    "SpineEffectEmitter",
    "SpineMixExtraLayer",
    "SpineSkinAudioHooker",
];

/// SideType (cs 1022279).
const SIDES: &[(&str, i32)] = &[("ALLY", 1), ("ENEMY", 2), ("NEUTRAL", 4)];
const ONE: u32 = 0x3f80_0000;

fn identity(n: &Node<'_>) -> bool {
    let [x, y, z, w] = n.rotation;
    [x, y, z].map(f32::from_bits) == [0.; 3] && w == ONE && n.scale == [ONE; 3]
}

fn own<'h, 'a>(h: &'h Hierarchy<'a>, node: usize) -> impl Iterator<Item = &'h Component<'a>> {
    h.components.values().filter(move |c| c.owner == node)
}

/// The y of the offset and of the size of each capsule that enemies have, all of them 0.2 wide, then those of
/// the centres of its caps and of the centre of mass it gives its body: CapsuleCollider2D.Create,
/// b2CapsuleShape::ComputeMass and b2Body::ResetMassData (libunity 57A598, 58A340, 58C800) at the density 1
/// of a body without automatic mass (56EB10).
const CAPSULES: [[u32; 5]; 3] = [
    [0xbdccccd0, 0x3eccccce, 0xbe4cccd0, 0xb2000000, 0xbdccccd0],
    [0xbdce6450, 0x3ecd988e, 0xbe4e6450, 0xb2000000, 0xbdce6450],
    [0xbdcccccd, 0x3ecccccd, 0xbe4cccce, 0, 0xbdccccce],
];
const WIDTH: u32 = 0x3e4c_cccd;

pub(super) fn is_solid(c: &Component<'_>) -> bool {
    matches!(
        c.kind,
        Kind::CapsuleCollider2D { trigger: false, .. }
            | Kind::CircleCollider2D { trigger: false, .. }
            | Kind::BoxCollider2D { trigger: false, .. }
    )
}

/// Enemy._InitPhysics 2B8CA10-44: the first collider of the body that is no trigger, of whatever shape.
fn solid(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Option<Solid>> {
    let body = |n: usize| own(h, n).any(|c| matches!(c.kind, Kind::Rigidbody2D(_)));
    // Another body has the colliders below it.
    let ours = |c: &&Component<'_>| {
        let mut above = h.chain(c.owner);
        above.find(|&n| body(n)) == Some(0)
    };
    let mut solids = h.components.values().filter(|c| is_solid(c)).filter(ours);
    let Some(c) = solids.next() else {
        return Ok(None);
    };
    let below = &f.below(&format!("{} {}.", h.nodes[c.owner].name, short(c.name)));
    let placed = h.chain(c.owner).take_while(|&n| n != 0).all(|n| {
        let node = &h.nodes[n];
        node.active && identity(node) && node.position.map(f32::from_bits) == [0.; 3]
    });
    let rule = Enemies("require a collider at the root of its body");
    below.check(placed, "m_GameObject", rule);
    let layer = h.nodes[c.owner].layer;
    let material = common::material(below, &c.data)?;
    let known = match c.kind {
        Kind::CapsuleCollider2D {
            offset: [x, y],
            size: [WIDTH, height],
            direction: 0,
            ..
        } if f32::from_bits(x) == 0. => {
            let known = CAPSULES.iter().find(|c| c[..2] == [y, height]);
            known.map(|known| {
                let [offset, _, low, high, centre] = known.map(f32::from_bits);
                Solid {
                    offset: (0., offset),
                    ends: [(0., low), (0., high)],
                    round: false,
                    radius: 0.1,
                    centre: (0., centre),
                    material,
                    layer,
                }
            })
        }
        // One as wide as it is high has no straight side.
        Kind::CapsuleCollider2D {
            offset,
            size: [width, height],
            ..
        } if width == height => Some(Solid::circle(
            offset.map(f32::from_bits).into(),
            f32::from_bits(width) / 2.,
            material,
            layer,
        )),
        Kind::CircleCollider2D { offset, radius, .. } => Some(Solid::circle(
            offset.map(f32::from_bits).into(),
            f32::from_bits(radius),
            material,
            layer,
        )),
        _ => None,
    };
    let rule = Enemies("require a circle or a known upright capsule");
    known.map(Some).ok_or_else(|| below.reject("m_Size", rule))
}

/// What moves it when a force acts on it, which is nothing unless its body is dynamic.
fn body(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<BodySpec> {
    const DYNAMIC: i32 = 0;
    let found = own(h, 0).find_map(|c| match &c.kind {
        Kind::Rigidbody2D(body) => Some(body),
        _ => None,
    });
    let missing = || f.reject("Rigidbody2D", Data("require a body"));
    let body = found.ok_or_else(missing)?;
    let own = &f.below("Rigidbody2D.");
    let dynamic = body.kind == DYNAMIC && body.simulated;
    if dynamic {
        // b2Island::Solve (libunity 58DDCC) applies the gravity, constraint 4 freezes the rotation, and an
        // interpolated body does not take every stored position (SyncTransforms 560FA8-1014).
        for (passes, column) in [
            (!body.auto_mass, "m_UseAutoMass"),
            (body.gravity == 0, "m_GravityScale"),
            (body.interpolate == 0, "m_Interpolate"),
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
        dynamic,
        mass,
        drag,
        solid,
    })
}

/// Where the animator is, below nodes that do not turn or scale it. The graphic that the mount points hang on
/// is this same object, with FaceSwitcher and Spine below.
fn foot(f: &Faults<'_>, h: &Hierarchy<'_>, unit: &Component<'_>) -> Checked<(f32, f32)> {
    let shape = || f.reject("_animator", Enemies("no reader of this animator"));
    let animator = unit.data.get("_animator").and_then(|a| a.target(&h.ids));
    let animator = animator.ok().flatten().and_then(|a| h.components.get(&a));
    let animator = animator.ok_or_else(shape)?;
    if animator::is_still(animator) {
        let [x, y, _] = h.nodes[animator.owner].position.map(f32::from_bits);
        let below = h.nodes[animator.owner].parent == Some(0);
        let rule = Enemies("require it right below the root");
        return below
            .then_some((x, y))
            .ok_or_else(|| f.reject("_animator", rule));
    }
    let Kind::SingleSpineAnimator { skeleton } = animator.kind else {
        return Err(shape());
    };
    let chain = || {
        let spine = h.components.get(&skeleton?)?.owner;
        let face = h.nodes[spine].parent?;
        let graphic = h.nodes[face].parent?;
        let chain = [graphic, face, spine].map(|i| &h.nodes[i]);
        let named = chain.map(|n| n.name) == ["Graphic", "FaceSwitcher", "Spine"];
        let plain = |n: &&Node<'_>| n.position.map(f32::from_bits) == [0.; 3] && identity(n);
        let whole = named && chain[0].parent == Some(0) && chain[1..].iter().all(plain);
        (whole && animator.owner == graphic).then_some(chain[0])
    };
    let rule =
        "require it at a Graphic below the root, with FaceSwitcher and Spine in one place below";
    let holder = chain().ok_or_else(|| f.reject("_animator", Enemies(rule)))?;
    let [x, y, _] = holder.position.map(f32::from_bits);
    Ok((x, y))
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
        Ok(match kind {
            1 => BlockCondition::AnyPair(pairs),
            2 => BlockCondition::SamePairs(pairs),
            3 => BlockCondition::Tag(tags),
            _ => BlockCondition::None,
        })
    };
    read().map_err(|_| f.reject(name, Data("require a SpecialBlockCondition")))
}

pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<EnemyPrefab> {
    let unit = own(h, 0).find(|c| c.data.declares("_modes"));
    let unit = unit.expect("the graph has found it");
    let Kind::Enemy(own) = &unit.kind else {
        let rule = Enemies("no registered class of enemies");
        return Err(f.reject(unit.name, rule));
    };
    let class = own.class.as_ref().map_err(|broken| f.reject_all(broken))?;
    let node = &h.nodes[0];
    f.check(node.active, "m_IsActive", Enemies("require an active root"));
    f.check(
        identity(node),
        "m_LocalRotation",
        Enemies("require a root that is neither turned nor scaled"),
    );
    // What a run does with the others depends on who refers to them.
    for c in h.components.values().filter(|c| c.mono) {
        let name = short(c.name);
        let referred = is_part(c) || c.owner == 0;
        let known = referred || SHOWN.contains(&name) || c.name.starts_with("Spine.Unity.");
        f.check(known, c.name, Enemies("no reader of this component"));
    }
    let controller = self::own(h, 0).find(|c| c.name.ends_with("MoveController"));
    let controller =
        controller.ok_or_else(|| f.reject("MoveController", Data("require a move controller")));
    let controller = controller.and_then(|c| {
        let class = short(c.name);
        let read = crate::parts::find(MOVE_CONTROLLERS, class);
        let read = read.ok_or_else(|| f.reject(class, Enemies("no registered controller")))?;
        let below = &f.below(&format!("{class}."));
        let read = read(&mut Raw(below, &c.data));
        c.data.close(below);
        read
    });
    let (foot, body) = (foot(f, h, unit), body(f, h));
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
    Ok(EnemyPrefab {
        class: Arc::clone(class),
        side: own.side,
        volume: own.block,
        controller: controller?,
        foot: foot?,
        body: body?,
        delay: real("_delayToBorn")?,
        only_on_start: truth("_onlyDelayToBornOnTileStart")?,
        idle_born: truth("_idleWhenBorn")?,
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
        || modes::is_range(c.name)
        || c.name.starts_with("Torappu.Battle.Abilities.")
        || ["Trigger", "Validator", "UnitMode"]
            .iter()
            .any(|kind| name.ends_with(kind))
        // One that no table has is refused by whoever needs it.
        || c.data.declares("_overwriteTalentKey")
        || name.starts_with("EnemySkill")
        || crate::parts::find(ENEMY_SKILL_BEHAVIOURS, name).is_some()
}
