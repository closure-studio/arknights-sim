//! The animators without a skeleton. They never turn or mirror what a battle sees of the unit, and no clip of theirs has
//! an event, so that a cast has only its times. Their mount points are nodes of the prefab and need no bake record.
use super::common::short;
use super::*;
use crate::entity::{Body, rotate};
use crate::read::Unused;

/// By MountPointType: where each point is from the unit, but for x and y of the node of the animator, which the holder
/// of the unit adds. `None` is one that the prefab does not tell.
type Points = [Option<[f32; 3]>; Body::MOUNTS];
type Reader = fn(&Faults<'_>, &Hierarchy<'_>, &Component<'_>) -> Checked<Points>;

/// One line for each class.
const ANIMATORS: &[(&str, Reader)] = &[
    ("EmptyAnimator", empty),
    ("MeshAnimator", mesh),
    ("MeshChangeableAnimator", mesh),
];

pub(super) fn is_still(c: &Component<'_>) -> bool {
    crate::parts::find(ANIMATORS, short(c.name)).is_some()
}

/// `None` for a unit with another animator.
pub(super) fn still(f: &Faults<'_>, h: &Hierarchy<'_>) -> Checked<Option<Points>> {
    let found = h.components.values().find_map(|c| {
        let read = crate::parts::find(ANIMATORS, short(c.name))?;
        Some((c, read))
    });
    let read = found.map(|(c, read)| {
        let below = &f.below(&format!("{}.", short(c.name)));
        let points = read(below, h, c)?;
        c.data.close(below);
        Ok(points)
    });
    read.transpose()
}

/// Where a node is from the one of the animator, turned and scaled with it.
fn placed(h: &Hierarchy<'_>, animator: usize, node: usize) -> Option<[f32; 3]> {
    let mut point = [0.; 3];
    for n in h.chain(node) {
        let own = &h.nodes[n];
        let [scale, [x, y, z]] = [own.scale, own.position].map(|v| v.map(f32::from_bits));
        let scaled = [0, 1, 2].map(|i| point[i] * scale[i]);
        let [a, b, c] = rotate(own.rotation.map(f32::from_bits), scaled);
        if n == animator {
            return Some([a, b, c + z]);
        }
        point = [a + x, b + y, c + z];
    }
    None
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
fn mesh(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Points> {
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
        }
        Ok(moves)
    });
    let moves = rows.map_err(|_| f.reject("_animations", Data("require an array")))?;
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
