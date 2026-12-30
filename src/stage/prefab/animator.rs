//! Where the animator of an enemy is and what hangs on it, by the links of its prefab.
//!
//! Legacy Animation moves transforms on Unity time. Keep points whose local chain stays at rest.
use super::combat::{RESTS, rests};
use super::common::short;
use super::*;
use crate::entity::{Body, Graphic, Hinge, Joint, Mesh, MeshClip, MountKind, rotate};
use crate::parts::{STILL_ANIMATORS, Still, find};
use crate::read::Unused;

/// Mounts relative to the unit, excluding the enemy holder's x and y. `None` for an unreadable point.
type Points = [Option<[f32; 3]>; Body::MOUNTS];
type StillData = (Points, Option<Arc<Mesh>>, bool);

pub(super) fn is_still(c: &Component<'_>) -> bool {
    find(STILL_ANIMATORS, short(c.name)).is_some()
}

/// `None` for a unit with another animator.
pub(super) fn still(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    data: &PrefabData,
    bundle: Option<&str>,
) -> Checked<Option<StillData>> {
    let found = super::combat::own_animator(h).and_then(|c| {
        let kind = find(STILL_ANIMATORS, short(c.name))?;
        Some((c, kind))
    });
    let read = found.map(|(c, kind)| {
        let below = &f.below(&format!("{}.", short(c.name)));
        let (points, mesh) = match kind {
            Still::Empty => (empty(below, h, c)?, None),
            Still::Mesh | Still::Scene => {
                let scene = matches!(kind, Still::Scene);
                if scene {
                    // 26B5C14: without a scene water animator there is no transition to start.
                    c.data.ignore(Unused::Native, &["_transitions"]);
                }
                let mesh = mesh(below, h, c, scene, |file, id| {
                    data.legacy_motion(bundle?, file, id)
                })?;
                let points = std::array::from_fn(|i| mesh.points.get(&MountKind(i as u8)).copied());
                (points, Some(Arc::new(mesh)))
            }
        };
        c.data.close(below);
        Ok((points, mesh, matches!(kind, Still::Scene)))
    });
    read.transpose()
}

/// 26AC688–6AC → Internal_FromEulerRad (9C86EEC) → SetLocalRotation (2D746C–74D4):
/// UP (0°), RIGHT (−90°), DOWN (−180°), LEFT (−270°).
const MESH_ROTATIONS: [[f32; 4]; 4] = [
    [0., 0., 0., 1.],
    [
        0.,
        0.,
        f32::from_bits(0xbf35_04f4),
        f32::from_bits(0x3f35_04f4),
    ],
    [0., 0., -1., f32::from_bits(0xb33b_bd2e)],
    [
        0.,
        0.,
        f32::from_bits(0xbf35_04f4),
        f32::from_bits(0xbf35_04f4),
    ],
];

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

fn joint_at(h: &Hierarchy<'_>, node: usize, pivot: Option<(usize, [f32; 4])>) -> Joint {
    let mut own = joint(h, node, Hinge::Still);
    if let Some((_, rotation)) = pivot.filter(|&(at, _)| at == node) {
        own.rotation = rotation;
    }
    own
}

/// A `point` below a node, turned and scaled with that.
fn turned(own: &Joint, point: [f32; 3]) -> [f32; 3] {
    rotate(own.rotation, [0, 1, 2].map(|i| point[i] * own.scale[i]))
}

/// Where a node is in the space of the one `above` it.
fn within(h: &Hierarchy<'_>, above: usize, node: usize) -> Option<[f32; 3]> {
    within_with(h, above, node, None)
}

fn within_with(
    h: &Hierarchy<'_>,
    above: usize,
    node: usize,
    pivot: Option<(usize, [f32; 4])>,
) -> Option<[f32; 3]> {
    let mut point = [0.; 3];
    for n in h.chain(node) {
        if n == above {
            return Some(point);
        }
        let own = joint_at(h, n, pivot);
        let ([a, b, c], [x, y, z]) = (turned(&own, point), own.at);
        point = [a + x, b + y, c + z];
    }
    None
}

/// Where the mount lies on its unit. Only enemies add the holder's x and y at runtime.
fn placed(h: &Hierarchy<'_>, animator: usize, node: usize) -> Option<[f32; 3]> {
    placed_with(h, animator, node, None)
}

fn placed_with(
    h: &Hierarchy<'_>,
    animator: usize,
    node: usize,
    pivot: Option<(usize, [f32; 4])>,
) -> Option<[f32; 3]> {
    if animator != 0 && !super::combat::root_enemy(h) {
        // 29D32A8 → Unity 2D388C: follow the whole transform chain of a local graphic.
        h.chain(node).find(|&n| n == animator)?;
        return within_with(h, 0, node, pivot);
    }
    let own = joint_at(h, animator, pivot);
    let [a, b, c] = turned(&own, within_with(h, animator, node, pivot)?);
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

/// The node that holds the animator of a character and turns only about x: where it is, and x and w of its
/// rotation. The root of a character is neither turned nor scaled.
pub(super) fn holding(h: &Hierarchy<'_>, node: usize) -> Option<([f32; 3], [f32; 2])> {
    let mut nodes = h.chain(node).take_while(|&n| n != 0);
    let Some(own) = nodes.next().map(|n| joint(h, n, Hinge::Still)) else {
        return Some(([0.; 3], [0., 1.]));
    };
    let [x, y, z, w] = own.rotation;
    // As in `RESTS`: what the exports have left of a rounded rotation.
    let about_x = y.abs() < 1e-7 && z.abs() < 1e-7;
    let plain = nodes.next().is_none() && about_x && own.scale == [1.; 3];
    plain.then_some((own.at, [x, w]))
}

/// What an animator places: its skeletons and the mount points beside them, and those that hang elsewhere. The
/// parent of a mount point is that of its baked one (2706B3C). A point that hangs above the animator, or elsewhere
/// for another face, has `None`, as no bake record can place it.
pub(super) struct Spine {
    pub graphic: Graphic,
    pub elsewhere: Vec<(MountKind, Option<Graphic>)>,
    /// The points without a node, which no bake record has. They are where their frame is.
    pub bare: Vec<MountKind>,
}

/// The points of GetMountPoint (26B45C0, 26A5630) that a bake record has beside the foot, on a SingleSpineAnimator,
/// whose last one is SPECIAL_15 (26B462C), and in each face of another animator.
const POINTS: [(u8, &str, &str); 27] = [
    (1, "_hitTransform", "hitTransform"),
    (2, "_muzzleTransform", "muzzlaTransform"),
    (3, "_headTransform", "headTransform"),
    (5, "_specialPoint0", "specialPoint0"),
    (6, "_specialPoint1", "specialPoint1"),
    (8, "_specialPoint2", "specialPoint2"),
    (9, "_specialPoint3", "specialPoint3"),
    (10, "_specialPoint4", "specialPoint4"),
    (11, "_specialPoint5", "specialPoint5"),
    (12, "_specialPoint6", "specialPoint6"),
    (13, "_specialPoint7", "specialPoint7"),
    (14, "_specialPoint8", "specialPoint8"),
    (15, "_specialPoint9", "specialPoint9"),
    (16, "_specialPoint10", "specialPoint10"),
    (17, "_specialPoint11", "specialPoint11"),
    (18, "_specialPoint12", "specialPoint12"),
    (19, "_specialPoint13", "specialPoint13"),
    (20, "_specialPoint14", "specialPoint14"),
    (21, "_specialPoint15", "specialPoint15"),
    (22, "_specialPoint16", "specialPoint16"),
    (23, "_specialPoint17", "specialPoint17"),
    (24, "_specialPoint18", "specialPoint18"),
    (25, "_specialPoint19", "specialPoint19"),
    (26, "_specialPoint20", "specialPoint20"),
    (27, "_specialPoint21", "specialPoint21"),
    (28, "_specialPoint22", "specialPoint22"),
    (29, "_specialPoint23", "specialPoint23"),
];

/// The skeleton of a face, by its component, and the nodes of [`POINTS`].
pub(super) type Face = (usize, [Option<usize>; POINTS.len()]);

pub(super) fn faces(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    index: usize,
) -> Checked<Vec<Face>> {
    let read = |d: &Slot<'_, '_>, field: &'static str| {
        let own = d.get(field).and_then(|own| own.target(&h.ids));
        own.map_err(|_| f.reject(field, Data("require a node or null")))
    };
    let face = |d: &Slot<'_, '_>, skeleton, single| -> Checked<Face> {
        let rule = Data("require one of this prefab");
        let own = read(d, skeleton)?.ok_or_else(|| f.reject(skeleton, rule))?;
        let mut points = [None; POINTS.len()];
        // 26AE444/26AE018: the multi animator exposes SPECIAL_0 through SPECIAL_15.
        let multi = d.declares("muzzleTransform");
        let count = if single || multi { 19 } else { POINTS.len() };
        for (point, (_, own, each)) in points.iter_mut().zip(POINTS).take(count) {
            let field = if single {
                own
            } else if multi && each == "muzzlaTransform" {
                "muzzleTransform"
            } else {
                each
            };
            let node = read(d, field)?;
            *point = node.and_then(|k| h.components.get(&k)).map(|c| c.owner);
        }
        Ok((own, points))
    };
    let sides: &[&'static str] = match short(c.name) {
        "SingleSpineAnimator" => return Ok(vec![face(&c.data, "_skeleton", true)?]),
        "MultiSpineAnimator" => {
            let missing = || {
                f.reject(
                    "_faces",
                    Data("require a linked face at the selected index"),
                )
            };
            let list = c.data.get("_faces").map_err(|_| missing())?;
            let row = list
                .elements()
                .map_err(|_| missing())?
                .nth(index)
                .ok_or_else(missing)?;
            row.ignore(Unused::Battle, &["shadowTransform"]);
            return Ok(vec![face(&row, "skeleton", false)?]);
        }
        "CharacterAnimator" => &["_front", "_back"],
        "ThreeFaceAnimator" => &["_front", "_back", "_down"],
        _ => return Err(f.reject("_animator", Abilities("no reader of this animator"))),
    };
    every(sides.iter().map(|side| {
        let own = c
            .data
            .get(side)
            .map_err(|_| f.reject(side, Data("require a face")))?;
        face(&own, "skeleton", false)
    }))
}

pub(super) fn spine(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    holder: ([f32; 3], [f32; 2]),
    index: usize,
) -> Checked<Spine> {
    let faces = faces(f, h, c, index)?;
    let single = short(c.name) == "SingleSpineAnimator";
    let enemy = super::combat::root_enemy(h);
    let switcher = named(f, h, c, "_faceSwitcher")?;
    if enemy && switcher.is_none() {
        return Err(f.reject("_faceSwitcher", Data("require one of this prefab")));
    }
    let rested = switcher.is_none_or(|n| rests(h.nodes[n].rotation));
    f.check(rested, "_faceSwitcher m_LocalRotation", RESTS);
    // DoUpdateFaceSign replaces its angle about y.
    let nodes: Vec<_> = faces.iter().map(|(k, _)| h.components[k].owner).collect();
    for &skeleton in &nodes {
        let [x, _, z, _] = h.nodes[skeleton].rotation;
        f.check(
            rests([x, 0, z, 1f32.to_bits()]),
            "_skeleton m_LocalRotation",
            RESTS,
        );
    }
    let own = joint(h, c.owner, Hinge::Still);
    // 2BC505C: for enemies the animator itself is the holder. Its x/y are applied at runtime.
    let (holder, offset) = if enemy {
        (([0., 0., own.at[2]], holder.1), [0.; 3])
    } else {
        (holder, own.at)
    };
    let frame = |down: usize| {
        let mut below: Vec<_> = h.chain(down).take_while(|&n| n != c.owner).collect();
        below.reverse();
        let part = |n| match n {
            n if Some(n) == switcher => Hinge::Face,
            n if nodes.contains(&n) => Hinge::Skeleton,
            _ => Hinge::Still,
        };
        h.chain(down)
            .any(|n| n == c.owner)
            .then(|| Graphic::Animator {
                holder,
                offset,
                scale: own.scale,
                below: below.into_iter().map(|n| joint(h, n, part(n))).collect(),
            })
    };
    let shared = |mut frames: Vec<Option<Graphic>>| {
        let first = frames.pop()?;
        first.filter(|own| frames.iter().all(|f| f.as_ref() == Some(own)))
    };
    let missing = || {
        f.reject(
            "_skeleton",
            Data("require it below the animator, alike for each face"),
        )
    };
    let graphic = shared(nodes.iter().map(|&n| frame(n)).collect()).ok_or_else(missing)?;
    let parent = |n: usize, field| {
        let rule = Data("require a node below the root of the prefab");
        h.nodes[n].parent.ok_or_else(|| f.reject(field, rule))
    };
    let (mut elsewhere, mut bare) = (Vec::new(), Vec::new());
    // The foot is the skeleton itself.
    if nodes
        .iter()
        .any(|&n| joint(h, n, Hinge::Skeleton).at != [0.; 3])
    {
        let feet = every(nodes.iter().map(|&n| Ok(frame(parent(n, "_skeleton")?))))?;
        elsewhere.push((MountKind(0), shared(feet)));
    }
    for (i, (kind, own, each)) in POINTS.into_iter().enumerate() {
        let kind = MountKind(kind);
        let named = faces.iter().zip(&nodes);
        let named = named.filter_map(|((_, points), &skeleton)| Some((points[i]?, skeleton)));
        let named: Vec<_> = every(named.map(|(point, skeleton)| {
            Ok((parent(point, if single { own } else { each })?, skeleton))
        }))?;
        if named.is_empty() && kind.0 <= 3 {
            // SingleSpineAnimator.Init 26B3C58 takes itself for the first two; the other getters ask for the foot.
            if single && kind.0 < 3 {
                elsewhere.push((kind, frame(c.owner)));
            }
            bare.push(kind);
        } else if named.iter().any(|(own, skeleton)| own != skeleton) {
            // 2706B48–C54: the baked point is a sibling of the original, even of the animator itself.
            let frames = named.iter().map(|&(parent, _)| {
                if parent == 0 && c.owner != 0 {
                    Some(Graphic::Root)
                } else {
                    frame(parent)
                }
            });
            elsewhere.push((kind, shared(frames.collect())));
        }
    }
    Ok(Spine {
        graphic,
        elsewhere,
        bare,
    })
}

pub(super) fn hit_transforms(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    faces: &[Face],
) -> Checked<Option<crate::entity::HitTransforms>> {
    if !c.data.declares("_flyHitOffset") {
        return Ok(None);
    }
    let offset = c
        .data
        .get("_flyHitOffset")
        .and_then(|v| v.vector(["x", "y", "z"]))
        .map(|bits| bits.map(f32::from_bits))
        .ok()
        .filter(|v| v.iter().all(|n| n.is_finite()))
        .ok_or_else(|| f.reject("_flyHitOffset", Data("require a finite vector")))?;
    let ids: [_; 3] = std::array::from_fn(|i| faces.get(i)?.1[0]);
    Ok(Some(crate::entity::HitTransforms {
        points: ids.map(|id| id.map(|n| h.nodes[n].position.map(f32::from_bits))),
        faces: std::array::from_fn(|i| ids[..i].iter().position(|id| *id == ids[i]).unwrap_or(i)),
        offset,
        applied: false,
    }))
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
    let mut points = [None; Body::MOUNTS];
    points[..7].copy_from_slice(&[
        placed(h, c.owner, c.owner),
        at("_hitTransform", own)?,
        at("_muzzle", own)?,
        at("_headTransform", own)?,
        None,
        at("_specialPoint0", None)?,
        at("_specialPoint1", None)?,
    ]);
    Ok(points)
}

/// 26AA744 to 26ABD08. Without a node its muzzle, hit point and head are its foot, which is its first renderer.
fn mesh<'a>(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    scene: bool,
    resolve: impl Fn(i32, i64) -> Option<&'a legacy::Motion>,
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
    // 26AA81C: of a deterministic battle, where a renderer is not trusted.
    let hit = if truth("_hitTransformStable")? {
        Some(c.owner)
    } else {
        foot
    };
    for (i, (field, none)) in [
        ("_hitTransform", hit),
        ("_muzzleTransform", foot),
        ("_headTransform", foot),
    ]
    .into_iter()
    .enumerate()
    {
        nodes.push((MountKind(i as u8 + 1), named(f, h, c, field)?.or(none)));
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
        let rotated = nodes
            .iter()
            .filter_map(|&(k, n)| {
                let p = MESH_ROTATIONS.map(|rot| placed_with(h, c.owner, n, Some((pivot, rot))));
                Some((k, [p[0]?, p[1]?, p[2]?, p[3]?]))
            })
            .collect();
        mesh.rotation = Some(rotated);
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
    let motion = |name: &str, clip: Option<&legacy::Motion>, speed: f32| {
        let moves = nodes
            .iter()
            .filter_map(|&(k, n)| {
                clip.is_none_or(|clip| moves_mount(h, a.owner, n, clip))
                    .then_some(k)
            })
            .collect();
        MeshClip {
            name: name.into(),
            timing: clip.map(|c| (c.clip.last / speed, speed)),
            moves,
        }
    };
    if auto && default.1 != 0 {
        let clip = resolve(default.0, default.1);
        let name = clip.map_or_else(
            || format!("m_Animation{:?}", default),
            |c| c.clip.name.clone(),
        );
        mesh.automatic = Some(motion(&name, clip, 1.));
    }
    // 26AAEE4, 26AC268, 26AB4DC: key -> name -> valid clip on this Animation.
    let rows = c.data.get("_animations").and_then(|v| {
        for row in v.elements()? {
            let key = row.get("animKey")?.typed("string")?.string()?;
            let name = row.get("animName")?.typed("string")?.string()?;
            let speed = f32::from_bits(row.bits("speed")?);
            let clip = clips
                .iter()
                .flatten()
                .copied()
                .find(|c| c.clip.name == name);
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
fn moves_mount(h: &Hierarchy<'_>, root: usize, node: usize, clip: &legacy::Motion) -> bool {
    let mut chain = Vec::new();
    for n in h.chain(node) {
        chain.push(n);
        if n == root {
            let mut path = String::new();
            return chain.into_iter().rev().any(|i| {
                if i != root {
                    if !path.is_empty() {
                        path.push('/');
                    }
                    path.push_str(h.nodes[i].name);
                }
                clip.moves(&path, &h.nodes[i], i == node)
            });
        }
    }
    false
}
