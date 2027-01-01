//! Box2D's contact array and Unity's trigger table have independent orders.
use super::{Object, Place};
use crate::engine::{InstanceId, ObjectPtr, Shape};
use crate::entity::{Bounds, ObstacleKey, SKIN, Toucher, layers_meet};
use crate::math::{EPS, Vec2, within};
use crate::stage::prefab::colliders::Rest;
use std::collections::{BTreeMap, HashMap};

type BodyId = (InstanceId, Option<crate::entity::PartPath>);
type Key = [usize; 2];

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Pose {
    pub at: [f32; 3],
    pub facing: Vec2,
    pub tilt: Vec2,
    /// How far its x axis goes up beside that, seen from `facing`.
    pub slant: f32,
}

impl Pose {
    pub fn changed(self, other: Self) -> bool {
        self.at
            .into_iter()
            .zip(other.at)
            .any(|(a, b)| (a - b).abs() > EPS)
            || (self.facing.0 - other.facing.0).abs() > EPS
            || (self.facing.1 - other.facing.1).abs() > EPS
            || (self.tilt.0 - other.tilt.0).abs() > EPS
            || (self.tilt.1 - other.tilt.1).abs() > EPS
            || (self.slant - other.slant).abs() > EPS
    }
}

#[derive(Clone, Copy)]
pub(super) struct Proxy {
    pub pose: Pose,
    pub shape: Shape,
    pub layer: i32,
    // None is the static ground. A child rigidbody is distinct from its unit.
    pub body: Option<BodyId>,
    pub target: Option<ObjectPtr>,
}

impl Proxy {
    // 2A9BC6C: a range resizes the shot's existing circle, not its serialized offset.
    fn shot_shape(self, shape: Shape) -> Shape {
        match (self.shape, shape) {
            (Shape::Circle { center, .. }, Shape::Circle { radius, .. }) => {
                Shape::Circle { center, radius }
            }
            _ => shape,
        }
    }
    fn center(&self) -> Vec2 {
        let (x, y) = match self.shape {
            Shape::Circle { center, .. } | Shape::Box { center, .. } => center,
        };
        let (c, s) = self.pose.facing;
        (
            self.pose.at[0] + (x * c - y * s),
            self.pose.at[1] + (x * s + y * c),
        )
    }
    fn bounds(mut self, anchor: Vec2) -> Bounds {
        // MoveProxy 5855D4 compares world-space f32 bounds, not map coordinates.
        self.pose.at[0] += anchor.0;
        self.pose.at[1] += anchor.1;
        let (x, y) = self.center();
        let (w, h) = match self.shape {
            Shape::Circle { radius, .. } => (radius, radius),
            Shape::Box { size: (w, h), .. } => {
                let ((c, s), k) = (self.pose.facing, self.slope());
                (
                    ((c - s * k).abs() * w + s.abs() * h) * 0.5 + SKIN,
                    ((s + c * k).abs() * w + c.abs() * h) * 0.5 + SKIN,
                )
            }
        };
        Bounds {
            lower: (x - w, y - h),
            upper: (x + w, y + h),
        }
    }
    /// By how much its box rises along its width.
    fn slope(&self) -> f32 {
        if self.pose.slant == 0. || self.pose.tilt.0 == 0. {
            return 0.;
        }
        self.pose.slant / self.pose.tilt.0
    }
    /// 5736D8: a box gets no shape if fewer than three corners are left.
    fn is_flat(&self) -> bool {
        let Shape::Box { size: (w, h), .. } = self.shape else {
            return false;
        };
        let k = self.slope();
        w <= 0. || w * w * (1. + k * k) < WELD || h * h < WELD
    }
    /// BoxCollider2D 579EC4: its corners by the x and y rows of the matrix (579F54-579FA4), against the clock, and
    /// its skin.
    fn hull(&self) -> (Vec<Vec2>, f32) {
        let (x, y) = self.center();
        let (w, h) = match self.shape {
            Shape::Circle { radius, .. } => return (vec![(x, y)], radius),
            Shape::Box { size: (w, h), .. } => (w * 0.5, h * 0.5),
        };
        let ((c, s), k) = (self.pose.facing, self.slope());
        let (a, b) = ((w * (c - s * k), w * (s + c * k)), (-s * h, c * h));
        let corners = [(1., -1.), (1., 1.), (-1., 1.), (-1., -1.)];
        let corners = corners.map(|(i, j)| (x + i * a.0 + j * b.0, y + i * a.1 + j * b.1));
        (corners.to_vec(), SKIN)
    }
    fn touches(&self, other: &Self) -> bool {
        if self.is_flat() || other.is_flat() {
            return false;
        }
        if let (Shape::Circle { radius: a, .. }, Shape::Circle { radius: b, .. }) =
            (self.shape, other.shape)
        {
            let (x, y) = (
                self.center().0 - other.center().0,
                self.center().1 - other.center().1,
            );
            return (x * x + y * y).sqrt() - (a + b) < 10. * f32::EPSILON;
        }
        if self.pose.slant != 0. || other.pose.slant != 0. {
            let ((a, near), (b, far)) = (self.hull(), other.hull());
            return gap(&a, &b) - (near + far) < 10. * f32::EPSILON;
        }
        // Prefer the box's frame, or the range's frame for two circles.
        if matches!(self.shape, Shape::Circle { .. })
            && (matches!(other.shape, Shape::Box { .. })
                || self.target.is_some() && other.target.is_none())
        {
            return other.touches(self);
        }
        let (x, y) = other.center();
        let (x, y) = (x - self.pose.at[0], y - self.pose.at[1]);
        let (c, s) = self.pose.facing;
        match other.shape {
            Shape::Circle { radius, .. } => {
                self.shape.touches((x * c + y * s, y * c - x * s), radius)
            }
            Shape::Box { size: (w, h), .. } => {
                let (a, b) = other.pose.facing;
                self.shape.meets_box(
                    (c * a + s * b, s * a - c * b),
                    (x * a + y * b, y * a - x * b),
                    (w * 0.5, h * 0.5),
                )
            }
        }
    }
}

/// b2PolygonShape.Set 58B02C and 5736D8 make one corner of two that are nearer than this (squared).
const WELD: f32 = 6.25e-6;

/// How far two convex shapes are apart (b2Distance 587738).
fn gap(a: &[Vec2], b: &[Vec2]) -> f32 {
    fn edges(of: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        let next = of.iter().cycle().skip(1);
        of.iter().zip(next).map(|(&from, &to)| (from, to))
    }
    let sub = |a: Vec2, b: Vec2| (a.0 - b.0, a.1 - b.1);
    let beside = |a: &[Vec2], b: &[Vec2]| {
        edges(a).any(|(from, to)| {
            let way = sub(to, from);
            let right = |&at: &Vec2| way.0 * (at.1 - from.1) - way.1 * (at.0 - from.0) < 0.;
            b.iter().all(right)
        })
    };
    if !beside(a, b) && !beside(b, a) {
        return 0.;
    }
    let least = |a: &[Vec2], b: &[Vec2]| {
        let mut least = f32::MAX;
        for &at in a {
            for (from, to) in edges(b) {
                let (way, own) = (sub(to, from), sub(at, from));
                let long = way.0 * way.0 + way.1 * way.1;
                let part = (own.0 * way.0 + own.1 * way.1) / long;
                let part = if long > 0. { part.clamp(0., 1.) } else { 0. };
                let (x, y) = (own.0 - part * way.0, own.1 - part * way.1);
                least = least.min((x * x + y * y).sqrt());
            }
        }
        least
    };
    least(a, b).min(least(b, a))
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::engine::battle) enum Change {
    Enter,
    Stay,
    Exit,
}

pub(in crate::engine::battle) type Message = (Toucher, u32, Option<ObjectPtr>, Change);

#[derive(Clone, Default)]
struct Leaf {
    proxy: Option<Proxy>,
    solid: Option<InstanceId>,
    non_trigger: bool,
    fat: Option<Bounds>,
    edges: Vec<usize>,
    listeners: Vec<(Toucher, u32)>,
    seen: bool,
    moved: bool,
}

#[derive(Clone, Copy)]
struct Contact {
    key: Key,
    serial: u64,
    touching: bool,
}

#[derive(Clone)]
struct Pair {
    key: Key,
    entering: bool,
    touching: bool,
}

#[derive(Clone, Copy)]
struct WallContact {
    key: Key,
    continuous: bool,
    touching: bool,
    late: bool,
}

#[derive(Clone, Default)]
pub(super) struct Order {
    map: BTreeMap<ObstacleKey, usize>,
    walls: Vec<WallContact>,
    pub anchor: Vec2,
    leaves: Vec<Leaf>,
    rest: HashMap<BodyId, Rest>,
    contacts: Vec<Contact>,
    serial: u64,
    pairs: Vec<Pair>,
    pair_index: HashMap<Key, usize>,
    new_fixture: bool,
    pub dirty: Vec<InstanceId>,
    pub messages: Vec<Message>,
    pub extra: Vec<(Toucher, u32, usize, Place)>,
}

impl crate::engine::BattleController {
    /// 2A9B254: waking a body that is still awake would restart its sleep timer.
    pub(crate) fn wake_sleeping_root(&mut self, id: InstanceId) {
        let Some(rest) = self.places.stack.order().rest.get_mut(&(id, None)) else {
            return;
        };
        if matches!(rest, Rest::StartAsleep) || matches!(rest, Rest::Idle(t) if *t >= 0.5) {
            *rest = Rest::Idle(0.);
        }
    }
}

impl Order {
    pub fn register(&mut self, id: InstanceId, obj: &Object) {
        for &(child, rest) in &obj.tree.rest {
            self.rest.insert((id, obj.child(child)), rest);
        }
    }
    pub fn unregister(&mut self, id: InstanceId, obj: &Object) {
        for &(child, _) in &obj.tree.rest {
            self.rest.remove(&(id, obj.child(child)));
        }
    }
    pub fn wall(&mut self, i: usize, key: ObstacleKey, shape: Shape) {
        self.map.insert(key, i);
        self.non_trigger(i);
        self.put(
            i,
            Proxy {
                pose: Pose {
                    at: [0.; 3],
                    facing: (1., 0.),
                    tilt: (1., 1.),
                    slant: 0.,
                },
                layer: if matches!(key, ObstacleKey::Border(_)) {
                    13
                } else {
                    8
                },
                shape,
                body: None,
                target: None,
            },
        );
    }
    pub fn non_trigger(&mut self, i: usize) {
        if i >= self.leaves.len() {
            self.leaves.resize_with(i + 1, Leaf::default);
        }
        self.leaves[i].non_trigger = true;
    }
    pub fn solid(&mut self, i: usize, id: InstanceId, enemy: &crate::entity::Enemy) {
        self.non_trigger(i);
        self.leaves[i].solid = Some(id);
        for (obstacle, touching, late) in enemy.forced.contacts.manifolds() {
            if let Some(&j) = self.map.get(&obstacle) {
                self.walls.push(WallContact {
                    key: [j, i],
                    continuous: enemy.body.continuous,
                    touching,
                    late,
                });
            }
        }
    }
    fn bodies(&self, key: Key) -> [Option<BodyId>; 2] {
        key.map(|i| {
            let leaf = &self.leaves[i];
            leaf.solid
                .map(|id| (id, None))
                .or_else(|| leaf.proxy.and_then(|p| p.body))
        })
    }
    fn stationary(&self, body: Option<BodyId>) -> bool {
        body.is_none_or(|b| matches!(self.rest.get(&b), Some(Rest::Static)))
    }
    fn awake(&self, key: Key) -> bool {
        self.bodies(key)
            .into_iter()
            .flatten()
            .any(|b| match self.rest.get(&b) {
                None => true,
                Some(Rest::Idle(t)) => *t < 0.5,
                _ => false,
            })
    }
    fn wake(&mut self, body: Option<BodyId>) {
        if let Some(Rest::Idle(t)) = body.and_then(|b| self.rest.get_mut(&b)) {
            *t = 0.;
        }
    }
    // 56F904/56F8C4: rebuilding one fixture wakes the neighbours of the entire body.
    pub fn stir(&mut self, body: Option<BodyId>) {
        for i in 0..self.contacts.len() {
            let [a, b] = self.bodies(self.contacts[i].key);
            if a == body {
                self.wake(b);
            }
            if b == body {
                self.wake(a);
            }
        }
        self.wake(body);
    }
    pub fn created(&mut self) {
        self.new_fixture = true;
    }
    pub fn put(&mut self, i: usize, mut proxy: Proxy) {
        if i >= self.leaves.len() {
            self.leaves.resize_with(i + 1, Leaf::default);
        }
        // 57DFB8–C8: a moved static rigidbody wakes every neighbour, unlike a bodyless fixture.
        if proxy.body.is_some()
            && self.leaves[i]
                .proxy
                .is_some_and(|p| p.pose.changed(proxy.pose))
        {
            if self.stationary(proxy.body) {
                self.stir(proxy.body);
            } else {
                self.wake(proxy.body);
            }
        }
        let leaf = &mut self.leaves[i];
        if !leaf.seen {
            leaf.listeners.clear();
        }
        leaf.seen = true;
        // Static colliders retain the transform of their last build, even over sub-epsilon moves.
        if proxy.body.is_none() && leaf.fat.is_some() {
            proxy.pose = leaf.proxy.unwrap().pose;
        }
        let old = leaf.proxy.replace(proxy);
        if leaf.fat.is_some() && old.is_some_and(|p| p.shape == proxy.shape && p.pose == proxy.pose)
        {
            return;
        }
        let tight = proxy.bounds(self.anchor);
        if !leaf.fat.is_some_and(|fat| fat.contains(&tight)) {
            leaf.fat = Some(tight.padded((0., 0.)));
            leaf.moved = true;
        }
    }
    pub fn put_shot_shape(&mut self, i: usize, mut proxy: Proxy) {
        if self.seen(i) {
            proxy.shape = self.leaves[i].proxy.unwrap().shot_shape(proxy.shape);
        }
        self.put(i, proxy);
    }
    pub fn watch(&mut self, i: usize, mut proxy: Proxy, owner: Toucher, index: u32) {
        if self.seen(i) {
            let known = self.leaves[i].proxy.unwrap();
            proxy.layer = known.layer;
            // AuraAbility requires its own Rigidbody2D (cs 221962), even when added at runtime.
            if !matches!(owner, Toucher::Aura(..)) || matches!(known.body, Some((_, Some(_)))) {
                proxy.body = known.body;
            }
        }
        match owner {
            Toucher::Part(_) => self.put_shot_shape(i, proxy),
            Toucher::Aura(..) => self.put(i, proxy),
        }
        self.leaves[i].listeners.push((owner, index));
    }
    /// One more listener to a collider that lies in this step already.
    pub fn listen(&mut self, i: usize, owner: Toucher, index: u32) {
        if self.seen(i) {
            self.leaves[i].listeners.push((owner, index));
        }
    }
    pub fn turned(&self, i: usize, pose: Pose) -> bool {
        self.leaves
            .get(i)
            .and_then(|l| l.proxy)
            .is_some_and(|p| p.pose.facing != pose.facing)
    }
    pub fn seen(&self, i: usize) -> bool {
        self.leaves.get(i).is_some_and(|l| l.seen)
    }
    pub fn changed(&self, i: usize, pose: Pose) -> bool {
        self.leaves
            .get(i)
            .and_then(|l| l.proxy)
            .is_none_or(|p| p.pose.changed(pose))
    }
    fn notify(&mut self, key: Key, change: Change) {
        for [a, b] in [key, [key[1], key[0]]] {
            let Some(other) = self.leaves[b].proxy else {
                continue;
            };
            if other.target.is_none() && !(other.layer == 13 && change == Change::Enter) {
                continue;
            }
            for (owner, index) in &self.leaves[a].listeners {
                // The two overlapping corner boxes belong to a single DeathArea.
                if other.target.is_none()
                    && self
                        .messages
                        .iter()
                        .any(|(o, s, t, _)| o == owner && s == index && t.is_none())
                {
                    continue;
                }
                if change != Change::Stay || matches!(owner, Toucher::Part(_)) {
                    self.messages
                        .push((owner.clone(), *index, other.target, change));
                }
            }
        }
    }
    // 571648/571BD4: a rebuilt contact that begins again keeps the existing record.
    fn set_touching(&mut self, key: Key, touching: bool) {
        if let Some(&i) = self.pair_index.get(&key) {
            self.pairs[i].touching = touching;
        } else if touching {
            self.pair_index.insert(key, self.pairs.len());
            self.pairs.push(Pair {
                key,
                entering: true,
                touching,
            });
        }
    }
    fn exit(&mut self, i: usize, send: bool) {
        let pair = self.pairs.swap_remove(i);
        self.pair_index.remove(&pair.key);
        if let Some(moved) = self.pairs.get(i) {
            self.pair_index.insert(moved.key, i);
        }
        if send {
            self.notify(pair.key, Change::Exit);
        }
    }
    // 58CAF0: the tail replaces the hole, but neither endpoint's creation order changes.
    fn kill(&mut self, i: usize) {
        let old = self.contacts.swap_remove(i);
        if old.touching {
            self.set_touching(old.key, false);
        }
        for j in old.key {
            self.leaves[j].edges.retain(|&slot| slot != i);
        }
        if let Some(moved) = self.contacts.get(i) {
            for &j in &moved.key {
                let edges = &mut self.leaves[j].edges;
                *edges
                    .iter_mut()
                    .find(|slot| **slot == self.contacts.len())
                    .unwrap() = i;
            }
        }
    }
    // 58CF94 walks the body edge list newest first. 56EEE4 preserves pair records on rebuild.
    fn unlink(&mut self, i: usize) {
        while let Some(&j) = self.leaves[i].edges.last() {
            self.kill(j);
        }
    }
    // 2AB0370/384: size and offset setters rebuild the fixture before the next query.
    pub fn reshape(&mut self, i: usize, shape: Shape, shot: bool) {
        let Some(old) = self.leaves.get(i).and_then(|l| l.proxy) else {
            return;
        };
        let shape = shape.tilted(old.pose.tilt, old.pose.slant);
        let shape = if shot { old.shot_shape(shape) } else { shape };
        let changed = match (old.shape, shape) {
            // 579E60, 56FB58 and 56E2E0 use different thresholds.
            (Shape::Box { center: a, size: s }, Shape::Box { center: b, size: t }) => {
                !within(a, b, EPS) || !within(s, t, EPS)
            }
            (
                Shape::Circle {
                    center: a,
                    radius: r,
                },
                Shape::Circle {
                    center: b,
                    radius: q,
                },
            ) => !within(a, b, EPS) || (r - q).abs() > 1e-6,
            _ => true,
        };
        if changed {
            self.rebuild(i, old.body);
        }
    }
    pub fn rebuild(&mut self, i: usize, body: Option<BodyId>) {
        self.stir(body);
        if self.leaves.get(i).is_some_and(|l| l.fat.is_some()) {
            self.unlink(i);
            self.leaves[i].fat = None;
            self.new_fixture = true;
        }
    }
    pub fn remove(&mut self, i: usize, send_exit: bool) {
        if self
            .leaves
            .get(i)
            .is_none_or(|l| l.proxy.is_none() && l.solid.is_none() && !l.non_trigger)
        {
            return;
        }
        self.unlink(i);
        let mut j = 0;
        while j < self.pairs.len() {
            if self.pairs[j].key.contains(&i) {
                self.exit(j, send_exit);
            } else {
                j += 1;
            }
        }
        self.leaves[i] = Leaf::default();
    }
    // UpdatePairs 58D708: only newly found pairs are sorted by proxy index.
    fn append(&mut self, end: bool) {
        let mut found = Vec::new();
        for wall in &self.walls {
            if !wall.continuous
                && (end || !wall.late)
                && !self.leaves[wall.key[1]]
                    .edges
                    .iter()
                    .any(|&i| self.contacts[i].key == wall.key)
            {
                found.push(wall.key);
            }
        }
        for (i, a) in self.leaves.iter().enumerate() {
            if !a.moved {
                continue;
            }
            let (Some(p), Some(f)) = (a.proxy, a.fat) else {
                continue;
            };
            let skip = if layers_meet(p.layer, 13) || layers_meet(p.layer, 8) {
                0
            } else {
                self.map.len()
            };
            for (j, b) in self.leaves.iter().enumerate().skip(skip) {
                if i == j || j < i && b.moved {
                    continue;
                }
                let (Some(q), Some(g)) = (b.proxy, b.fat) else {
                    continue;
                };
                if p.body == q.body
                    || !f.overlaps(&g)
                    || !layers_meet(p.layer, q.layer)
                    || self.stationary(p.body) && self.stationary(q.body)
                {
                    continue;
                }
                let key = [i.min(j), i.max(j)];
                if !a.edges.iter().any(|&edge| self.contacts[edge].key == key) {
                    found.push(key);
                }
            }
        }
        found.sort_unstable();
        for key in found {
            // 58DA94–BC: for a sensor contact the sensor itself must be on the static body.
            let [a, b] = self.bodies(key);
            let [solid_a, solid_b] = key.map(|i| self.leaves[i].non_trigger);
            if (solid_a && solid_b)
                || (!solid_a && self.stationary(a))
                || (!solid_b && self.stationary(b))
            {
                self.wake(a);
                self.wake(b);
            }
            for i in key {
                self.leaves[i].edges.push(self.contacts.len());
            }
            self.serial += 1;
            self.contacts.push(Contact {
                key,
                serial: self.serial,
                touching: false,
            });
        }
        for leaf in &mut self.leaves {
            leaf.moved = false;
        }
    }
    fn update(&mut self, i: usize) {
        let [a, b] = self.contacts[i].key;
        let touching = self.leaves[a]
            .proxy
            .unwrap()
            .touches(&self.leaves[b].proxy.unwrap());
        self.touch(i, touching);
    }
    fn touch(&mut self, i: usize, touching: bool) {
        let contact = &mut self.contacts[i];
        if contact.touching != touching {
            contact.touching = touching;
            let key = contact.key;
            self.set_touching(key, touching);
        }
    }
    pub fn collide(&mut self) {
        for i in self.map.len()..self.leaves.len() {
            if !self.leaves[i].seen && self.leaves[i].proxy.is_some() {
                self.remove(i, true);
            }
        }
        // 58FD60/58D570: Collide sees the poses before Solve.
        if std::mem::take(&mut self.new_fixture) {
            self.append(false);
        }
        let mut i = 0;
        while i < self.contacts.len() {
            if !self.awake(self.contacts[i].key) {
                i += 1;
                continue;
            }
            let [a, b] = self.contacts[i].key;
            if self.leaves[b].solid.is_some() {
                if let Some(wall) = self.walls.iter().find(|w| w.key == [a, b]) {
                    self.touch(i, wall.touching);
                    i += 1;
                } else {
                    self.kill(i);
                }
                continue;
            }
            if !self.leaves[a]
                .fat
                .unwrap()
                .overlaps(&self.leaves[b].fat.unwrap())
            {
                self.kill(i);
                continue;
            }
            self.update(i);
            i += 1;
        }
    }
    // 58D27C: only motion in Solve sweeps the fixture and extends its fat box along the displacement.
    pub fn synchronize(&mut self, id: InstanceId, root: usize, (x, y): Vec2) {
        let Some(p) = self.leaves.get(root).and_then(|l| l.proxy) else {
            return;
        };
        let [a, b, _] = p.pose.at;
        let (u, v) = self.anchor;
        let motion = ((x + u) - (a + u), (y + v) - (b + v));
        if motion == (0., 0.) {
            return;
        }
        for leaf in &mut self.leaves {
            let Some(p) = &mut leaf.proxy else { continue };
            if p.body != Some((id, None)) {
                continue;
            }
            let before = p.bounds(self.anchor);
            p.pose.at[0] = x + (p.pose.at[0] - a);
            p.pose.at[1] = y + (p.pose.at[1] - b);
            let swept = before.joined(p.bounds(self.anchor));
            if !leaf.fat.unwrap().contains(&swept) {
                leaf.fat = Some(swept.padded(motion));
                leaf.moved = true;
            }
        }
    }
    pub fn finish(&mut self, dt: f32) {
        // 58E24C: sensors do not join islands. The fixed f32 step reaches 0.5 on tick 16.
        for rest in self.rest.values_mut() {
            match rest {
                Rest::Idle(t) if *t < 0.5 => *t += dt,
                Rest::StartAsleep => *rest = Rest::Idle(0.5),
                _ => {}
            }
        }
        self.append(true);
        // 58D988: continuous solids have their own array in the solver, but share Unity's pair table.
        for pair in &mut self.pairs {
            if self.leaves[pair.key[1]].solid.is_some() {
                pair.touching = false;
            }
        }
        for i in 0..self.walls.len() {
            let wall = self.walls[i];
            if wall.touching {
                self.set_touching(wall.key, true);
            }
        }
        self.walls.clear();
        // 58FEB0: the world list is newest first, independent of holes in the contact array.
        let mut world: Vec<_> = (0..self.contacts.len()).collect();
        world.sort_unstable_by_key(|&i| std::cmp::Reverse(self.contacts[i].serial));
        for i in world {
            let key = self.contacts[i].key;
            if self.leaves[key[1]].solid.is_none()
                && key.iter().any(|&i| !self.leaves[i].non_trigger)
                && self.awake(key)
            {
                self.update(i);
            }
        }
        // 56F020: process the record that filled an exit's hole before advancing.
        let mut i = 0;
        while i < self.pairs.len() {
            let pair = &mut self.pairs[i];
            let (key, enter, touch) = (pair.key, std::mem::take(&mut pair.entering), pair.touching);
            if enter {
                self.notify(key, Change::Enter);
            }
            if !touch {
                self.exit(i, true);
            } else {
                if !enter && self.awake(key) {
                    self.notify(key, Change::Stay);
                }
                i += 1;
            }
        }
        for l in &mut self.leaves {
            l.seen = false;
        }
    }
}

#[test]
fn resting_range_is_offset_but_its_search_is_not_even_at_zero_height() {
    use super::super::{
        ability_tests::input,
        side_tests::{DATA, start},
        skill_tests::{only, run_to},
    };
    use crate::stage::Run;
    let mut setup = input(&[("char_402_tuye", 1, (1, 2), 1)]);
    let m = &mut setup.squad[0];
    (m.phase, m.skill, m.skill_level) = (2, 0, 1);
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 1);
    let id = only(&b);
    b.character_mut(id).height = 0.;
    b.enter_contacts();
    let path = b.places.bodies[&id].skill.as_ref().unwrap().tree.boxes[0].into();
    let range = b
        .unit(id)
        .ranges
        .iter()
        .find(|r| b.ranges.get(r).path() == path)
        .unwrap()
        .clone();
    let i = b.places.colliders(id, path)[0].index;
    let (x, y) = b.ability_position(id);
    let proxy = b.places.stack.order().leaves[i].proxy.unwrap();
    assert_eq!(proxy.center().0 - x, 3.5);
    let target = |ahead| Proxy {
        pose: Pose {
            at: [x + ahead, y, 0.],
            ..proxy.pose
        },
        shape: Shape::Circle {
            center: (0., 0.),
            radius: 0.1,
        },
        ..proxy
    };
    assert!(proxy.touches(&target(5.)));
    assert!(!proxy.touches(&target(1.)));
    for origin in [false, true] {
        assert!(b.point_in_range(&range, (x + 5., y), origin));
        assert!(!b.point_in_range(&range, (x + 1., y), origin));
    }
    let tiles = b.find_tiles_in_range(&range, (x, y));
    assert!(tiles.iter().any(|t| t.center() == (x + 1., y)));
    assert!(!tiles.iter().any(|t| t.center() == (x + 5., y)));
    let selector = b.mode_selector(id).unwrap();
    b.search_geometry(&selector, &range, (x, y)).unwrap();
    assert!(b.places.stack.order().leaves[i].fat.is_none());
}

#[test]
fn a_bounds_check_syncs_a_pending_turn_before_the_next_step() {
    let (mut b, id) = super::super::ability_component_tests::owner();
    let selector = b.mode_selector(id).unwrap();
    let r = b.selector(&selector).range.clone().unwrap();
    let i = b.places.colliders(id, b.ranges.get(&r).path())[0].index;
    // 27B0660 raises the buff event before 27C4314 tells the attack-tile listener.
    super::super::modifier_tests::does(
        &mut b,
        id,
        crate::engine::BuffEvent::DirectionChanged,
        move |b, _| {
            assert!(b.places.stack.order().leaves[i].fat.is_some());
            for origin in [false, true] {
                let mut fork = b.clone();
                fork.point_in_range(&r, (2., 2.), origin);
                assert!(fork.places.stack.order().leaves[i].fat.is_none());
                assert!(b.places.stack.order().leaves[i].fat.is_some());
            }
        },
    );
    b.enter_contacts();
    b.set_direction(id, (b.unit(id).direction + 1) % 4);
    assert!(b.places.stack.order().leaves[i].fat.is_none());
}

#[test]
fn finding_tiles_at_another_position_rebuilds_the_boxes() {
    let (mut b, id) = super::super::ability_component_tests::owner();
    let selector = b.mode_selector(id).unwrap();
    let r = b.selector(&selector).range.clone().unwrap();
    let i = b.places.colliders(id, b.ranges.get(&r).path())[0].index;
    b.enter_contacts();
    b.find_tiles_in_range(&r, (3., 2.));
    assert!(b.places.stack.order().leaves[i].fat.is_none());
}

#[test]
fn a_physical_search_rebuilds_an_unwatched_range_only_out_of_pose() {
    let (mut b, id) = super::super::ability_component_tests::owner();
    let selector = b.mode_selector(id).unwrap();
    let r = b.selector(&selector).range.clone().unwrap();
    let path = b.ranges.get(&r).path();
    let [x, y, z] = b.root_position(id);
    assert_eq!(z, 0.);
    b.enter_contacts();
    let places = b.places.colliders(id, path);
    let i = places[0].index;
    // A real operator's RangeChanged listener would already have queried these boxes.
    b.unit_mut(id).dummy = true;
    let direction = b.unit(id).direction;
    b.set_direction(id, (direction + 1) % 4);
    b.set_direction(id, direction);
    b.search_range(&selector, (x, y)).unwrap();
    assert!(b.places.stack.order().leaves[i].fat.is_some());
    b.search_range(&selector, (x + 1., y)).unwrap();
    assert!(b.places.stack.order().leaves[i].fat.is_none());
    assert_eq!(places, b.places.colliders(id, path));
    b.enter_contacts();
    assert!(b.places.stack.order().leaves[i].fat.is_some());
    b.set_direction(id, (direction + 1) % 4);
    assert!(b.places.stack.order().leaves[i].fat.is_some());
    b.sync_colliders();
    assert!(b.places.stack.order().leaves[i].fat.is_none());
}

#[test]
fn extending_a_box_rebuilds_it_as_soon_as_its_size_changes() {
    use super::super::{
        ability_tests::load,
        side_tests::start,
        skill_tests::{only, run_to},
    };
    use crate::engine::Fp;
    let mut run = load("main_01-01", &[("char_345_folnic", 1, (2, 6), 3)]);
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 1);
    let id = only(&b);
    let range = b.unit(id).ranges[0].clone();
    let path = b.ranges.get(&range).path();
    let places = b.places.colliders(id, path);
    let i = places[0].index;
    b.extend_range(&range, Fp::from_float(0.1), false);
    assert!(b.places.stack.order().leaves[i].fat.is_some());
    b.extend_range(&range, Fp::from(2), false);
    assert!(b.places.stack.order().leaves[i].fat.is_none());
    assert_eq!(b.places.colliders(id, path), places);
}

/// CircleRange.UpdateExtend 2A9B880 writes the radius of the collider (2A9B9EC), whoever carries the range.
#[test]
fn extending_the_circle_of_a_projectile_rebuilds_it_and_not_the_tiles_of_its_source() {
    use super::super::projectile_rule_tests::{field, fire_at};
    use crate::{
        engine::{BattleController, Fp},
        entity::{Aim, ProjectileData},
        stage::{AssetKind, prefab::shipped::Shipped},
        trace::Event,
    };
    let key = "projectile_enemy_cadejo_blink";
    let mut own = Shipped::open();
    own.set(
        AssetKind::Projectile,
        key,
        ("CircleRange", "_extendable"),
        serde_json::json!(1),
    );
    // An edited record has no tree of colliders.
    let shot = std::sync::Arc::new(ProjectileData {
        tree: Shipped::open().projectile(key).unwrap().tree.clone(),
        ..(*own.projectile(key).unwrap()).clone()
    });
    let (mut b, a, [one, ..]) = field(shot.clone());
    let [x, y, z] = b.root_position(one);
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([x, y, z]));
    b.shot_mut(id).position = [x - 5., y, z];
    let uid = b.instance_uid(id);
    let range = b.shot(id).ranges[0].1.clone();
    let source = b.shot_source(id).unwrap();
    b.unit_mut(source).attack_tiles[0] = Some([].into());
    let step = |b: &mut BattleController| {
        let from = b.trace().unwrap().len();
        b.enter_contacts();
        let rows = b.trace().unwrap()[from..].iter();
        rows.filter_map(|r| match r.event {
            Event::Touch {
                uid: own, target, ..
            } if own == uid => Some((target, true)),
            Event::Untouch {
                uid: own, target, ..
            } if own == uid => Some((target, false)),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(step(&mut b), []);
    let i = b.places.part(id, 0)[0].index;
    let one = b.instance_uid(one);
    for (extend, met) in [(4.5, true), (0., false)] {
        assert!(b.places.stack.order().leaves[i].fat.is_some());
        b.extend_range(&range, Fp::from_float(extend), false);
        assert!(b.places.stack.order().leaves[i].fat.is_none(), "{extend}");
        assert_eq!(step(&mut b), [(one, met)]);
    }
    assert!(b.unit(source).attack_tiles[0].is_some());
}

#[test]
fn a_static_projectile_without_listeners_rebuilds_at_the_next_search() {
    use super::super::projectile_rule_tests::{enemies, field, fire_at};
    use crate::entity::Aim;
    use crate::stage::prefab::shipped::Shipped;
    let shot = Shipped::open().projectile("projectile_chr_ashlok").unwrap();
    let (mut b, a, [one, ..]) = field(shot.clone());
    let at = b.root_position(one);
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed(at));
    b.shot_mut(id).position = at;
    b.enter_contacts();
    let p = b.places.part(id, 0)[0];
    let i = p.index;
    let root = b.places.root(one).unwrap().index;
    let mut key = [i, root];
    key.sort_unstable();
    let order = b.places.stack.order();
    assert!(order.leaves[i].listeners.is_empty());
    assert!(order.pair_index.contains_key(&key));
    let opts = b.shot_options(id, enemies());
    b.shot_mut(id).position[2] += 1.;
    b.moved_colliders(id);
    assert!(!b.places.stack.order().leaves[i].edges.is_empty());
    b.find_around(
        id,
        &[Shape::Circle {
            center: (0., 0.),
            radius: 1.,
        }],
        &opts,
    );
    let order = b.places.stack.order();
    assert!(order.leaves[i].edges.is_empty());
    assert!(order.pair_index.contains_key(&key));
    b.enter_contacts();
    assert_eq!(b.places.part(id, 0)[0], p);
    assert!(b.places.stack.order().pair_index.contains_key(&key));
}

#[test]
fn a_numbered_selector_outside_the_range_list_still_holds_contacts() {
    use super::super::{
        ability_tests::input,
        search_tests::Finder,
        side_tests::{DATA, start},
        skill_tests::{only, run_to},
    };
    use crate::engine::{Blackboard, RangeOptions};
    use crate::entity::Searches;
    use crate::stage::Run;
    let mut setup = input(&[("char_253_greyy", 60, (2, 5), 1)]);
    let m = &mut setup.squad[0];
    (m.phase, m.level, m.skill, m.skill_level) = (2, 70, 1, 7);
    let mut run = Run::load(&DATA.0, "main_01-07", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 61);
    let id = only(&b);
    let path = 2685286106381066881_i64.into();
    assert!(
        b.unit(id)
            .ranges
            .iter()
            .all(|r| b.ranges.get(r).path() != path)
    );
    let i = b.places.colliders(id, path)[0].index;
    let leaf = &b.places.stack.order().leaves[i];
    let proxy = leaf.proxy.expect("the live selector occupies its leaf");
    assert_eq!(
        proxy.shape,
        Shape::Circle {
            center: (0., 0.),
            radius: 1.1
        }
    );
    assert!(leaf.fat.is_some());
    let mut searches = Searches::default();
    Finder::circle(1.1, serde_json::json!({})).add(&mut searches);
    let mut data = searches.ranges.pop().unwrap();
    data.path = path;
    let range = b.make_range(data, ObjectPtr::new(&b, id));
    b.reset_range(
        &range,
        &RangeOptions {
            id: None,
            radius: -1.,
        },
        &Blackboard::default(),
    );
    let selector = b.mode_selector(id).unwrap();
    for at in [(3., 2.), (4., 2.)] {
        b.search_geometry(&selector, &range, at).unwrap();
        assert!(b.places.stack.order().leaves[i].fat.is_none());
        b.enter_contacts();
        assert!(b.places.stack.order().leaves[i].fat.is_some());
    }
}

#[test]
fn a_shot_can_enter_a_unit_before_the_border_in_the_last_pass() {
    use super::super::{
        modifier_tests::Log,
        projectile_repair_tests::{Feels, round},
        projectile_rule_tests::{field, fire_at, piercing},
        projectile_tests::made,
    };
    use crate::entity::Aim;
    use std::sync::Arc;
    let log = Log::default();
    let shot = Arc::new(made(
        "test",
        piercing(5.),
        vec![Arc::new(Feels(log.clone(), round(0.6)))],
    ));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([0.; 3]));
    b.shot_mut(id).position = [1., 4., 0.];
    b.enter_contacts();
    log.take();
    let edge = b.game().unwrap().stage().map.width as f32 - 0.5;
    b.set_position(one, (edge - 0.5, 2.));
    b.shot_mut(id).position = [edge, 2., 0.];
    b.enter_contacts();
    assert_eq!(log.take(), format!("{}+ border", b.instance_uid(one)));
}

#[test]
fn leaving_a_wall_moves_the_last_sensor_pair_into_its_hole() {
    use super::super::{
        projectile_rule_tests::{field, fire_at, hit, hits, piercing},
        projectile_tests::made,
        push_tests::FORCES,
    };
    use crate::entity::Aim;
    use std::sync::Arc;
    let shot = Arc::new(made("test", piercing(5.), vec![hits(hit(0.6))]));
    let (mut b, a, [pushed, two, three]) = field(shot.clone());
    b.knock_back(pushed, (0., -1.), FORCES[3], true);
    let dt = b.delta_play_time();
    for _ in 0..5 {
        b.simulate_physics(dt);
    }
    let at = [4.5, 2., 0.];
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed(at));
    b.shot_mut(id).position = at;
    b.simulate_physics(dt);
    let roots = [two, three].map(|id| b.places.root(id).unwrap().index);
    let order = |w: &Order| {
        let shot = w
            .extra
            .iter()
            .find(|x| matches!(x.0, Toucher::Part(m) if m.projectile == id))
            .unwrap()
            .3
            .index;
        w.pairs
            .iter()
            .filter(|p| p.key.contains(&shot))
            .flat_map(|p| p.key)
            .filter(|i| roots.contains(i))
            .collect::<Vec<_>>()
    };
    let mut before = order(b.places.stack.order());
    assert_eq!(before.len(), 2);
    b.set_position(pushed, (3., 2.));
    b.simulate_physics(dt);
    before.reverse();
    assert_eq!(order(b.places.stack.order()), before);
}

#[test]
fn a_teleport_does_not_extend_the_fat_box_by_displacement() {
    let (mut b, _, [id, _]) = super::super::side_tests::four();
    let i = b.places.root(id).unwrap().index;
    for pos in [(2., 2.), (6., 3.)] {
        b.set_position(id, pos);
        b.enter_contacts();
        let w = b.places.stack.order();
        let leaf = &w.leaves[i];
        let p = leaf.proxy.unwrap();
        assert_eq!((p.pose.at[0], p.pose.at[1]), pos);
        let padded = p.bounds(w.anchor).padded((0., 0.));
        let fat = leaf.fat.unwrap();
        assert_eq!((fat.lower, fat.upper), (padded.lower, padded.upper));
    }
}

#[test]
fn a_sleeping_pair_waits_for_a_wake_even_to_leave_the_array() {
    let (b, [a, b_id], _) = super::super::side_tests::four();
    let mut world = Order::default();
    for id in [a, b_id] {
        world.register(id, &b.places.bodies[&id].main);
    }
    let root = Proxy {
        pose: Pose {
            at: [0.; 3],
            facing: (1., 0.),
            tilt: (1., 1.),
            slant: 0.,
        },
        shape: Shape::Circle {
            center: (0., 0.),
            radius: 0.1,
        },
        layer: 10,
        body: Some((a, None)),
        target: Some(ObjectPtr::new(&b, a)),
    };
    let range = Proxy {
        body: Some((b_id, None)),
        layer: 12,
        target: None,
        ..root
    };
    let step = |w: &mut Order, p| {
        w.put(0, p);
        w.put(1, range);
        w.collide();
        w.finish(crate::engine::FIXED_DELTA_TIME_FP.as_float());
    };
    for _ in 0..16 {
        world.finish(crate::engine::FIXED_DELTA_TIME_FP.as_float());
    }
    world.created();
    // 58DA94: a trigger on the moving body does not wake against a solid wall.
    let mut wall = world.clone();
    wall.wall(0, ObstacleKey::Wall(0), root.shape);
    wall.put(1, Proxy { layer: 19, ..root });
    wall.collide();
    assert!(!wall.contacts[0].touching);
    let sensor = wall.leaves[0].proxy.unwrap();
    wall.remove(0, false);
    wall.put(0, sensor);
    wall.created();
    wall.collide();
    assert!(wall.contacts[0].touching);
    step(&mut world, root);
    assert!(!world.contacts[0].touching);
    assert!(world.pairs.is_empty());
    let mut copy = world.clone();
    let mut moved = root;
    moved.pose.at[0] = 0.01;
    step(&mut copy, moved);
    assert!(copy.contacts[0].touching);
    // 57DFC8: a static aura's body, rather than the target's own root, moves.
    let mut storm = world.clone();
    storm.rest.insert(range.body.unwrap(), Rest::Static);
    let mut aura = range;
    aura.pose.at[0] = 0.01;
    storm.put(0, root);
    storm.put(1, aura);
    storm.collide();
    assert!(storm.contacts[0].touching);
    world.leaves[0].fat = Some(Bounds {
        lower: (5., 0.),
        upper: (6., 1.),
    });
    step(&mut world, root);
    assert_eq!(world.contacts.len(), 1);
    world.stir(range.body);
    step(&mut world, root);
    assert!(world.contacts.is_empty());
}

#[test]
fn contacts_and_pairs_fill_their_own_holes() {
    let (_, id) = super::super::ability_component_tests::owner();
    let mut world = Order::default();
    let step = |w: &mut Order, xs: [f32; 3]| {
        let root = Proxy {
            pose: Pose {
                at: [0.; 3],
                facing: (1., 0.),
                tilt: (1., 1.),
                slant: 0.,
            },
            shape: Shape::Circle {
                center: (0., 0.),
                radius: 0.1,
            },
            layer: 9,
            body: Some((id, None)),
            target: None,
        };
        w.put(0, root);
        for (i, x) in xs.into_iter().enumerate() {
            let mut sensor = Proxy {
                layer: 12,
                body: Some((id, Some((i as i64).into()))),
                ..root
            };
            sensor.pose.at[0] = x;
            w.put(i + 1, sensor);
        }
        // A layer match on the same body never becomes a contact.
        w.put(4, Proxy { layer: 12, ..root });
        w.collide();
        w.finish(0.);
        w.pairs.iter().map(|p| p.key[1]).collect::<Vec<_>>()
    };
    world.created();
    assert!(step(&mut world, [0.35; 3]).is_empty());
    assert_eq!(world.contacts.len(), 3);
    // Leave the first fat AABB: the last contact moves into its slot before Begin.
    assert_eq!(step(&mut world, [1., 0., 0.]), [3, 2]);
    world.rebuild(3, Some((id, Some(2.into()))));
    assert!(!world.pairs[0].touching);
    assert_eq!(step(&mut world, [0.; 3]), [3, 2, 1]);
    assert_eq!(
        world.contacts.iter().map(|c| c.key[1]).collect::<Vec<_>>(),
        [2, 1, 3]
    );
    // Exit removes slot zero of the pair table, not slot zero of contacts.
    assert_eq!(step(&mut world, [0., 0., 1.]), [1, 2]);
    assert!(step(&mut world, [1.; 3]).is_empty());
    // Movement alone creates the three contacts at step end, visited newest first.
    assert_eq!(step(&mut world, [0.; 3]), [3, 2, 1]);
    world.remove(0, true);
    assert!(world.pairs.is_empty() && world.contacts.is_empty());
}

/// 579F54-579FA4: a flight along (0.6, 0, 0.8), whose x axis the camera leaves at (0.555, -0.721) in the plane.
#[test]
fn a_box_that_a_camera_slants_touches_as_the_skewed_one_that_it_is() {
    let (_, id) = super::super::ability_component_tests::owner();
    let pose = Pose {
        at: [0.; 3],
        facing: (0., -1.),
        tilt: (0.7206, 0.6),
        slant: 0.5547,
    };
    let long = Shape::Box {
        center: (0., -0.15),
        size: (3., 1.3),
    };
    let shot = Proxy {
        pose,
        shape: long.tilted(pose.tilt, pose.slant),
        layer: 14,
        body: Some((id, None)),
        target: None,
    };
    let at = |(x, y): Vec2, shape| Proxy {
        pose: Pose {
            at: [x, y, 0.],
            facing: (1., 0.),
            tilt: (1., 1.),
            slant: 0.,
        },
        shape,
        ..shot
    };
    let round = |radius| Shape::Circle {
        center: (0., 0.),
        radius,
    };
    let square = Shape::Box {
        center: (0., 0.),
        size: (0.1, 0.1),
    };
    // The upper corners are at (-1.312, 1.081) and (-0.532, 1.081), the lower ones at (0.352, -1.081), (1.132, -1.081).
    for (place, hit) in [
        ((-0.9, 1.), true),
        ((0.2, 1.), false),
        ((0.7, -1.), true),
        ((-0.4, -1.), false),
        ((-0.9, 1.2), false),
        ((0., 0.), true),
    ] {
        for shape in [round(0.05), square] {
            let other = at(place, shape);
            assert_eq!(shot.touches(&other), hit, "{place:?}");
            assert_eq!(other.touches(&shot), hit, "{place:?}");
            let meets = shot.bounds((0., 0.)).overlaps(&other.bounds((0., 0.)));
            assert!(meets || !hit);
        }
    }
    let Bounds { lower, upper } = shot.bounds((0., 0.));
    for (own, right) in [(lower, (-1.322, -1.091)), (upper, (1.142, 1.091))] {
        assert!(within(own, right, 0.001), "{own:?}");
    }
    // 587600 -> 587738: two circles use centre distance even when one camera-slants.
    let slanted = Proxy {
        pose,
        shape: round(1.),
        ..shot
    };
    let distant = at((5., 0.), round(1.));
    assert!(!slanted.touches(&distant));
    assert!(!distant.touches(&slanted));

    // 5736D8: straight at the camera's plane nothing of it is left.
    let mut flat = shot;
    flat.pose.tilt.1 = 0.;
    flat.shape = long.tilted(flat.pose.tilt, flat.pose.slant);
    assert!(!flat.touches(&at((0., 0.), round(0.5))));
}
