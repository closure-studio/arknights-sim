//! Fixture lifetimes and their relative Box2D leaf numbers. A leaf and its parent are recycled together.
mod order;
mod physics;
use super::InstanceId;
use crate::entity::{AbilityRef, EnemySkillSpec, PartPath};
use crate::stage::prefab::colliders::{Collider, Tree};
pub(super) use order::{Change, Message};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

#[cfg(test)]
mod tests;

/// Ordering uses only the index. Rebuilding even on the same index creates a different fixture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Place {
    pub index: usize,
    generation: u64,
}

#[derive(Default)]
struct Stack {
    next: usize,
    free: Vec<Place>,
    // Even a read-only target check can synchronize transforms. Clones must keep independent worlds.
    order: Mutex<order::Order>,
}

impl Clone for Stack {
    fn clone(&self) -> Self {
        Self {
            next: self.next,
            free: self.free.clone(),
            order: Mutex::new(self.order.lock().unwrap().clone()),
        }
    }
}

impl Stack {
    fn order(&mut self) -> &mut order::Order {
        self.order.get_mut().unwrap()
    }
    fn take(&mut self) -> Place {
        self.order().created();
        if let Some(mut slot) = self.free.pop() {
            slot.generation += 1;
            return slot;
        }
        let index = self.next;
        self.next += 1;
        Place {
            index,
            generation: 0,
        }
    }
}

#[derive(Clone)]
struct Fixture {
    kind: Collider,
    source: i64,
    enabled: bool,
    trigger: bool,
    shape: Option<crate::engine::Shape>,
    /// The auras that switch it: it is in their m_colliders.
    held: Vec<i64>,
    place: Option<Place>,
}

impl Fixture {
    fn sync(&mut self, stack: &mut Stack, live: bool) {
        if self.enabled && live {
            self.place.get_or_insert_with(|| {
                let p = stack.take();
                if !self.trigger {
                    stack.order().non_trigger(p.index);
                }
                p
            });
        } else {
            self.release(stack, true);
        }
    }
    fn release(&mut self, stack: &mut Stack, send_exit: bool) {
        if let Some(place) = self.place.take() {
            stack.order().remove(place.index, send_exit);
            stack.free.push(place);
        }
    }
}

#[derive(Clone)]
struct Object {
    tree: Arc<Tree>,
    module: Option<usize>,
    active: Vec<bool>,
    fixtures: Vec<Vec<Fixture>>,
    loaded: BTreeMap<i64, Arc<str>>,
    /// Local translations left by physics, retained with this object in its pool.
    offsets: Vec<crate::math::Vec2>,
}

impl Object {
    fn new(tree: &Arc<Tree>) -> Self {
        let active = tree.nodes.iter().map(|n| n.active).collect();
        let fixtures = tree
            .nodes
            .iter()
            .map(|n| {
                n.colliders
                    .iter()
                    .map(|&(source, kind, enabled, trigger)| Fixture {
                        kind,
                        source,
                        enabled,
                        trigger,
                        shape: None,
                        held: Vec::new(),
                        place: None,
                    })
                    .collect()
            })
            .collect();
        Self {
            tree: tree.clone(),
            module: None,
            active,
            fixtures,
            loaded: BTreeMap::new(),
            offsets: vec![(0., 0.); tree.static_children.len()],
        }
    }
    fn owns(&self, path: PartPath) -> bool {
        self.module == path.module && self.tree.paths.contains_key(&path.id)
    }
    fn child(&self, path: Option<i64>) -> Option<PartPath> {
        path.map(|id| PartPath {
            id,
            module: self.module,
        })
    }
    fn live(&self, n: usize) -> bool {
        std::iter::successors(Some(n), |&i| self.tree.nodes[i].parent).all(|i| self.active[i])
    }
    fn set(&mut self, stack: &mut Stack, node: usize, on: bool) {
        if self.active.get(node).copied() == Some(!on) {
            self.active[node] = on;
            let below = node..self.tree.nodes[node].end;
            for &i in &self.tree.children_first {
                if below.contains(&i) {
                    let live = self.live(i);
                    for c in &mut self.fixtures[i] {
                        c.sync(stack, live);
                    }
                }
            }
        }
    }
    fn enable(
        &mut self,
        stack: &mut Stack,
        node: usize,
        on: bool,
        matches: impl Fn(&Fixture) -> bool,
    ) {
        for i in node..self.tree.nodes[node].end {
            let live = self.live(i);
            for c in &mut self.fixtures[i] {
                if matches(c) {
                    c.enabled = on;
                    c.sync(stack, live);
                }
            }
        }
    }
    fn path(&mut self, stack: &mut Stack, path: i64, on: bool) {
        if let Some(&node) = self.tree.paths.get(&path) {
            self.set(stack, node, on);
        }
    }
    fn mode(&mut self, stack: &mut Stack, index: usize, on: bool) {
        if let Some(&n) = self.tree.modes.get(index) {
            self.set(stack, n, on);
        }
    }
    fn solid(&mut self, stack: &mut Stack, on: bool) {
        if let Some(path) = self.tree.solid {
            self.enable(stack, 0, on, |c| c.source == path);
        }
    }
    // FetchCollidersByRangeId 2A942E8. Unchanged boxes survive both assignment and recycling.
    fn load(
        &mut self,
        stack: &mut Stack,
        owner: InstanceId,
        path: i64,
        id: Option<&Arc<str>>,
        count: usize,
    ) {
        let node = self.tree.paths[&path];
        if self.tree.lite.contains(&path) {
            self.enable(stack, node, false, |c| c.kind == Collider::Circle);
        }
        let Some(id) = id else { return };
        if !self.tree.boxes.contains(&path) || self.loaded.get(&path) == Some(id) {
            return;
        }
        if self.loaded.insert(path, id.clone()).is_some() {
            self.fixtures[node].retain_mut(|c| {
                if c.source != path {
                    return true;
                }
                // DestroyImmediate (2A93DEC) removes the pair without an Exit callback.
                c.release(stack, false);
                false
            });
        }
        self.enable(stack, node, false, |_| true);
        let live = self.live(node);
        // FetchCollidersByRangeId 2A94550: the setters on new live boxes rebuild them.
        if live && count > 0 {
            stack
                .order()
                .stir(Some((owner, self.child(self.tree.nodes[node].body))));
        }
        for _ in 0..count {
            let mut c = Fixture {
                kind: Collider::Box,
                source: path,
                enabled: true,
                trigger: true, // 2A94550
                shape: None,
                held: Vec::new(),
                place: None,
            };
            c.sync(stack, live);
            self.fixtures[node].push(c);
        }
    }
    fn under(&self, node: usize) -> impl Iterator<Item = &Fixture> {
        self.tree
            .nodes
            .get(node)
            .into_iter()
            .flat_map(move |n| self.fixtures[node..n.end].iter().flatten())
    }
}

#[derive(Clone, Default)]
struct Pool {
    unused: u8,
    spare: Vec<Object>,
}

#[derive(Clone)]
struct Body {
    main: Object,
    modules: Vec<Object>,
    skill: Option<Object>,
    dynamics: Vec<(AbilityRef, Option<usize>, Object)>,
}

impl Body {
    fn objects(&self) -> impl Iterator<Item = &Object> {
        std::iter::once(&self.main)
            .chain(&self.modules)
            .chain(&self.skill)
            .chain(self.dynamics.iter().map(|d| &d.2))
    }
    fn object(&mut self, path: PartPath) -> Option<&mut Object> {
        std::iter::once(&mut self.main)
            .chain(&mut self.modules)
            .chain(&mut self.skill)
            .chain(self.dynamics.iter_mut().map(|d| &mut d.2))
            .find(|o| o.owns(path))
    }
}

#[derive(Clone, Default)]
pub(in crate::engine) struct Places {
    stack: Stack,
    pools: BTreeMap<Arc<str>, Pool>,
    bodies: HashMap<InstanceId, Body>,
}

impl Places {
    // 49FC444. Materialize unused preloads lazily: their Awake happened before the scene existed.
    fn take(&mut self, tree: &Arc<Tree>, only_unbalanced: bool) -> Object {
        let pool = self.pools.entry(tree.key.clone()).or_insert_with(|| Pool {
            unused: tree.preload,
            spare: vec![],
        });
        let stack = &mut self.stack;
        let mut obj = if let Some(mut obj) = pool.spare.pop() {
            obj.set(stack, 0, true);
            obj
        } else {
            let mut obj = Object::new(tree);
            if tree.nodes.is_empty() {
                return obj;
            }
            let fresh = pool.unused == 0;
            if fresh {
                // Instantiate processes enabled components by signed path id, not Transform order.
                let live: Vec<_> = (0..tree.nodes.len()).filter(|&i| obj.live(i)).collect();
                let mut fixtures: Vec<_> = obj
                    .fixtures
                    .iter_mut()
                    .enumerate()
                    .filter(|(i, _)| live.binary_search(i).is_ok())
                    .flat_map(|(_, row)| row)
                    .collect();
                fixtures.sort_unstable_by_key(|c| c.source);
                for c in fixtures {
                    c.sync(stack, true);
                }
            } else {
                pool.unused -= 1;
                obj.active[0] = false;
            }
            for &n in &tree.auras {
                obj.enable(stack, n, false, |_| true);
            }
            obj.set(stack, 0, true);
            // Enemy._InitPhysics (2B8CA90) resets only the switchable solid on first activation.
            if only_unbalanced {
                obj.solid(stack, false);
            }
            obj
        };
        for &n in &tree.modes {
            obj.set(stack, n, false);
        }
        obj
    }
    fn give(&mut self, mut obj: Object) {
        obj.set(&mut self.stack, 0, false);
        self.pools.get_mut(&obj.tree.key).unwrap().spare.push(obj);
    }
    pub(in crate::engine) fn allocate(
        &mut self,
        id: InstanceId,
        tree: &Arc<Tree>,
        modules: &[Arc<Tree>],
        skill: Option<&Arc<Tree>>,
        only_unbalanced: bool,
    ) {
        let main = self.take(tree, only_unbalanced);
        // Character._AssignData 2B5FCBC/CF0; OnRecycle 2B68788 reverses these groups.
        let modules = modules
            .iter()
            .enumerate()
            .map(|(i, tree)| {
                let mut obj = self.take(tree, false);
                obj.module = Some(i);
                obj
            })
            .collect();
        let skill = skill.map(|s| self.take(s, false));
        self.bodies.insert(
            id,
            Body {
                main,
                modules,
                skill,
                dynamics: vec![],
            },
        );
        for obj in self.bodies[&id].objects() {
            self.stack.order().register(id, obj);
        }
    }
    pub(in crate::engine) fn recycle(&mut self, id: InstanceId) {
        if let Some(body) = self.bodies.remove(&id) {
            for obj in body.objects() {
                self.stack.order().unregister(id, obj);
            }
            if let Some(skill) = body.skill {
                self.give(skill);
            }
            for obj in body.modules {
                self.give(obj);
            }
            for (_, _, obj) in body.dynamics {
                self.give(obj);
            }
            self.give(body.main);
        }
    }
    pub(super) fn dynamic(
        &mut self,
        id: InstanceId,
        tree: &Arc<Tree>,
        a: AbilityRef,
        mode: Option<usize>,
    ) {
        let mut obj = self.take(tree, false);
        let body = self.bodies.get_mut(&id).unwrap();
        if let Some(&n) = mode.and_then(|m| body.main.tree.modes.get(m)) {
            obj.set(&mut self.stack, 0, body.main.live(n));
        }
        self.stack.order().register(id, &obj);
        body.dynamics.push((a, mode, obj));
    }
    pub(super) fn remove_dynamic(&mut self, id: InstanceId, a: &AbilityRef) {
        let Some(body) = self.bodies.get_mut(&id) else {
            return;
        };
        if let Some(i) = body.dynamics.iter().position(|d| &d.0 == a) {
            let (_, _, obj) = body.dynamics.remove(i);
            self.stack.order().unregister(id, &obj);
            self.give(obj);
        }
    }
    pub(super) fn mode(&mut self, id: InstanceId, i: usize, on: bool) {
        let Some(body) = self.bodies.get_mut(&id) else {
            return;
        };
        for (_, mode, obj) in &mut body.dynamics {
            if *mode == Some(i) {
                obj.set(&mut self.stack, 0, on);
            }
        }
        body.main.mode(&mut self.stack, i, on);
    }
    pub(super) fn node(&mut self, id: InstanceId, path: PartPath, on: bool) {
        if let Some(obj) = self.bodies.get_mut(&id).and_then(|b| b.object(path)) {
            obj.path(&mut self.stack, path.id, on);
        }
    }
    pub(super) fn assign_talents(&mut self, id: InstanceId) {
        let body = self.bodies.get_mut(&id).unwrap();
        for obj in std::iter::once(&mut body.main).chain(&mut body.modules) {
            for &n in &obj.tree.clone().talents {
                obj.set(&mut self.stack, n, false);
            }
        }
    }
    pub(super) fn assign_skills(&mut self, id: InstanceId, skills: &[Arc<EnemySkillSpec>]) {
        let obj = &mut self.bodies.get_mut(&id).unwrap().main;
        for &(path, parents) in &obj.tree.clone().skills {
            let node = obj.tree.paths[&path];
            let selected = skills.iter().any(|s| s.path == path);
            // AssignData forces on (27AB8D4); an absent skill gets an ordinary disable.
            if selected || !parents || obj.live(node) {
                obj.set(&mut self.stack, node, selected);
            }
        }
    }
    pub(super) fn show(&mut self, id: InstanceId, on: bool) {
        if let Some(body) = self.bodies.get_mut(&id) {
            for (_, _, obj) in &mut body.dynamics {
                obj.set(&mut self.stack, 0, on);
            }
            body.main.set(&mut self.stack, 0, on);
        }
    }
    pub(in crate::engine) fn solid(&mut self, id: InstanceId, on: bool) {
        if let Some(body) = self.bodies.get_mut(&id) {
            body.main.solid(&mut self.stack, on);
        }
    }
    pub(super) fn load(
        &mut self,
        id: InstanceId,
        path: PartPath,
        key: Option<&Arc<str>>,
        count: usize,
    ) {
        if let Some(obj) = self.bodies.get_mut(&id).and_then(|b| b.object(path)) {
            obj.load(&mut self.stack, id, path.id, key, count);
        }
    }
    /// To `collect` is AuraAbility.DoSetData 306FF98: GetComponentsInChildren takes what the object itself has even
    /// when it is off, and passes over a child that is switched off itself (libunity 3491B4). What a selector
    /// below loads later is not among it.
    pub(super) fn aura(&mut self, id: InstanceId, path: PartPath, on: bool, collect: bool) {
        let Some(obj) = self.bodies.get_mut(&id).and_then(|b| b.object(path)) else {
            return;
        };
        let path = path.id;
        let node = obj.tree.paths[&path];
        for i in node..obj.tree.nodes[node].end {
            let live = obj.live(i);
            let mut below = std::iter::successors(Some(i), |&n| obj.tree.nodes[n].parent)
                .take_while(|&n| n != node);
            let found = below.all(|n| obj.active[n]);
            for c in &mut obj.fixtures[i] {
                if collect {
                    c.held.retain(|&by| by != path);
                    if found {
                        c.held.push(path);
                    }
                }
                if !c.held.contains(&path) {
                    continue;
                }
                // DoAttach 3070254 switches each off before it switches it on.
                if !collect {
                    c.sync(&mut self.stack, false);
                }
                c.enabled = on;
                c.sync(&mut self.stack, live);
            }
        }
    }
    // 2B8A050, 2B6E8C0: both enemies and operators retire the old root contacts.
    pub(super) fn reactivate_root(&mut self, id: InstanceId) {
        if let Some(c) = self
            .bodies
            .get_mut(&id)
            .and_then(|b| b.main.fixtures.first_mut())
            .and_then(|row| row.first_mut())
            .filter(|c| c.place.is_some())
        {
            c.sync(&mut self.stack, false);
            c.sync(&mut self.stack, true);
        }
    }
    // 2B8C910/2B69150: GetComponent<Collider2D>(), not GetComponent<CircleCollider2D>().
    pub(super) fn root_collider(&self, id: InstanceId) -> Option<(Place, crate::engine::Shape)> {
        let main = &self.bodies.get(&id)?.main;
        let fixture = main.fixtures.first()?.first()?;
        Some((fixture.place?, main.tree.shapes.get(&fixture.source)?.1[0]))
    }
    pub(super) fn root(&self, id: InstanceId) -> Option<Place> {
        self.root_collider(id).map(|(place, _)| place)
    }
    pub(super) fn install_boxes(
        &mut self,
        owner: &crate::entity::Toucher,
        serial: u32,
        slots: std::ops::Range<usize>,
    ) {
        for slot in slots {
            let place = self.stack.take();
            let extra = &mut self.stack.order().extra;
            extra.push((owner.clone(), serial, slot, place));
        }
    }
    // 3149DE8: disabling a pending box exits its pairs; survivors keep their actual places.
    pub(super) fn retire_boxes(&mut self, owner: &crate::entity::Toucher, first: usize, n: usize) {
        let stack = &mut self.stack;
        let order = stack.order.get_mut().unwrap();
        for slot in first..first + n {
            if let Some(i) = order
                .extra
                .iter()
                .position(|(o, _, j, _)| o == owner && *j == slot)
            {
                let place = order.extra.swap_remove(i).3;
                order.remove(place.index, true);
                stack.free.push(place);
            }
        }
        for (o, _, slot, _) in &mut order.extra {
            if o == owner && *slot >= first + n {
                *slot -= n;
            }
        }
    }
    pub(super) fn part(&self, id: InstanceId, node: usize) -> Vec<Place> {
        self.bodies
            .get(&id)
            .into_iter()
            .flat_map(|b| b.main.under(node))
            .filter_map(|c| c.place)
            .collect()
    }
    pub(super) fn colliders(&self, id: InstanceId, path: PartPath) -> Vec<Place> {
        let Some(body) = self.bodies.get(&id) else {
            return vec![];
        };
        let Some(obj) = body.objects().find(|o| o.owns(path)) else {
            return vec![];
        };
        obj.under(obj.tree.paths[&path.id])
            .filter_map(|c| c.place)
            .collect()
    }
}
