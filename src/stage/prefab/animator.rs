//! Where the animator of an enemy is and what hangs on it, by the links of its prefab.
//!
//! The animators without a skeleton never turn or mirror what a battle sees of the unit, and no clip of theirs has an
//! event, so that a cast has only its times. Their mount points are nodes of the prefab and need no bake record.
use super::combat::{RESTS, rests};
use super::common::short;
use super::*;
use crate::entity::{Body, Graphic, Hinge, Joint, MountKind, rotate};
use crate::parts::{STILL_ANIMATORS, Still, find};
use crate::read::Unused;

/// By MountPointType: where each point is from the unit, but for x and y of the node of the animator, which the holder
/// of the unit adds. `None` is one that the prefab does not tell.
type Points = [Option<[f32; 3]>; Body::MOUNTS];

pub(super) fn is_still(c: &Component<'_>) -> bool {
    find(STILL_ANIMATORS, short(c.name)).is_some()
}

/// `None` for a unit with another animator.
pub(super) fn still(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Option<Points>> {
    let found = h.components.values().find_map(|c| {
        let kind = find(STILL_ANIMATORS, short(c.name))?;
        Some((c, kind))
    });
    let read = found.map(|(c, kind)| {
        let below = &f.below(&format!("{}.", short(c.name)));
        let points = match kind {
            Still::Empty => empty(below, h, c),
            Still::Mesh => mesh(below, h, c, false),
            Still::Scene => {
                // 26B5C14: without a scene water animator there is no clip or transition to start.
                c.data.ignore(Unused::Native, &["_transitions"]);
                mesh(below, h, c, true)
            }
        }?;
        c.data.close(below);
        Ok(points)
    });
    read.transpose()
}

/// A node as its transform has it.
fn joint(h: &Hierarchy<'_>, node: usize, part: Hinge) -> Joint {
    let own = &h.nodes[node];
    Joint {
        part,
        at: own.position.map(f32::from_bits),
        rotation: own.rotation.map(f32::from_bits),
        scale: own.scale.map(f32::from_bits),
    }
}

/// A `point` below a node, turned and scaled with that.
fn turned(own: &Joint, point: [f32; 3]) -> [f32; 3] {
    rotate(own.rotation, [0, 1, 2].map(|i| point[i] * own.scale[i]))
}

/// Where a node is in the space of the one `above` it.
fn within(h: &Hierarchy<'_>, above: usize, node: usize) -> Option<[f32; 3]> {
    let mut point = [0.; 3];
    for n in h.chain(node) {
        if n == above {
            return Some(point);
        }
        let own = joint(h, n, Hinge::Still);
        let ([a, b, c], [x, y, z]) = (turned(&own, point), own.at);
        point = [a + x, b + y, c + z];
    }
    None
}

/// Where a node is from the one of the animator, turned and scaled with it.
fn placed(h: &Hierarchy<'_>, animator: usize, node: usize) -> Option<[f32; 3]> {
    let own = joint(h, animator, Hinge::Still);
    let [a, b, c] = turned(&own, within(h, animator, node)?);
    Some([a, b, c + own.at[2]])
}

/// Where the node of an animator is from the root.
pub(super) fn holder(f: &Faults<'_>, h: &Hierarchy<'_>, node: usize) -> Checked<[f32; 3]> {
    let mut between = h.chain(node).skip(1).take_while(|&n| n != 0);
    let plain = between.all(|n| identity(&h.nodes[n]));
    let rule = Enemies("require nodes above it that neither turn nor scale it");
    f.check(plain, "_animator", rule);
    within(h, 0, node).ok_or_else(|| f.reject("_animator", Data("require it below the root")))
}

/// What a SingleSpineAnimator places: its skeleton and the mount points beside it, and those that hang elsewhere. The
/// parent of a mount point is that of its baked one (2706B3C). A point that hangs above the animator has `None`, as no
/// bake record can place it.
pub(super) struct Spine {
    pub graphic: Graphic,
    pub elsewhere: Vec<(MountKind, Option<Graphic>)>,
}

pub(super) fn spine(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Spine> {
    let node = |field: &'static str| {
        let own = named(f, h, c, field)?;
        own.ok_or_else(|| f.reject(field, Data("require one of this prefab")))
    };
    let Kind::SingleSpineAnimator { skeleton } = c.kind else {
        return Err(f.reject("_animator", Enemies("no reader of this animator")));
    };
    let skeleton = skeleton.and_then(|own| h.components.get(&own));
    let rule = Data("require one of this prefab");
    let skeleton = skeleton.ok_or_else(|| f.reject("_skeleton", rule))?.owner;
    let face = node("_faceSwitcher")?;
    f.check(
        rests(h.nodes[face].rotation),
        "_faceSwitcher m_LocalRotation",
        RESTS,
    );
    // GetMountPoint 26B45C0 of those that a bake record has.
    let fields = [
        (1, "_hitTransform"),
        (2, "_muzzleTransform"),
        (3, "_headTransform"),
        (5, "_specialPoint0"),
        (6, "_specialPoint1"),
    ];
    let upright = joint(h, skeleton, Hinge::Skeleton).rotation;
    // DoUpdateFaceSign replaces its angle about y.
    let rule = Enemies("require no rotation but about its y axis");
    f.check(
        [upright[0], upright[2]] == [0.; 2],
        "_skeleton m_LocalRotation",
        rule,
    );
    let own = joint(h, c.owner, Hinge::Still);
    let frame = |down: usize| {
        let nodes: Vec<_> = h.chain(down).take_while(|&n| n != c.owner).collect();
        let below = h.chain(down).any(|n| n == c.owner);
        let part = |n| match n {
            n if n == face => Hinge::Face,
            n if n == skeleton => Hinge::Skeleton,
            _ => Hinge::Still,
        };
        below.then(|| Graphic {
            holder_tilt: None,
            offset: own.at,
            scale: own.scale,
            roll: f32::from_bits(h.nodes[face].rotation[2]),
            below: nodes
                .into_iter()
                .rev()
                .map(|n| joint(h, n, part(n)))
                .collect(),
        })
    };
    let missing = || f.reject("_skeleton", Data("require it below the animator"));
    let mut elsewhere = Vec::new();
    for (kind, field) in fields {
        let point = if c.data.declares(field) {
            named(f, h, c, field)?
        } else {
            None
        };
        let parent = point.and_then(|point| h.nodes[point].parent);
        if let Some(parent) = parent.filter(|&parent| parent != skeleton) {
            elsewhere.push((MountKind(kind), frame(parent)));
        }
    }
    Ok(Spine {
        graphic: frame(skeleton).ok_or_else(missing)?,
        elsewhere,
    })
}

/// Whether nothing turns or scales what is below it.
pub(super) fn identity(n: &Node<'_>) -> bool {
    n.rotation.map(f32::from_bits) == [0., 0., 0., 1.] && n.scale.map(f32::from_bits) == [1.; 3]
}

/// The node that a field names, `None` for null.
fn named(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    field: &'static str,
) -> Checked<Option<usize>> {
    let own = c.data.get(field).and_then(|own| own.target(&h.ids));
    let own = own.map_err(|_| f.reject(field, Data("require a node or null")))?;
    Ok(own
        .and_then(|own| h.components.get(&own))
        .map(|own| own.owner))
}

/// 26A7650 to 26A8228. The muzzle, the point where it is hit and its head are the animator itself without a node.
fn empty(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Points> {
    c.data.ignore(Unused::Battle, &["_effectWhiteList"]);
    let at = |field, other: Option<usize>| {
        let node = named(f, h, c, field)?.or(other);
        Ok(node.and_then(|node| placed(h, c.owner, node)))
    };
    let own = Some(c.owner);
    Ok([
        placed(h, c.owner, c.owner),
        at("_hitTransform", own)?,
        at("_muzzle", own)?,
        at("_headTransform", own)?,
        None,
        at("_specialPoint0", None)?,
        at("_specialPoint1", None)?,
    ])
}

// SingleSpineAnimator 26B33D8–26B35FC: null named mounts use the skeleton foot.
pub(super) fn single(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Points> {
    let foot = named(f, h, c, "_skeleton")?;
    let at = |node: Option<usize>| node.and_then(|n| placed(h, c.owner, n));
    let point = |field| Ok(at(named(f, h, c, field)?.or(foot)));
    Ok([
        at(foot),
        point("_hitTransform")?,
        point("_muzzleTransform")?,
        point("_headTransform")?,
        None,
        at(named(f, h, c, "_specialPoint0")?),
        at(named(f, h, c, "_specialPoint1")?),
    ])
}

/// 26AA744 to 26ABD08. Without a node its muzzle, hit point and head are its foot, which is its first renderer.
fn mesh(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>, scene: bool) -> Checked<Points> {
    let shown = [
        "_changeableRenders",
        "activeObjInsteadEnableRender",
        "worldZAngleOffset",
        "enableSingleRenderWhenDummy",
        "dummyRenderIndex",
        "_enableShowDamageFlash",
        "_useMaterialTintColorAsDefaultColor",
        "_fixedTweenEndColor",
        "_constRenders",
        "_enableThemeTintColor",
        "_enableEmissionColor",
        "_checkMissing",
        "_meshTransform",
        "_justRotateHandler",
        "_rotateMeshOnly",
        "_animation",
        "_specialPoint2",
        "_specialPoint3",
        "_specialPoint4",
        "_specialPoint5",
        "_specialPoint6",
        "_specialPoint7",
        "_specialPoint8",
        "_specialPoint9",
        "_specialPoint10",
        "_specialPoint11",
        "_specialPoint12",
        "_specialPoint13",
        "_specialPoint14",
        "_specialPoint15",
    ];
    c.data.ignore(Unused::Battle, &shown);
    let flags = &[("_hitTransformStable", 0)];
    c.data.flags(f, Enemies, flags);
    let truth = |field| Raw(f, &c.data).truth(field);
    let renderer = || {
        let mut renderers = h
            .components
            .values()
            .filter(|r| r.name.ends_with("Renderer") && h.chain(r.owner).any(|n| n == c.owner));
        let live = |r: &&Component<'_>| h.chain(r.owner).all(|n| h.nodes[n].active);
        renderers.find(live).map(|r| r.owner)
    };
    let foot = if truth("_useGraphicFootAsFootTransform")? {
        named(f, h, c, "_graphicFootTransform")?.or_else(renderer)
    } else {
        c.data.ignore(Unused::Native, &["_graphicFootTransform"]);
        renderer()
    };
    // A clip that is not exported can move any node, and a rotation (26AC478) those off its axis. It has none but the
    // clip of its death before it dies.
    let rows = c.data.get("_animations").and_then(|own| {
        let mut moves = false;
        for row in own.elements()? {
            moves |= row.get("animKey")?.typed("string")?.string()? != "Die";
            row.ignore(Unused::Battle, &["animName", "speed"]);
        }
        Ok(moves)
    });
    let moves = rows.map_err(|_| f.reject("_animations", Data("require an array")))? && !scene;
    let turns = truth("_enableRotate")?;
    let known = |at: &[f32; 3]| !moves && !(turns && (at[0] != 0. || at[1] != 0.));
    let at = |node: Option<usize>| node.and_then(|node| placed(h, c.owner, node)).filter(known);
    let of = |field| Ok(at(named(f, h, c, field)?.or(foot)));
    let mut points = [
        at(foot),
        of("_hitTransform")?,
        of("_muzzleTransform")?,
        of("_headTransform")?,
        None,
        None,
        None,
    ];
    for (kind, field) in [(5, "_specialPoint0"), (6, "_specialPoint1")] {
        points[kind] = at(named(f, h, c, field)?);
    }
    Ok(points)
}
