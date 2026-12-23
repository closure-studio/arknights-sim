use super::prefab::{Component, Enemy, Hierarchy, Kind, Node, Prefab, Rigidbody};
use crate::entity::{BattleSide, Capsule};
use std::collections::BTreeSet;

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

/// Enemy admission rules in check order. A rejection names its first failing rule by 1-based id.
pub const ADMISSION_RULES: [&str; 22] = [
    "require Enemy and MoveController only",
    "require CircleCollider2D and Rigidbody2D only",
    "root must be active",
    "rotation must be (0,0,0,1)",
    "scale must be (1,1,1)",
    "birth delay must be +0",
    "onlyDelayToBornOnTileStart must be 0",
    "idleWhenBorn must be 0",
    "canNotExit must be 0",
    "useSpecificReachExitAnim must be 0",
    "useSpecificDeadAnim must be 0",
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

fn reject(column: &str, rule: usize) -> Rejection {
    Rejection {
        column: column.into(),
        rule,
    }
}

pub(super) fn tile(key: &str, h: &Hierarchy<'_>) -> Result<(), &'static str> {
    let mut others = h.components.values().filter(|c| c.name != "Transform");
    let base = matches!(
        others.next().map(|c| &c.kind),
        Some(Kind::Tile { key: k, height: 0, offset: 0, forced_collider: 0 }) if *k == key
    );
    if h.nodes.len() != 1 || !base || others.next().is_some() {
        return Err(
            "require a single base Tile with matching key, zero heights and no forced collider",
        );
    }
    if !WITNESSED_TILES.contains(&key) {
        return Err("require a tile key witnessed at runtime");
    }
    Ok(())
}

struct Root<'a> {
    unit: &'a Enemy,
    steering: u32,
    force: u32,
    width: u32,
    body: &'a Rigidbody,
    radius: u32,
    trigger: bool,
}

fn root<'a>(h: &'a Hierarchy<'_>) -> Result<Root<'a>, Rejection> {
    let (mut scripts, mut native): (Vec<_>, Vec<_>) = h
        .components
        .values()
        .take_while(|c| c.owner == 0)
        .filter(|c| c.name != "Transform")
        .partition(|c| c.mono);
    scripts.sort_unstable_by_key(|c| c.name);
    let [
        Component {
            kind: Kind::Enemy(unit),
            ..
        },
        Component {
            kind:
                Kind::MoveController {
                    steering,
                    force,
                    width,
                },
            ..
        },
    ] = scripts.as_slice()
    else {
        return Err(reject("rootScripts", 1));
    };
    native.sort_unstable_by_key(|c| c.name);
    let [
        Component {
            kind: Kind::CircleCollider2D { radius, trigger },
            ..
        },
        Component {
            kind: Kind::Rigidbody2D(body),
            ..
        },
    ] = native.as_slice()
    else {
        return Err(reject("rootComponents", 2));
    };
    Ok(Root {
        unit,
        steering: *steering,
        force: *force,
        width: *width,
        body,
        radius: *radius,
        trigger: *trigger,
    })
}

const ONE: u32 = 0x3f800000;
const DYNAMIC: i32 = 0;

fn rotation([x, y, z, w]: [u32; 4]) -> bool {
    [x, y, z].map(f32::from_bits) == [0.; 3] && w == ONE
}

fn birth(node: &Node<'_>, unit: &Enemy) -> Result<(), Rejection> {
    for (passes, column, rule) in [
        (node.active, "rootActive", 3),
        (rotation(node.rotation), "rootRotation", 4),
        (node.scale == [ONE; 3], "rootScale", 5),
        (unit.delay == 0, "delayToBorn", 6),
        (
            unit.only_delay_on_tile_start == 0,
            "onlyDelayToBornOnTileStart",
            7,
        ),
        (unit.idle_when_born == 0, "idleWhenBorn", 8),
        (unit.cannot_exit == 0, "canNotExit", 9),
        (unit.specific_exit == 0, "useSpecificReachExitAnim", 10),
        (unit.specific_dead == 0, "useSpecificDeadAnim", 11),
        (unit.always_check == 0, "alwaysCheckCurrentPoint", 12),
        (unit.spine_height == 0, "useSpineLikeHeightUpdate", 13),
    ] {
        if !passes {
            return Err(reject(column, rule));
        }
    }
    Ok(())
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

type Mount<'a> = [&'a Node<'a>; 3];

fn mount<'a>(h: &'a Hierarchy<'a>, unit: &Enemy) -> Result<Mount<'a>, Rejection> {
    let component = |id: Option<usize>| id.and_then(|i| h.components.get(&i));
    let Some(Component {
        owner,
        kind: Kind::SingleSpineAnimator { skeleton },
        ..
    }) = component(unit.animator)
    else {
        return Err(reject("animator", 14));
    };
    let missing = || reject("mount", 15);
    let spine = component(*skeleton).ok_or_else(missing)?.owner;
    let face = h.nodes[spine].parent.ok_or_else(missing)?;
    let graphic = h.nodes[face].parent.ok_or_else(missing)?;
    let chain = [graphic, face, spine].map(|i| &h.nodes[i]);
    if chain[0].parent != Some(0)
        || chain.map(|n| n.name) != ["Graphic", "FaceSwitcher", "Spine"]
        || !exact(&chain)
    {
        return Err(missing());
    }
    if *owner != graphic {
        return Err(reject("holder", 16));
    }
    if chain[1..]
        .iter()
        .any(|n| n.position.map(f32::from_bits) != [0.; 3] || !identity(n))
    {
        return Err(reject("belowHolder", 17));
    }
    Ok(chain)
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

fn signature(h: &Hierarchy<'_>, r: &Root<'_>, [x, y, _]: [u32; 3]) -> Result<Prefab, Rejection> {
    let body = r.body;
    let signature = [r.steering, r.force, x, y, r.unit.height, body.kind as u32];
    if r.width != 0x3e4ccccd
        || r.unit.block != 1
        || body.mass != ONE
        || r.radius != 0x3dcccccd
        || !r.trigger
        || !REPLAYED_SIGNATURES.contains(&signature)
    {
        return Err(reject("signature", 18));
    }
    Ok(Prefab {
        side: r.unit.side,
        volume: r.unit.block,
        steering_factor: f32::from_bits(r.steering),
        max_steering_force: f32::from_bits(r.force),
        half_body_width: f32::from_bits(r.width),
        holder: (f32::from_bits(x), f32::from_bits(y)),
        capsule: capsule(h),
    })
}

pub(super) fn enemy(h: &Hierarchy<'_>) -> Result<Prefab, Rejection> {
    let r = root(h)?;
    birth(&h.nodes[0], r.unit)?;
    let chain = mount(h, r.unit)?;
    let prefab = signature(h, &r, chain[0].position)?;
    let classes: BTreeSet<_> = h.components.values().map(|c| c.name).collect();
    if let Some(class) = classes.iter().find(|c| !REPLAYED_CLASSES.contains(c)) {
        return Err(reject(&format!("components {class}"), 19));
    }
    if prefab.side != BattleSide::Enemy {
        return Err(reject("_sideTypeIndex", 20));
    }
    for (passes, column) in [
        (r.unit.default_block_condition, "_specialBlockCondition"),
        (r.unit.ignore_block_mode == 0, "_ignoreBlockMode"),
        (r.unit.specific_block_mask == 0, "_specificBlockMask"),
    ] {
        if !passes {
            return Err(reject(column, 21));
        }
    }
    // Once pushed, only its velocity moves the body: b2Island::Solve (libunity 58DDCC) applies the
    // drag and the gravity, constraint 4 freezes the rotation, and an interpolated body does not
    // take every stored position (SyncTransforms 560FA8-1014).
    for (passes, column) in [
        (r.body.simulated, "m_Simulated"),
        (!r.body.auto_mass, "m_UseAutoMass"),
        (r.body.drag == 0, "m_LinearDrag"),
        (r.body.gravity == 0, "m_GravityScale"),
        (r.body.interpolate == 0, "m_Interpolate"),
        (r.body.constraints == 4, "m_Constraints"),
    ] {
        if !passes {
            return Err(reject(column, 22));
        }
    }
    if (r.body.kind == DYNAMIC) != prefab.capsule.is_some() {
        return Err(reject("CapsuleCollider2D", 22));
    }
    Ok(prefab)
}
