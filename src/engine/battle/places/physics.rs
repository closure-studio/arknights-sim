//! Feed current shapes to the broad phase once per step. Queries only invalidate changed fixtures.
use super::order::{Message, Pose, Proxy};
use super::{Body, Fixture, InstanceId, Object, Place};
use crate::engine::{BattleController, ObjectPtr, Range, Shape, turned_up};
use crate::entity::{PartPath, PartRef, Toucher};
use crate::math::{EPS, Vec2};
use crate::stage::prefab::colliders::{Collider, Node};

impl Object {
    fn shifted(&self, node: &Node, direction: u8, mut at: [f32; 3]) -> [f32; 3] {
        for (&(n, turns), &offset) in self.tree.static_children.iter().zip(&self.offsets) {
            if self.tree.nodes[n].body == node.body {
                let (x, y) = turned_up(offset, if turns { (4 - direction) % 4 } else { 0 });
                at[0] += x;
                at[1] += y;
                break;
            }
        }
        at
    }
    fn live_fixtures(&self, node: usize) -> impl Iterator<Item = (Place, &Node, &Fixture)> {
        self.tree.nodes.get(node).into_iter().flat_map(move |n| {
            (node..n.end).flat_map(move |i| {
                self.fixtures[i]
                    .iter()
                    .filter_map(move |f| Some((f.place?, &self.tree.nodes[i], f)))
            })
        })
    }
}

impl Body {
    fn fixtures(
        &self,
        path: PartPath,
    ) -> impl Iterator<Item = (Place, Option<PartPath>, i32, bool)> {
        self.objects()
            .find(|o| o.owns(path))
            .into_iter()
            .flat_map(move |obj| {
                let n = obj.tree.paths[&path.id];
                let parent = obj.tree.nodes[n]
                    .parent
                    .and_then(|i| obj.tree.nodes[i].body);
                obj.live_fixtures(n).map(move |(p, node, _)| {
                    (p, obj.child(node.body), node.layer, node.body == parent)
                })
            })
    }
}

impl super::Places {
    // Unity 561E18–30, 561DA4–DD4: static children write their old world pose after the root.
    pub(in crate::engine) fn write_back(
        &mut self,
        id: InstanceId,
        before: Vec2,
        after: Vec2,
        direction: u8,
    ) {
        let Some(body) = self.bodies.get_mut(&id) else {
            return;
        };
        let objects =
            std::iter::once(&mut body.main).chain(body.dynamics.iter_mut().map(|d| &mut d.2));
        for obj in objects {
            for (i, &(n, turns)) in obj.tree.static_children.iter().enumerate() {
                if obj.live(n) {
                    let d = if turns { direction } else { 0 };
                    let (x, y) = turned_up(obj.offsets[i], (4 - d) % 4);
                    obj.offsets[i] = turned_up((before.0 + x - after.0, before.1 + y - after.1), d);
                }
            }
        }
    }
    pub(in crate::engine::battle) fn range_root(
        &self,
        id: InstanceId,
        path: PartPath,
        direction: u8,
        at: [f32; 3],
    ) -> [f32; 3] {
        if let Some(body) = self.bodies.get(&id) {
            for obj in body.objects() {
                if !obj.offsets.is_empty() && obj.owns(path) {
                    let node = &obj.tree.nodes[obj.tree.paths[&path.id]];
                    return obj.shifted(node, direction, at);
                }
            }
        }
        at
    }
    /// The live colliders below this component that its own rigidbody carries.
    fn carried(&self, id: InstanceId, path: PartPath) -> Vec<Place> {
        let body = &self.bodies[&id];
        let own = body.objects().find(|o| o.owns(path)).map(|o| {
            let node = o.tree.paths[&path.id];
            o.child(o.tree.nodes[node].body)
        });
        let all = body.fixtures(path);
        all.filter(|f| Some(f.1) == own).map(|f| f.0).collect()
    }
    pub(in crate::engine::battle) fn map(&mut self, map: &crate::stage::map::TileMap) {
        use crate::entity::ObstacleKey;
        let (u, v) = map.anchor();
        self.stack.order().anchor = (u, v);
        let mut add = |key, center, size| {
            let index = self.stack.take().index;
            self.stack
                .order()
                .wall(index, key, Shape::Box { center, size });
        };
        // Map.ImportData 296A668/740/824. Baked scene component order is not exported.
        for (i, (x, y), [(a, b), (c, d)]) in map.walls() {
            add(
                ObstacleKey::Wall(i),
                (x - u + (a + c) * 0.5, y - v + (b + d) * 0.5),
                (c - a, d - b),
            );
        }
        for (i, (center, size)) in map.border().into_iter().enumerate() {
            add(ObstacleKey::Border(i), center, size);
        }
    }
    pub(in crate::engine::battle) fn reshape(
        &mut self,
        id: InstanceId,
        range: &Range,
        direction: u8,
    ) {
        if let Some(body) = self.bodies.get(&id) {
            for ((p, ..), shape) in body.fixtures(range.path()).zip(range.projected(direction)) {
                self.stack
                    .order()
                    .reshape(p.index, shape, range.projectile.is_some());
            }
        }
    }
}

impl BattleController {
    /// GetComponent<BoxCollider2D>: all behaviours on this object share the same fixture.
    pub(crate) fn set_shot_box(&mut self, me: PartRef, center: Vec2, size: Vec2, enabled: bool) {
        let id = me.projectile;
        let node = self.shot(id).data.shape_nodes[me.index];
        let places = &mut self.places;
        let obj = &mut places.bodies.get_mut(&id).unwrap().main;
        let live = obj.live(node);
        let fixture = obj.fixtures[node]
            .iter_mut()
            .find(|f| f.kind == Collider::Box)
            .expect("checked projectile box");
        let shape = Shape::Box { center, size };
        fixture.shape = Some(shape);
        fixture.enabled = enabled;
        fixture.trigger = true;
        fixture.sync(&mut places.stack, live);
        if let Some(p) = fixture.place {
            places.stack.order().reshape(p.index, shape, true);
        }
        self.dispatch_contacts();
    }

    /// Some(empty) means disabled: do not fall back to the serialized box.
    pub(crate) fn shot_box(&self, me: PartRef) -> Option<&[Shape]> {
        let node = self.shot(me.projectile).data.shape_nodes[me.index];
        let fixture = self
            .places
            .bodies
            .get(&me.projectile)?
            .main
            .fixtures
            .get(node)?
            .first()?;
        let shape = fixture.shape.as_ref()?;
        Some(if fixture.place.is_some() {
            std::slice::from_ref(shape)
        } else {
            &[]
        })
    }

    fn range_pose(&self, id: InstanceId, range: &Range) -> Pose {
        Pose {
            at: self.range_position(id, range),
            facing: turned_up((1., 0.), (4 - self.range_direction(range)) % 4),
            tilt: (1., 1.),
            slant: 0.,
        }
    }
    fn shot_pose(&self, id: InstanceId) -> Pose {
        let shot = self.shot(id);
        let (across, slant) = shot.across;
        Pose {
            at: shot.position,
            facing: shot.facing,
            tilt: (across, shot.tilt),
            slant,
        }
    }
    pub(crate) fn moved_colliders(&mut self, id: InstanceId) {
        let dirty = &mut self.places.stack.order().dirty;
        if !dirty.contains(&id) {
            dirty.push(id);
        }
    }
    // SyncTransforms 561264: compare against the pose of the fixture, not against the last setter.
    pub(crate) fn sync_colliders(&self) {
        let mut order = self.places.stack.order.lock().unwrap();
        let mut dirty = std::mem::take(&mut order.dirty);
        for id in dirty.drain(..) {
            if !self.places.bodies.contains_key(&id) {
                continue;
            }
            if self.is_projectile(id) {
                if self.shot(id).data.has_body {
                    continue;
                }
                let pose = self.shot_pose(id);
                for (p, _, _) in self.places.bodies[&id].main.live_fixtures(0) {
                    if order.changed(p.index, pose) {
                        order.rebuild(p.index, None);
                    }
                }
            } else {
                for i in 0..self.unit(id).ranges.len() {
                    let r = self.ranges.get(&self.unit(id).ranges[i]);
                    let pose = self.range_pose(id, r);
                    let path = r.path();
                    for (p, body, ..) in self.places.bodies[&id].fixtures(path) {
                        if body.is_none() && order.turned(p.index, pose) {
                            order.rebuild(p.index, Some((id, None)));
                        }
                    }
                }
            }
        }
        order.dirty = dirty;
    }
    // SafeBounds 2A99D1C reads bounds only for an active box. Circles read the transform.
    pub(in crate::engine::battle) fn sync_bounds(&self, range: &Range, shape: &Shape) {
        if matches!(shape, Shape::Box { .. })
            && range
                .owner
                .lock(self)
                .and_then(|id| self.places.bodies.get(&id))
                .is_some_and(|body| body.fixtures(range.path()).next().is_some())
        {
            self.sync_colliders();
        }
    }
    /// How each shape of the range is asked at a place: Collider2D.bounds of a box that is off, or whose object
    /// is, is just the point of its object (Unity 56FBC8, 56FCC8), and 2A9AB60 does not ask whether it is on.
    pub(in crate::engine::battle) fn asked(&self, range: &Range, direction: u8) -> Vec<Shape> {
        let path = range.path();
        let id = range.projectile.or_else(|| range.owner.lock(self));
        let boxes = id
            .and_then(|id| {
                self.places
                    .bodies
                    .get(&id)?
                    .objects()
                    .find(|o| o.owns(path))
            })
            .map(|o| o.fixtures[o.tree.paths[&path.id]].iter())
            .into_iter()
            .flatten()
            .filter(|f| f.kind == Collider::Box && (range.loaded.is_none() || f.source == path.id));
        let mut off = boxes.map(|f| f.place.is_none());
        let ask = |shape| match shape {
            Shape::Box { .. } if off.next() == Some(true) => Shape::Box {
                center: (0., 0.),
                size: (0., 0.),
            },
            shape => shape,
        };
        range.projected(direction).map(ask).collect()
    }
    pub(in crate::engine::battle) fn sync_search(&self, range: &Range, at: Vec2) {
        self.sync_colliders();
        let Some(id) = range.owner.lock(self) else {
            return;
        };
        let [x, y, z] = self.range_position(id, range);
        if (at.0 - x).abs() <= EPS && (at.1 - y).abs() <= EPS && z.abs() <= EPS {
            return;
        }
        // 2AB0548/5B8: the query moves to z=0. Restoring it before Step finds no contacts to destroy.
        if let Some(body) = self.places.bodies.get(&id) {
            // A body on the range itself moves with the query; one above it does not.
            let mut order = self.places.stack.order.lock().unwrap();
            for (p, child, _, on_parent) in body.fixtures(range.path()) {
                if on_parent {
                    order.rebuild(p.index, Some((id, child)));
                }
            }
        }
    }
    // 273C2A8 → 49FD074: disabling the colliders sends just their exits after UID reset.
    pub(in crate::engine) fn recycle_colliders(&mut self, id: InstanceId, old: ObjectPtr) {
        let first = self.places.stack.order().messages.len();
        self.places.recycle(id);
        let exits = self.places.stack.order().messages.split_off(first);
        self.deliver_messages(exits, Some((old, id)));
    }
    pub(in crate::engine::battle) fn contact_messages(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.places.stack.order().messages)
    }
    fn put_range(&self, order: &mut super::order::Order, id: InstanceId, body: &Body, r: &Range) {
        if r.shapes.is_empty() {
            return;
        }
        let pose = self.range_pose(id, r);
        let shapes = r.projected(self.range_direction(r));
        for ((p, child, layer, _), shape) in body.fixtures(r.path()).zip(shapes) {
            order.put(
                p.index,
                Proxy {
                    body: Some((id, child)),
                    layer,
                    pose,
                    shape,
                    target: None,
                },
            );
        }
    }
    // 307027C → Unity 56FA0C/58CCEC: create the proxy before the next tick can move its body.
    pub(in crate::engine::battle) fn activate_range(&self, id: InstanceId, r: &Range) {
        if let Some(body) = self.places.bodies.get(&id) {
            self.put_range(&mut self.places.stack.order.lock().unwrap(), id, body, r);
        }
    }
    pub(in crate::engine) fn prepare_colliders(&mut self) {
        self.sync_colliders();
        let mut order = std::mem::take(self.places.stack.order());
        for (id, unit) in self.units() {
            let Some(body) = self.places.bodies.get(&id) else {
                continue;
            };
            if let Some((root, shape)) = self.places.root_collider(id) {
                order.put(
                    root.index,
                    Proxy {
                        body: Some((id, None)),
                        layer: unit.root_layer,
                        target: Some(ObjectPtr::new(self, id)),
                        pose: Pose {
                            at: self.root_position(id),
                            facing: (1., 0.),
                            tilt: (1., 1.),
                            slant: 0.,
                        },
                        shape,
                    },
                );
            }
            for r in &unit.ranges {
                self.put_range(&mut order, id, body, self.ranges.get(r));
            }
            // A live fixture need not belong to a registered range (e.g. an unused selector).
            for object in body.objects() {
                for (p, node, f) in object.live_fixtures(0) {
                    if order.seen(p.index) || Some(f.source) == object.tree.solid {
                        continue;
                    }
                    let Some(&(turns, shapes)) = object.tree.shapes.get(&f.source) else {
                        continue;
                    };
                    let d = if turns { unit.direction } else { 0 };
                    let pose = Pose {
                        at: object.shifted(node, unit.direction, self.root_position(id)),
                        facing: turned_up((1., 0.), (4 - d) % 4),
                        tilt: (1., 1.),
                        slant: 0.,
                    };
                    let body = Some((id, object.child(node.body)));
                    if node.body.is_none() && order.turned(p.index, pose) {
                        order.rebuild(p.index, body);
                    }
                    order.put(
                        p.index,
                        Proxy {
                            body,
                            layer: node.layer,
                            pose,
                            shape: shapes[d as usize],
                            target: None,
                        },
                    );
                }
            }
        }
        for id in self.projectile_ids() {
            let Some(body) = self.places.bodies.get(&id) else {
                continue;
            };
            let pose = self.shot_pose(id);
            let rigid = self.shot(id).data.has_body.then_some((id, None));
            for (p, node, f) in body.main.live_fixtures(0) {
                if let Some((_, shapes)) = body.main.tree.shapes.get(&f.source) {
                    order.put(
                        p.index,
                        Proxy {
                            body: rigid,
                            layer: node.layer,
                            pose,
                            shape: f.shape.unwrap_or(shapes[0]).tilted(pose.tilt, pose.slant),
                            target: None,
                        },
                    );
                }
            }
            for (_, r) in &self.shot(id).ranges {
                let r = self.ranges.get(r);
                for ((p, _, layer, _), shape) in body.fixtures(r.path()).zip(r.mounted(0)) {
                    order.put_shot_shape(
                        p.index,
                        Proxy {
                            body: rigid,
                            layer,
                            pose,
                            shape: shape.tilted(pose.tilt, pose.slant),
                            target: None,
                        },
                    );
                }
            }
        }
        for watch in &self.contacts {
            let owner = &watch.owner;
            let (places, mut shapes, pose, body, layer, serial) = match owner {
                Toucher::Aura(a, r) => {
                    let Some(id) = self.ability(a).owner.lock(self) else {
                        continue;
                    };
                    if !self.unit_object_active(id) {
                        continue;
                    }
                    let r = self.ranges.get(r);
                    (
                        self.places.colliders(id, r.path()),
                        r.projected(self.range_direction(r)).collect(),
                        self.range_pose(id, r),
                        Some((id, Some(r.path()))),
                        12,
                        watch.index,
                    )
                }
                Toucher::Part(me) => {
                    let id = me.projectile;
                    if self.instance_uid(id) == 0 || !self.borned(id) {
                        continue;
                    }
                    let data = &self.shot(id).data;
                    (
                        self.places.part(id, data.shape_nodes[me.index]),
                        self.shot_box(*me)
                            .map_or_else(|| self.part_colliders(*me), <[_]>::to_vec),
                        self.shot_pose(id),
                        data.has_body.then_some((id, None)),
                        14,
                        self.instance_uid(id),
                    )
                }
            };
            if let Some(r) = watch.range() {
                let range = self.ranges.get(r);
                range.include_pending(&mut shapes, self.range_direction(range));
            }
            // Unity also tells the object of a rigidbody of the contacts of colliders below it, such as the boxes of
            // the selector there that the trigger of the mode uses.
            if let Some((id, Some(path))) = body.filter(|_| matches!(owner, Toucher::Aura(..))) {
                let others = places.iter().skip(shapes.len());
                let carried = self.places.carried(id, path);
                for p in others.filter(|p| carried.contains(p)) {
                    order.listen(p.index, owner.clone(), serial);
                }
            }
            for (j, shape) in shapes.into_iter().enumerate() {
                let p = if let Some(p) = places.get(j) {
                    *p
                } else {
                    // Shapes installed by code have no serialized fixture. Give them the same lifecycle.
                    order
                        .extra
                        .iter()
                        .find(|(o, s, k, _)| o == owner && *s == serial && *k == j)
                        .map(|e| e.3)
                        .unwrap_or_else(|| {
                            let p = self.places.stack.take();
                            order.created();
                            order.extra.push((owner.clone(), serial, j, p));
                            p
                        })
                };
                let proxy = Proxy {
                    body,
                    layer,
                    pose,
                    shape: shape.tilted(pose.tilt, pose.slant),
                    target: None,
                };
                order.watch(p.index, proxy, owner.clone(), serial);
            }
        }
        for i in (0..order.extra.len()).rev() {
            if !order.seen(order.extra[i].3.index) {
                self.places.stack.free.push(order.extra.swap_remove(i).3);
            }
        }
        *self.places.stack.order() = order;
    }
    pub(in crate::engine::battle) fn finish_colliders(&mut self, dt: f32) {
        let mut order = std::mem::take(self.places.stack.order());
        for (id, enemy) in self.enemies() {
            if enemy.solid().is_none() {
                continue;
            }
            let Some(body) = self.places.bodies.get(&id) else {
                continue;
            };
            if let Some((p, ..)) = body
                .main
                .live_fixtures(0)
                .find(|(_, _, f)| Some(f.source) == body.main.tree.solid)
            {
                order.solid(p.index, id, enemy);
            }
        }
        // Sensor poses still precede Solve; take the solid manifolds from the solver itself.
        order.collide();
        for (id, enemy) in self.enemies() {
            if let Some(root) = self.places.root(id) {
                order.synchronize(id, root.index, enemy.map_position());
            }
        }
        order.finish(dt);
        *self.places.stack.order() = order;
    }
}
