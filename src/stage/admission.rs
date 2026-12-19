use super::Digest;
use super::prefab::{Component, Enemy, Hierarchy, Kind, Node, Prefab};
use std::collections::BTreeSet;

// Signed zeros distinguish signatures, unlike the identity checks on transforms.
// steering, force, holder x/y, height, body type; shared fields are checked alongside.
const REPLAYED_SIGNATURES: [[u32; 6]; 4] = [
    [0x41000000, 0x41200000, 0, 0xbe4ccccd, 0, 0],
    [0x41000000, 0x41200000, 0, 0xbe4e6450, 0, 0],
    [0x41000000, 0x41200000, 0x3c23d70a, 0xbe4ccccd, 0, 0],
    [0x41a00000, 0x42c80000, 0, 0, 0x3f99999a, 1],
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

pub(super) struct Rejection {
    pub column: String,
    pub rule: &'static str,
}

fn reject(column: &str, rule: &'static str) -> Rejection {
    Rejection {
        column: column.into(),
        rule,
    }
}

pub(super) fn tile(key: &str, h: &Hierarchy<'_>) -> Result<(), &'static str> {
    let mut others = h.components.values().filter(|c| c.name != "Transform");
    let base = matches!(
        others.next().map(|c| &c.kind),
        Some(Kind::Tile { key: k, height: 0, offset: 0 }) if *k == key
    );
    if h.nodes.len() != 1 || !base || others.next().is_some() {
        return Err("require a single base Tile with matching key and zero heights");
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
    body: i32,
    mass: u32,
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
        return Err(reject(
            "rootScripts",
            "1: require Enemy and MoveController only",
        ));
    };
    native.sort_unstable_by_key(|c| c.name);
    let [
        Component {
            kind: Kind::CircleCollider2D { radius, trigger },
            ..
        },
        Component {
            kind: Kind::Rigidbody2D { body, mass },
            ..
        },
    ] = native.as_slice()
    else {
        return Err(reject(
            "rootComponents",
            "2: require CircleCollider2D and Rigidbody2D only",
        ));
    };
    Ok(Root {
        unit,
        steering: *steering,
        force: *force,
        width: *width,
        body: *body,
        mass: *mass,
        radius: *radius,
        trigger: *trigger,
    })
}

const ONE: u32 = 0x3f800000;

fn rotation([x, y, z, w]: [u32; 4]) -> bool {
    [x, y, z].map(f32::from_bits) == [0.; 3] && w == ONE
}

fn birth(node: &Node<'_>, unit: &Enemy) -> Result<(), Rejection> {
    for (passes, column, rule) in [
        (node.active, "rootActive", "3: root must be active"),
        (
            rotation(node.rotation),
            "rootRotation",
            "4: rotation must be (0,0,0,1)",
        ),
        (
            node.scale == [ONE; 3],
            "rootScale",
            "5: scale must be (1,1,1)",
        ),
        (unit.delay == 0, "delayToBorn", "6: birth delay must be +0"),
        (
            unit.only_delay_on_tile_start == 0,
            "onlyDelayToBornOnTileStart",
            "7: require 0",
        ),
        (unit.idle_when_born == 0, "idleWhenBorn", "8: require 0"),
        (unit.cannot_exit == 0, "canNotExit", "9: require 0"),
        (
            unit.specific_exit == 0,
            "useSpecificReachExitAnim",
            "10: require 0",
        ),
        (
            unit.specific_dead == 0,
            "useSpecificDeadAnim",
            "11: require 0",
        ),
        (
            unit.always_check == 0,
            "alwaysCheckCurrentPoint",
            "12: require 0",
        ),
        (
            unit.spine_height == 0,
            "useSpineLikeHeightUpdate",
            "13: require 0",
        ),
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
        return Err(reject("animator", "14: require SingleSpineAnimator"));
    };
    let missing = || reject("mount", "15: require Graphic/FaceSwitcher/Spine");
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
        return Err(reject("holder", "16: require Graphic"));
    }
    if chain[1..]
        .iter()
        .any(|n| n.position.map(f32::from_bits) != [0.; 3] || !identity(n))
    {
        return Err(reject(
            "belowHolder",
            "17: require at least one link, all positions zero and no rotation or scale suffix",
        ));
    }
    Ok(chain)
}

fn signature(r: &Root<'_>, [x, y, _]: [u32; 3]) -> Result<Prefab, Rejection> {
    let signature = [r.steering, r.force, x, y, r.unit.height, r.body as u32];
    if r.width != 0x3e4ccccd
        || r.unit.block != 1
        || r.mass != ONE
        || r.radius != 0x3dcccccd
        || !r.trigger
        || !REPLAYED_SIGNATURES.contains(&signature)
    {
        return Err(reject(
            "signature",
            "18: require a replayed constants signature",
        ));
    }
    Ok(Prefab {
        steering_factor: f32::from_bits(r.steering),
        max_steering_force: f32::from_bits(r.force),
        half_body_width: f32::from_bits(r.width),
        holder: (f32::from_bits(x), f32::from_bits(y)),
    })
}

pub(super) fn enemy(key: &str, h: &Hierarchy<'_>) -> Result<(Prefab, u64), Rejection> {
    let r = root(h)?;
    let node = &h.nodes[0];
    birth(node, r.unit)?;
    let chain = mount(h, r.unit)?;
    let prefab = signature(&r, chain[0].position)?;
    let classes: BTreeSet<_> = h.components.values().map(|c| c.name).collect();
    if let Some(class) = classes.iter().find(|c| !REPLAYED_CLASSES.contains(c)) {
        return Err(reject(
            &format!("components {class}"),
            "19: require replayed component classes only",
        ));
    }
    let components = classes.into_iter().collect::<Vec<_>>().join(",");
    let row = render(key, node, &r, chain, &components);
    let digest = Digest::new();
    digest.feed(row.as_bytes());
    Ok((prefab, digest.0.get()))
}

fn render(
    key: &str,
    node: &Node<'_>,
    r: &Root<'_>,
    [holder, face, spine]: Mount<'_>,
    classes: &str,
) -> String {
    let vector = |xyz: [u32; 3]| xyz.map(|v| format!("{v:08x}")).join(",");
    let [x, y, _] = holder.position;
    format!(
        concat!(
            "enemy {} Torappu.Battle.Enemy,Torappu.Battle.MoveController CircleCollider2D,Rigidbody2D {} {} {} ",
            "{:08x} {} {} {} {} {} {} {} {:08x} {:08x} {:08x} {:08x} {} {} {:08x} CircleCollider2D:{:08x}:{} ",
            "SingleSpineAnimator Graphic/FaceSwitcher/Spine Graphic {:08x},{:08x} FaceSwitcher={};Spine={} {}"
        ),
        key,
        u8::from(node.active),
        node.rotation.map(|v| format!("{v:08x}")).join(","),
        vector(node.scale),
        r.unit.delay,
        r.unit.only_delay_on_tile_start,
        r.unit.idle_when_born,
        r.unit.cannot_exit,
        r.unit.specific_exit,
        r.unit.specific_dead,
        r.unit.always_check,
        r.unit.spine_height,
        r.steering,
        r.force,
        r.width,
        r.unit.height,
        r.unit.block,
        r.body,
        r.mass,
        r.radius,
        u8::from(r.trigger),
        x,
        y,
        vector(face.position),
        vector(spine.position),
        classes
    )
}
