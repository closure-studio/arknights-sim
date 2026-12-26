use super::prefab::{Component, Enemy, Hierarchy, Judged, Kind, Node, Prefab, Rigidbody};
use crate::entity::{BattleSide, Capsule};
use crate::parts::unit::UNITS;
use crate::read::{Faults, Rule::Levels};
use std::collections::BTreeSet;
use std::sync::Arc;

// Signed zeros distinguish signatures, unlike the identity checks on transforms.
// steering, force, holder x/y, height, body type; shared fields are checked alongside.
const REPLAYED_SIGNATURES: [[u32; 6]; 4] = [
    [0x41000000, 0x41200000, 0, 0xbe4ccccd, 0, 0],
    [0x41000000, 0x41200000, 0, 0xbe4e6450, 0, 0],
    [0x41000000, 0x41200000, 0x3c23d70a, 0xbe4ccccd, 0, 0],
    [0x41a00000, 0x42c80000, 0, 0, 0x3f99999a, 1],
];
/// The y of the offset and of the size of each capsule, then those of the centres of its caps and of
/// the centre of mass it gives its body: CapsuleCollider2D.Create, b2CapsuleShape::ComputeMass and
/// b2Body::ResetMassData (libunity 57A598, 58A340, 58C800) at the density 1 of a body without
/// automatic mass (56EB10).
const CAPSULES: [[u32; 5]; 3] = [
    [0xbdccccd0, 0x3eccccce, 0xbe4cccd0, 0xb2000000, 0xbdccccd0],
    [0xbdce6450, 0x3ecd988e, 0xbe4e6450, 0xb2000000, 0xbdce6450],
    [0xbdcccccd, 0x3ecccccd, 0xbe4cccce, 0, 0xbdccccce],
];
const REPLAYED_CLASSES: [&str; 23] = [
    "CapsuleCollider2D",
    "CircleCollider2D",
    "MeshFilter",
    "MeshRenderer",
    "Rigidbody2D",
    "Spine.Unity.BoneFollower",
    "Spine.Unity.SkeletonAnimation",
    "SpriteRenderer",
    "Torappu.Battle.Abilities.EmptyAnimatedAbility",
    "Torappu.Battle.Abilities.MeleeAttack",
    "Torappu.Battle.Abilities.NoPreOneshotAnimation",
    "Torappu.Battle.Abilities.RangedAttack",
    "Torappu.Battle.Abilities.UberEffectEmitter",
    "Torappu.Battle.AdvancedSelector",
    "Torappu.Battle.CircleRange",
    "Torappu.Battle.Enemy",
    "Torappu.Battle.FaceSwitcher",
    "Torappu.Battle.MoveController",
    "Torappu.Battle.SelectorTrigger",
    "Torappu.Battle.ShadowController",
    "Torappu.Battle.SingleSpineAnimator",
    "Torappu.Battle.UnitMode",
    "Transform",
];

const WITNESSED_TILES: [&str; 9] = [
    "tile_road",
    "tile_floor",
    "tile_wall",
    "tile_forbidden",
    "tile_start",
    "tile_end",
    "tile_flystart",
    "tile_fence",
    "tile_empty",
];

/// Enemy admission rules in check order. A rejection names one by its 1-based id.
pub const ADMISSION_RULES: [&str; 21] = [
    "require a registered class of enemies and MoveController only",
    "require CircleCollider2D and Rigidbody2D only",
    "root must be active",
    "rotation must be (0,0,0,1)",
    "scale must be (1,1,1)",
    "birth delay must be +0",
    "onlyDelayToBornOnTileStart must be 0",
    "idleWhenBorn must be 0",
    "canNotExit must be 0",
    "useSpecificReachExitAnim must be 0",
    "alwaysCheckCurrentPoint must be 0",
    "useSpineLikeHeightUpdate must be 0",
    "require SingleSpineAnimator",
    "require Graphic/FaceSwitcher/Spine",
    "require Graphic",
    "require all positions zero and identity rotation and scale",
    "require a replayed constants signature",
    "require replayed component classes only",
    "initial battle side must be enemy",
    "require default block mask, ignoreBlockMode and block condition",
    "require a body that a push moves by its velocity alone, with one known capsule if it is dynamic",
];

pub(super) struct Rejection {
    pub column: String,
    pub rule: usize,
}

/// The rules that an enemy breaks, in check order.
#[derive(Default)]
struct Rejections(Vec<Rejection>);

impl Rejections {
    fn check(&mut self, passes: bool, column: &str, rule: usize) {
        if !passes {
            let column = column.into();
            self.0.push(Rejection { column, rule });
        }
    }

    /// Checks that it has a value.
    fn need<T>(&mut self, value: Option<T>, column: &str, rule: usize) -> Option<T> {
        self.check(value.is_some(), column, rule);
        value
    }
}

pub(super) fn tile(key: &str, h: &Hierarchy<'_>) -> Judged<()> {
    Faults::read(|f| {
        let mut others = h.components.values().filter(|c| c.name != "Transform");
        let base = others.next().filter(|c| {
            matches!(
                c.kind,
                Kind::Tile { key: k, height: 0, offset: 0, forced_collider: 0 } if k == key
            )
        });
        let base = base.filter(|_| h.nodes.len() == 1 && others.next().is_none());
        let base = base.ok_or_else(|| {
            let rule =
                "require a single base Tile with matching key, zero heights and no forced collider";
            f.reject("", Levels(rule))
        })?;
        let rule = Levels("require a tile key witnessed at runtime");
        f.check(WITNESSED_TILES.contains(&key), "", rule);
        base.close_tile(&f.below(" Tile."));
        Ok(())
    })
}

/// The only scripts on the root.
struct Scripts<'a> {
    unit: &'a Enemy,
    steering: u32,
    force: u32,
    width: u32,
}

/// The only other components there.
struct Physics<'a> {
    body: &'a Rigidbody,
    radius: u32,
    trigger: bool,
}

fn root<'a>(h: &'a Hierarchy<'_>) -> (Option<Scripts<'a>>, Option<Physics<'a>>) {
    let (mut scripts, mut native): (Vec<_>, Vec<_>) = h
        .components
        .values()
        .take_while(|c| c.owner == 0)
        .filter(|c| c.name != "Transform")
        .partition(|c| c.mono);
    scripts.sort_unstable_by_key(|c| c.name);
    let scripts = match scripts.as_slice() {
        // By name, one class of enemies comes before it and another after it.
        [a, b] => match (&a.kind, &b.kind) {
            (
                Kind::Enemy(unit),
                &Kind::MoveController {
                    steering,
                    force,
                    width,
                },
            )
            | (
                &Kind::MoveController {
                    steering,
                    force,
                    width,
                },
                Kind::Enemy(unit),
            ) => Some(Scripts {
                unit,
                steering,
                force,
                width,
            }),
            _ => None,
        },
        _ => None,
    };
    native.sort_unstable_by_key(|c| c.name);
    let physics = match native.as_slice() {
        [
            Component {
                kind:
                    Kind::CircleCollider2D {
                        radius, trigger, ..
                    },
                ..
            },
            Component {
                kind: Kind::Rigidbody2D(body),
                ..
            },
        ] => Some(Physics {
            body,
            radius: *radius,
            trigger: *trigger,
        }),
        _ => None,
    };
    (scripts, physics)
}

const ONE: u32 = 0x3f800000;
const DYNAMIC: i32 = 0;

fn rotation([x, y, z, w]: [u32; 4]) -> bool {
    [x, y, z].map(f32::from_bits) == [0.; 3] && w == ONE
}

fn birth(unit: &Enemy, found: &mut Rejections) {
    for (value, column, rule) in [
        (
            unit.only_delay_on_tile_start,
            "onlyDelayToBornOnTileStart",
            7,
        ),
        (unit.idle_when_born, "idleWhenBorn", 8),
        (unit.cannot_exit, "canNotExit", 9),
        (unit.specific_exit, "useSpecificReachExitAnim", 10),
        (unit.always_check, "alwaysCheckCurrentPoint", 11),
        (unit.spine_height, "useSpineLikeHeightUpdate", 12),
    ] {
        found.check(value == 0, column, rule);
    }
}

fn identity(n: &Node<'_>) -> bool {
    rotation(n.rotation) && n.scale == [ONE; 3]
}

fn exact(chain: &[&Node<'_>]) -> bool {
    let mut offset = [0.; 3];
    for n in chain.iter().rev() {
        if offset != [0.; 3] && !identity(n) {
            return false;
        }
        for (sum, bits) in offset.iter_mut().zip(n.position) {
            *sum += f32::from_bits(bits);
        }
    }
    true
}

/// The node that holds the graphic, below the root and above those of the face and of the spine.
fn mount<'a>(h: &'a Hierarchy<'a>, unit: &Enemy, found: &mut Rejections) -> Option<&'a Node<'a>> {
    let component = |id: Option<usize>| id.and_then(|i| h.components.get(&i));
    let animator = component(unit.animator).and_then(|c| match c.kind {
        Kind::SingleSpineAnimator { skeleton } => Some((c.owner, skeleton)),
        _ => None,
    });
    let (owner, skeleton) = found.need(animator, "animator", 13)?;
    let chain = || {
        let spine = component(skeleton)?.owner;
        let face = h.nodes[spine].parent?;
        let graphic = h.nodes[face].parent?;
        let chain = [graphic, face, spine].map(|i| &h.nodes[i]);
        let named = chain.map(|n| n.name) == ["Graphic", "FaceSwitcher", "Spine"];
        (chain[0].parent == Some(0) && named && exact(&chain)).then_some((graphic, chain))
    };
    let (graphic, [holder, below @ ..]) = found.need(chain(), "mount", 14)?;
    found.check(owner == graphic, "holder", 15);
    let mut below = below.iter();
    let plain = below.all(|n| n.position.map(f32::from_bits) == [0.; 3] && identity(n));
    found.check(plain, "belowHolder", 16);
    Some(holder)
}

/// The one solid collider of a dynamic body, a capsule of 0.2 by about 0.4 at the root
/// (Enemy._InitPhysics 2B8CA10-44 takes the first that is no trigger).
fn capsule(h: &Hierarchy<'_>) -> Option<Capsule> {
    let mut solids = h.components.values().filter(|c| {
        matches!(
            c.kind,
            Kind::CapsuleCollider2D { trigger: false, .. }
                | Kind::CircleCollider2D { trigger: false, .. }
        )
    });
    let (Some(solid), None) = (solids.next(), solids.next()) else {
        return None;
    };
    let Kind::CapsuleCollider2D {
        offset: [0, y],
        size: [0x3e4ccccd, height],
        direction: 0,
        ..
    } = solid.kind
    else {
        return None;
    };
    let body = |n: usize| {
        let mut own = h.components.values().filter(|c| c.owner == n);
        own.any(|c| matches!(c.kind, Kind::Rigidbody2D(_)))
    };
    let placed = h.chain(solid.owner).take_while(|&n| n != 0).all(|n| {
        let node = &h.nodes[n];
        let at_root = node.position.map(f32::from_bits) == [0.; 3] && identity(node);
        node.active && at_root && !body(n)
    });
    let known = CAPSULES.iter().find(|c| c[..2] == [y, height])?;
    let [offset, _, low, high, centre] = known.map(f32::from_bits);
    placed.then_some(Capsule {
        offset,
        ends: [low, high],
        centre,
    })
}

fn signature(r: &Scripts<'_>, p: &Physics<'_>, [x, y, _]: [u32; 3]) -> bool {
    let signature = [r.steering, r.force, x, y, r.unit.height, p.body.kind as u32];
    r.width == 0x3e4ccccd
        && r.unit.block == 1
        && p.body.mass == ONE
        && p.radius == 0x3dcccccd
        && p.trigger
        && REPLAYED_SIGNATURES.contains(&signature)
}

pub(super) fn enemy(h: &Hierarchy<'_>) -> Result<Prefab, Vec<Rejection>> {
    let mut found = Rejections::default();
    let (scripts, physics) = root(h);
    let scripts = found.need(scripts, "rootScripts", 1);
    let physics = found.need(physics, "rootComponents", 2);
    let node = &h.nodes[0];
    found.check(node.active, "rootActive", 3);
    found.check(rotation(node.rotation), "rootRotation", 4);
    found.check(node.scale == [ONE; 3], "rootScale", 5);
    let holder = scripts.as_ref().and_then(|scripts| {
        found.check(scripts.unit.delay == 0, "delayToBorn", 6);
        birth(scripts.unit, &mut found);
        mount(h, scripts.unit, &mut found)
    });
    let capsule = capsule(h);
    let whole = scripts.as_ref().zip(physics.as_ref()).zip(holder);
    let prefab = whole.map(|((r, p), holder)| {
        found.check(signature(r, p, holder.position), "signature", 17);
        let [x, y, _] = holder.position.map(f32::from_bits);
        Prefab {
            class: Arc::clone(&r.unit.class),
            side: r.unit.side,
            volume: r.unit.block,
            steering_factor: f32::from_bits(r.steering),
            max_steering_force: f32::from_bits(r.force),
            half_body_width: f32::from_bits(r.width),
            holder: (x, y),
            capsule,
            specific_dead: r.unit.specific_dead != 0,
            sideways: r.unit.sideways,
            fixed: r.unit.fixed != 0,
        }
    });
    let classes: BTreeSet<_> = h.components.values().map(|c| c.name).collect();
    for class in classes {
        // That of the unit is what rule 1 asks for.
        let known = REPLAYED_CLASSES.contains(&class) || UNITS.iter().any(|unit| unit.0 == class);
        found.check(known, &format!("components {class}"), 18);
    }
    if let Some(Scripts { unit, .. }) = scripts {
        found.check(unit.side == BattleSide::Enemy, "_sideTypeIndex", 19);
        let block = unit.default_block_condition;
        found.check(block, "_specialBlockCondition", 20);
        found.check(unit.ignore_block_mode == 0, "_ignoreBlockMode", 20);
        found.check(unit.specific_block_mask == 0, "_specificBlockMask", 20);
    }
    // Once pushed, only its velocity moves the body: b2Island::Solve (libunity 58DDCC) applies the
    // drag and the gravity, constraint 4 freezes the rotation, and an interpolated body does not
    // take every stored position (SyncTransforms 560FA8-1014).
    if let Some(Physics { body, .. }) = physics {
        for (passes, column) in [
            (body.simulated, "m_Simulated"),
            (!body.auto_mass, "m_UseAutoMass"),
            (body.drag == 0, "m_LinearDrag"),
            (body.gravity == 0, "m_GravityScale"),
            (body.interpolate == 0, "m_Interpolate"),
            (body.constraints == 4, "m_Constraints"),
            (
                (body.kind == DYNAMIC) == capsule.is_some(),
                "CapsuleCollider2D",
            ),
        ] {
            found.check(passes, column, 21);
        }
    }
    match prefab {
        Some(prefab) if found.0.is_empty() => Ok(prefab),
        _ => Err(found.0),
    }
}
