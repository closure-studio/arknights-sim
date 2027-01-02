//! Immutable part of the pooled physics objects. `Hierarchy` already follows Transform and component order.
use super::{AssetKind, Graph, Hierarchy, Kind, Result, common::short, modes};
use crate::engine::Shape;
use crate::entity::Frame;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Collider {
    Circle,
    Box,
    Capsule,
}

#[derive(Debug)]
pub(crate) struct Node {
    pub parent: Option<usize>,
    pub end: usize,
    pub active: bool,
    pub layer: i32,
    /// A rigidbody below the unit root, including one on a skill or module.
    pub body: Option<i64>,
    pub colliders: Vec<(i64, Collider, bool, bool)>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Rest {
    Static,
    StartAsleep,
    Idle(f32),
}

#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub rest: Vec<(Option<i64>, Rest)>,
    /// Simulated static nodes below a movable root, and whether their parent turns.
    pub static_children: Vec<(usize, bool)>,
    pub key: Arc<str>,
    pub preload: u8,
    pub shadow: bool,
    pub effect_transform: bool,
    pub nodes: Vec<Node>,
    pub children_first: Vec<usize>,
    pub paths: BTreeMap<i64, usize>,
    pub modes: Vec<usize>,
    pub talents: Vec<usize>,
    pub skills: Vec<(i64, bool)>,
    pub auras: Vec<usize>,
    pub lite: Vec<i64>,
    pub boxes: Vec<i64>,
    pub solid: Option<i64>,
    pub solid_abilities: Vec<i64>,
    pub shapes: BTreeMap<i64, (bool, [Shape; 4])>,
    /// Of a projectile: every circle that is on, whoever uses it, before its object places and scales it.
    pub circles: Vec<(Shape, Frame)>,
}

#[cfg(test)]
pub(crate) fn enemy_tree(key: &str) -> Arc<Tree> {
    super::shipped::LEVEL_INPUTS
        .tree(&super::Log::default(), AssetKind::Enemy, key)
        .unwrap()
}

/// Of a projectile whose object `off` is not active.
#[cfg(test)]
pub(crate) fn projectile_tree_without(key: &str, off: &str) -> Arc<Tree> {
    use super::{Log, Seen, hierarchy, shipped::LEVEL_INPUTS};
    let (p, kind) = (&*LEVEL_INPUTS, AssetKind::Projectile);
    let log = Log::default();
    let loaded = p.load(&log, kind, key).unwrap().unwrap();
    let seen = Seen::default();
    let file = &p.entry(kind, key).unwrap().file;
    let mut h = hierarchy(file, &loaded.value, &p.schema, &seen).unwrap();
    let node = h.nodes.iter_mut().find(|n| n.name == off).unwrap();
    assert!(std::mem::replace(&mut node.active, false));
    Tree::read(p, &h, key, kind, None).unwrap()
}

#[test]
fn a_projectile_child_box_may_swap_axes_but_not_project_a_diagonal() {
    use super::{Log, Seen, hierarchy, shipped::LEVEL_INPUTS};
    let p = &*LEVEL_INPUTS;
    for key in [
        "projectile_chr_bobb_s2_up",
        "projectile_chr_bobb_s2_up_graphic",
        "projectile_chr_bobb_s2_up_logic",
    ] {
        let kind = AssetKind::Projectile;
        let log = Log::default();
        let loaded = p.load(&log, kind, key).unwrap().unwrap();
        let (_, shapes) = loaded.tree.shapes.values().next().unwrap();
        let Shape::Box { size: (w, h), .. } = shapes[0] else {
            panic!()
        };
        assert!((w - 3.).abs() < crate::math::EPS && (h - 1.).abs() < crate::math::EPS);
        let seen = Seen::default();
        let file = &p.entry(kind, key).unwrap().file;
        let mut hierarchy = hierarchy(file, &loaded.value, &p.schema, &seen).unwrap();
        let angle = std::f32::consts::FRAC_PI_8;
        hierarchy.nodes[1].rotation = [0, 0, angle.sin().to_bits(), angle.cos().to_bits()];
        let err = Tree::read(p, &hierarchy, key, kind, None).unwrap_err();
        assert!(format!("{err:?}").contains("m_LocalRotation"));
    }
}

#[test]
fn real_check_inherits_aura_awake() {
    let tree = enemy_tree("enemy_5508_hrgyfsh");
    // One AuraAbility and three AuraAbilityRealCheck, each with a circle on its own object.
    assert_eq!(tree.auras.len(), 4);
    for &node in &tree.auras {
        assert_eq!(tree.nodes[node].colliders[0].1, Collider::Circle);
        assert!(tree.paths.values().filter(|&&n| n == node).count() >= 2);
    }
}

#[test]
fn a0_shadow_pptr_is_local_to_the_bundle_not_the_prefab() {
    use super::{Log, shipped::LEVEL_INPUTS};
    let (kind, key) = (AssetKind::Token, "trap_221_ftshad");
    let p = &*LEVEL_INPUTS;
    assert!(p.tree(&Log::default(), kind, key).unwrap().shadow);
    let mut other = super::PrefabData::open(std::path::Path::new("data/prefabs")).unwrap();
    other
        .records
        .get_mut(&kind)
        .unwrap()
        .get_mut("trap_400_xbfarm")
        .unwrap()
        .bundle = None;
    let why = Log::load(|log| other.tree(log, kind, key)).unwrap_err();
    assert!(
        why.to_string()
            .contains("_shadow: reference [0,-8463216380206801184]"),
        "{why}"
    );
}

impl super::PrefabData {
    // FileID 0 addresses the serialized bundle. Do not recursively initialize sibling records.
    fn sibling_shadow(&self, kind: AssetKind, key: &str, id: i64) -> Result<bool> {
        let Some(bundle) = self.entry(kind, key).and_then(|r| r.bundle.as_ref()) else {
            return Ok(false);
        };
        for (name, record) in &self.records[&kind] {
            if name.as_ref() == key || record.bundle.as_ref() != Some(bundle) {
                continue;
            }
            let log = super::Log::default();
            let (_, value) = record
                .contents(&log)
                .map_err(|_| log.failures().remove(0))?;
            let seen = super::Seen::default();
            let objects =
                super::Objects::read(&super::plain(&record.file, &value), &self.schema, &seen)?;
            if let Some(&i) = objects.ids.get(&id) {
                return Ok(objects.list[i].name == "Torappu.Battle.ShadowController");
            }
        }
        Ok(false)
    }
}

impl Tree {
    pub(super) fn read(
        prefabs: &super::PrefabData,
        h: &Hierarchy<'_>,
        key: &str,
        kind: AssetKind,
        graph: Option<&Graph>,
    ) -> Result<Arc<Self>> {
        // CreateSkill 29FD140 and AttachEquipIfNot 29FDF30 start with empty pools.
        let preload = match kind {
            AssetKind::Enemy | AssetKind::Projectile | AssetKind::DynamicAbility => 10, // 9ECFD08
            AssetKind::Character | AssetKind::Token => 1, // 2B7DD04, 9ED4F28
            AssetKind::Skill | AssetKind::Module => 0,
            _ => return Ok(Arc::default()),
        };
        let mut tree = Self {
            key: key.into(),
            preload,
            ..Self::default()
        };
        if kind == AssetKind::Projectile {
            tree.circles = super::search::circles(h);
        }
        if kind == AssetKind::Enemy {
            if let Some(solid) = super::enemy::solid_collider(h) {
                tree.solid = Some(solid.id);
                tree.solid_abilities = h
                    .components
                    .values()
                    .filter(|c| c.owner == solid.owner && modes::is_ability(c))
                    .map(|c| c.id)
                    .collect();
            }
        }
        let mut bodies = vec![None; h.nodes.len()];
        for c in h.components.values() {
            // Unit.get_effectTransform 2BC5890 returns this exact Transform.
            if c.owner == 0 && c.data.declares("_effectTransform") {
                tree.effect_transform = c
                    .data
                    .get("_effectTransform")?
                    .component(h, "Transform", |t| t.name == "Transform")?
                    .is_some();
            }
            // 2BC5C64: the referenced controller, not any ShadowController under the unit.
            if c.owner == 0 && c.data.declares("_shadow") {
                let shadow = c.data.get("_shadow")?;
                tree.shadow = match shadow.pointer()? {
                    (0, id) if id != 0 && !h.ids.contains_key(&id) => {
                        if !prefabs.sibling_shadow(kind, key, id)? {
                            return Err(shadow.broken(super::ReferenceProblem::Missing));
                        }
                        true
                    }
                    (0, _) => shadow
                        .component(h, "ShadowController", |c| {
                            c.name == "Torappu.Battle.ShadowController"
                        })?
                        .is_some(),
                    (1.., id) if id != 0 => true,
                    _ => return Err(shadow.field.shape("a ShadowController reference or null")),
                };
            }
            if let Kind::Rigidbody2D(r) = &c.kind {
                let root = c.owner == 0
                    && matches!(
                        kind,
                        AssetKind::Character | AssetKind::Token | AssetKind::Enemy
                    );
                let id = (!root).then_some(c.id);
                bodies[c.owner] = Some((id, r.simulated));
                if r.kind == 2
                    && r.simulated
                    && matches!(kind, AssetKind::Enemy | AssetKind::DynamicAbility)
                    && !root
                {
                    let turns = h.nodes[c.owner]
                        .parent
                        .is_some_and(|p| super::search::fixture_placement(h, p).0);
                    tree.static_children.push((c.owner, turns));
                }
                // 57DCD8; DoAttach 30701B8 sets an aura's own moving body to NeverSleep.
                let aura = h
                    .components
                    .values()
                    .any(|a| a.owner == c.owner && a.data.declares("_ignoreOwnerFakeDeath"));
                let rest = match (r.kind, r.sleeping) {
                    (2, _) => Rest::Static,
                    (_, 0) => continue,
                    _ if aura => continue,
                    (_, 2) => Rest::StartAsleep,
                    _ => Rest::Idle(0.),
                };
                tree.rest.push((id, rest));
            }
        }
        for i in 1..bodies.len() {
            if bodies[i].is_none() {
                bodies[i] = h.nodes[i].parent.and_then(|p| bodies[p]);
            }
        }
        let mut nodes: Vec<_> = h
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| Node {
                parent: n.parent,
                end: i + 1,
                active: n.active,
                layer: n.layer,
                body: bodies[i].and_then(|b| b.0),
                colliders: vec![],
            })
            .collect();
        for c in h.components.values() {
            let shape = match c.kind {
                Kind::CircleCollider2D { .. } => Collider::Circle,
                Kind::BoxCollider2D { .. } => Collider::Box,
                Kind::CapsuleCollider2D { .. } => Collider::Capsule,
                _ => {
                    if kind == AssetKind::Module && c.data.declares("_overwriteTalentKey") {
                        tree.talents.push(c.owner);
                        tree.paths.insert(c.id, c.owner);
                        continue;
                    }
                    if kind == AssetKind::Projectile
                        && c.data.declares("_onlyCheckHitWhenReachTarget")
                    {
                        tree.paths.insert(c.id, c.owner);
                        continue;
                    }
                    let name = short(c.name);
                    // Only AuraAbility and its subclasses inherit this field and Awake (3071D04).
                    if c.data.declares("_ignoreOwnerFakeDeath") {
                        tree.auras.push(c.owner);
                    } else if !modes::is_range(c.name) {
                        continue;
                    }
                    tree.paths.insert(c.id, c.owner);
                    match name {
                        // Those that add boxes of their own, 2AA81BC and 3078F70 among them.
                        "AutoLoadBoxRange"
                        | "ConstBoxRange"
                        | "Act38sideCustomBoxRange"
                        | "FoamSpreadRange"
                        | "CharacterSharedTileAuraAbility" => tree.boxes.push(c.id),
                        "LiteCircleRange" => tree.lite.push(c.id),
                        _ => {}
                    }
                    continue;
                }
            };
            if bodies[c.owner].is_none_or(|(_, simulated)| simulated) {
                if let Some(own) = super::search::shape(c, true) {
                    let (turns, shapes) = if kind == AssetKind::Projectile {
                        let (frame, _) = h.frame(c.owner, 0, |_| None);
                        if shape == Collider::Box && !super::search::parallel(&frame) {
                            let transform = h
                                .components
                                .values()
                                .find(|t| t.owner == c.owner && t.name == "Transform")
                                .unwrap();
                            return Err(crate::read::Failure::Refused {
                                file: transform.data.field.file.into(),
                                path: format!("{}.m_LocalRotation", transform.data.field.path),
                                rule: crate::read::Rule::Scope(
                                    "require projectile box axes parallel to the projectile axes after projection",
                                ),
                            });
                        }
                        (false, [own.in_frame(frame); 4])
                    } else {
                        let (turns, frames) = super::search::fixture_placement(h, c.owner);
                        (
                            turns,
                            frames.map_or([own; 4], |f| (*f).map(|(frame, _)| own.in_frame(frame))),
                        )
                    };
                    tree.shapes.insert(c.id, (turns, shapes));
                }
                nodes[c.owner].colliders.push((
                    c.id,
                    shape,
                    c.data.flag("m_Enabled")? != 0,
                    !super::enemy::is_solid(c),
                ));
            }
        }
        if tree.boxes.is_empty() && nodes.iter().all(|n| n.colliders.is_empty()) {
            return Ok(Arc::new(Self {
                key: tree.key,
                preload,
                circles: tree.circles,
                ..Self::default()
            }));
        }
        if let Some(graph) = graph {
            let mut add = |path| {
                let node = h.components[&h.ids[&path]].owner;
                tree.paths.insert(path, node);
                node
            };
            tree.modes = graph.modes.iter().map(|m| add(m.path_id)).collect();
            tree.talents = graph.talents.iter().map(|t| add(t.path_id)).collect();
            for s in &graph.enemy_skills {
                add(s.path_id);
                let skill = &h.components[&h.ids[&s.path_id]];
                let parents = skill.data.flag("_checkParentActive")? != 0;
                tree.skills.push((s.path_id, parents));
            }
        }
        for i in (0..nodes.len()).rev() {
            if let Some(parent) = nodes[i].parent {
                nodes[parent].end = nodes[parent].end.max(nodes[i].end);
            }
        }
        // A subtree is contiguous; at equal ends visit the deepest child first (1A8328).
        tree.children_first = (0..nodes.len()).collect();
        tree.children_first
            .sort_unstable_by_key(|&i| (nodes[i].end, std::cmp::Reverse(i)));
        tree.nodes = nodes;
        Ok(Arc::new(tree))
    }
}
