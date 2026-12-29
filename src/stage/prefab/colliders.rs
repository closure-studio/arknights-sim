//! Immutable part of the pooled physics objects. `Hierarchy` already follows Transform and component order.
use super::{AssetKind, Graph, Hierarchy, Kind, Result, common::short, modes};
use crate::engine::Shape;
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
    pub colliders: Vec<(i64, Collider, bool)>,
}

#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub key: Arc<str>,
    pub preload: u8,
    pub nodes: Vec<Node>,
    pub children_first: Vec<usize>,
    pub paths: BTreeMap<i64, usize>,
    pub modes: Vec<usize>,
    pub talents: Vec<usize>,
    pub skills: Vec<(i64, bool)>,
    pub auras: Vec<usize>,
    pub lite: Vec<i64>,
    pub boxes: Vec<i64>,
    pub shot_shapes: BTreeMap<i64, Shape>,
}

#[test]
fn real_check_inherits_aura_awake() {
    let data = super::PrefabData::open(std::path::Path::new("prefab_data")).unwrap();
    let tree = data
        .tree(
            &super::Log::default(),
            AssetKind::Enemy,
            "enemy_5508_hrgyfsh",
        )
        .unwrap();
    // One AuraAbility and three AuraAbilityRealCheck, each with a circle on its own object.
    assert_eq!(tree.auras.len(), 4);
    for &node in &tree.auras {
        assert_eq!(tree.nodes[node].colliders[0].1, Collider::Circle);
        assert!(tree.paths.values().filter(|&&n| n == node).count() >= 2);
    }
}

impl Tree {
    pub(super) fn read(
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
        let mut bodies = vec![None; h.nodes.len()];
        for c in h.components.values() {
            if let Kind::Rigidbody2D(r) = &c.kind {
                let root = c.owner == 0
                    && matches!(
                        kind,
                        AssetKind::Character | AssetKind::Token | AssetKind::Enemy
                    );
                bodies[c.owner] = Some(((!root).then_some(c.id), r.simulated));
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
                    let name = short(c.name);
                    // Only AuraAbility and its subclasses inherit this field and Awake (3071D04).
                    if c.data.declares("_ignoreOwnerFakeDeath") {
                        tree.auras.push(c.owner);
                    } else if !modes::is_range(c.name) {
                        continue;
                    }
                    tree.paths.insert(c.id, c.owner);
                    match name {
                        "AutoLoadBoxRange" | "ConstBoxRange" => tree.boxes.push(c.id),
                        "LiteCircleRange" => tree.lite.push(c.id),
                        _ => {}
                    }
                    continue;
                }
            };
            if bodies[c.owner].is_none_or(|(_, simulated)| simulated) {
                if kind == AssetKind::Projectile {
                    let mut at = (0., 0.);
                    let mut scale = 1.;
                    for n in h.chain(c.owner).take_while(|&n| n != 0) {
                        let node = &h.nodes[n];
                        let s = f32::from_bits(node.scale[0]);
                        at.0 = at.0 * s + f32::from_bits(node.position[0]);
                        at.1 = at.1 * s + f32::from_bits(node.position[1]);
                        scale *= s;
                    }
                    if let Some(own) = super::search::shape(c, at, scale, true) {
                        tree.shot_shapes.insert(c.id, own);
                    }
                }
                nodes[c.owner]
                    .colliders
                    .push((c.id, shape, c.data.flag("m_Enabled")? != 0));
            }
        }
        if tree.boxes.is_empty() && nodes.iter().all(|n| n.colliders.is_empty()) {
            return Ok(Arc::new(Self {
                key: tree.key,
                preload,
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
