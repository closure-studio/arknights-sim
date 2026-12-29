//! Where the animator of an enemy is and what hangs on it, by the links of its prefab.
//!
//! Legacy Animation moves transforms on Unity time. Only the untouched prefab points are reproducible.
use super::combat::{RESTS, rests};
use super::common::short;
use super::*;
use crate::entity::{Body, Graphic, Hinge, Joint, Mesh, MeshClip, MountKind, rotate};
use crate::parts::{STILL_ANIMATORS, Still, find};
use crate::read::Unused;

/// Mounts relative to the unit, excluding the enemy holder's x and y. `None` for an unreadable point.
type Points = [Option<[f32; 3]>; Body::MOUNTS];

pub(super) fn is_still(c: &Component<'_>) -> bool {
    find(STILL_ANIMATORS, short(c.name)).is_some()
}

/// `None` for a unit with another animator.
pub(super) fn still(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    data: &PrefabData,
    bundle: Option<&str>,
) -> Checked<Option<(Points, Option<Arc<Mesh>>)>> {
    let found = h.components.values().find_map(|c| {
        let kind = find(STILL_ANIMATORS, short(c.name))?;
        Some((c, kind))
    });
    let read = found.map(|(c, kind)| {
        let below = &f.below(&format!("{}.", short(c.name)));
        let result = match kind {
            Still::Empty => (empty(below, h, c)?, None),
            Still::Mesh | Still::Scene => {
                let scene = matches!(kind, Still::Scene);
                if scene {
                    // 26B5C14: without a scene water animator there is no transition to start.
                    c.data.ignore(Unused::Native, &["_transitions"]);
                }
                let mesh = mesh(below, h, c, scene, |file, id| {
                    data.legacy_clip(bundle?, file, id)
                })?;
                let points = std::array::from_fn(|i| mesh.points.get(&MountKind(i as u8)).copied());
                (points, Some(Arc::new(mesh)))
            }
        };
        c.data.close(below);
        Ok(result)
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

/// Where the mount lies on its unit. Only enemies add the holder's x and y at runtime.
fn placed(h: &Hierarchy<'_>, animator: usize, node: usize) -> Option<[f32; 3]> {
    if animator != 0 && !super::combat::root_enemy(h) {
        // 29D32A8 → Unity 2D388C: follow the whole transform chain of a local graphic.
        h.chain(node).find(|&n| n == animator)?;
        return within(h, 0, node);
    }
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
fn mesh<'a>(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    scene: bool,
    resolve: impl Fn(i32, i64) -> Option<&'a LegacyClip>,
) -> Checked<Mesh> {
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
    // 26ABD90 skips UI and GROUND in the special-point table.
    let mut nodes = vec![(MountKind(0), foot)];
    for (i, field) in ["_hitTransform", "_muzzleTransform", "_headTransform"]
        .into_iter()
        .enumerate()
    {
        nodes.push((MountKind(i as u8 + 1), named(f, h, c, field)?.or(foot)));
    }
    let specials = [
        "_specialPoint0",
        "_specialPoint1",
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
    for (index, field) in (5..=6).chain(8..=21).zip(specials) {
        nodes.push((MountKind(index), named(f, h, c, field)?));
    }
    let nodes: Vec<_> = nodes
        .into_iter()
        .filter_map(|(k, n)| Some((k, n?)))
        .collect();
    let mut mesh = Mesh::default();
    for &(k, n) in &nodes {
        if let Some(point) = placed(h, c.owner, n) {
            mesh.points.insert(k, point);
        }
    }
    // 26AC534–6D0 rotates only the mesh subtree when it has its own pivot.
    if truth("_enableRotate")? && !truth("_justRotateHandler")? {
        let pivot = if truth("_rotateMeshOnly")? {
            named(f, h, c, "_meshTransform")?.unwrap_or(c.owner)
        } else {
            c.data.ignore(Unused::Native, &["_meshTransform"]);
            c.owner
        };
        let transform = joint(h, pivot, Hinge::Still);
        let moves = nodes
            .iter()
            .filter_map(|&(k, n)| {
                let point = within(h, pivot, n)?;
                let axis = [0., 0., point[2] * transform.scale[2]];
                (point[0] != 0. || point[1] != 0. || turned(&transform, point) != axis).then_some(k)
            })
            .collect();
        let upright = transform.rotation == [0., 0., 0., 1.];
        mesh.rotation = Some((
            upright,
            MeshClip {
                name: "_enableRotate".into(),
                moves,
                timing: None,
            },
        ));
    } else {
        c.data.ignore(
            Unused::Native,
            &["_justRotateHandler", "_rotateMeshOnly", "_meshTransform"],
        );
    }
    let animation = c
        .data
        .get("_animation")
        .and_then(|v| v.target(&h.ids))
        .map_err(|_| f.reject("_animation", Data("require a local Animation or null")))?;
    let Some(animation) = animation.filter(|_| !scene) else {
        c.data.ignore(Unused::Native, &["_animations"]);
        return Ok(mesh);
    };
    let a = h
        .components
        .get(&animation)
        .filter(|a| a.name == "Animation")
        .ok_or_else(|| f.reject("_animation", Data("require an Animation component")))?;
    let auto = a
        .data
        .get("m_PlayAutomatically")
        .and_then(|v| v.typed("bool")?.bool())
        .map_err(|_| f.reject("Animation.m_PlayAutomatically", Data("require a boolean")))?;
    let default = a
        .data
        .get("m_Animation")
        .and_then(|v| v.pointer())
        .map_err(|_| f.reject("Animation.m_Animation", Data("require a clip reference")))?;
    let clips = a
        .data
        .get("m_Animations")
        .and_then(|v| {
            v.elements()?
                .map(|p| p.pointer())
                .collect::<Result<Vec<_>>>()
        })
        .map_err(|_| {
            f.reject(
                "Animation.m_Animations",
                Data("require an array of clip references"),
            )
        })?;
    let clips: Vec<_> = clips
        .into_iter()
        .chain([default])
        .filter(|&(_, id)| id != 0)
        .map(|(file, id)| resolve(file, id))
        .collect();
    let motion = |name: &str, clip: Option<&LegacyClip>, speed: f32| {
        let moves = nodes
            .iter()
            .filter_map(|&(k, n)| {
                clip.is_none_or(|clip| intersects(h, a.owner, n, &clip.paths))
                    .then_some(k)
            })
            .collect();
        MeshClip {
            name: name.into(),
            timing: clip.map(|c| (c.last / speed, speed)),
            moves,
        }
    };
    if auto && default.1 != 0 {
        let clip = resolve(default.0, default.1);
        let name = clip.map_or_else(|| format!("m_Animation{:?}", default), |c| c.name.clone());
        mesh.automatic = Some(motion(&name, clip, 1.));
    }
    // 26AAEE4, 26AC268, 26AB4DC: key -> name -> valid clip on this Animation.
    let rows = c.data.get("_animations").and_then(|v| {
        for row in v.elements()? {
            let key = row.get("animKey")?.typed("string")?.string()?;
            let name = row.get("animName")?.typed("string")?.string()?;
            let speed = f32::from_bits(row.bits("speed")?);
            let clip = clips.iter().flatten().copied().find(|c| c.name == name);
            if name.is_empty() || clip.is_none() && clips.iter().all(Option::is_some) {
                continue;
            }
            f.check(
                speed.is_finite() && speed > 0.,
                "_animations.speed",
                Data("require a positive finite speed"),
            );
            let old = mesh.clips.insert(key.into(), motion(name, clip, speed));
            f.check(
                old.is_none(),
                "_animations.animKey",
                Data("require unique animation keys"),
            );
        }
        Ok(())
    });
    rows.map_err(|_| {
        f.reject(
            "_animations",
            Data("require animation keys, names and speeds"),
        )
    })?;
    Ok(mesh)
}

/// Curve paths are relative to the Animation component, not to the skin or its animator.
fn intersects(h: &Hierarchy<'_>, root: usize, node: usize, paths: &[String]) -> bool {
    let mut parts = Vec::new();
    for n in h.chain(node) {
        if n == root {
            parts.reverse();
            let path = parts.join("/");
            return paths.iter().any(|p| {
                p.is_empty()
                    || p == &path
                    || path.strip_prefix(p).is_some_and(|s| s.starts_with('/'))
            });
        }
        parts.push(h.nodes[n].name);
    }
    false
}
