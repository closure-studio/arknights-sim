//! The contacts of a pushed enemy with what stands in its way: b2World::Step (libunity 58FCFC) of the
//! Box2D 2.3 in Unity, for one body that does not turn, a capsule or a circle, among shapes that no force
//! moves. The order of the operations is that of the native code, as each one rounds.

use crate::engine::Shape;
use crate::math::Vec2;
use crate::stage::map::TileMap;
use std::cmp::Reverse;
use std::f32::consts::PI;

/// PhysicsMaterial2D. The default is that of the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Material {
    pub(crate) friction: f32,
    pub(crate) bounce: f32,
}
impl Default for Material {
    fn default() -> Self {
        // Of two colliders without a material (570094).
        Self {
            friction: 0.4,
            bounce: 0.,
        }
    }
}

/// The layer of the tiles.
const TILE: i32 = 8;
/// The pairs in the matrix of Physics2DSettings of the layers that have solid colliders. ENEMY_COLLIDER (19)
/// does not meet itself.
const MEETS: &[(i32, i32)] = &[
    (TILE, 19),
    (TILE, 30),
    (13, 14),
    (13, 19),
    (13, 30),
    (30, 30),
    (9, 12),
    (9, 14),
    (10, 12),
    (10, 14),
    (28, 12),
    (28, 14),
];

/// Where the object of a collider lies in the space of its body.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    /// Its x and its y axis, as long as its scale makes them.
    pub(crate) axes: [Vec2; 2],
    /// Its scale in the world along both (Transform::GetWorldScaleLossy 2D5164).
    pub(crate) lossy: [f32; 2],
    pub(crate) origin: Vec2,
}

impl Frame {
    #[cfg(test)]
    pub(crate) const BODY: Self = Self {
        axes: [(1., 0.), (0., 1.)],
        lossy: [1.; 2],
        origin: (0., 0.),
    };

    fn place(&self, (x, y): Vec2) -> Vec2 {
        let [across, up] = self.axes;
        add(self.origin, add(scale(x, across), scale(y, up)))
    }
}

/// The solid collider of an enemy in the space of its body: a capsule, or a circle, both of whose ends are its
/// centre.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Solid {
    /// Collider2D.offset, in the space of its object.
    pub(crate) offset: Vec2,
    /// The centres of the two caps.
    pub(crate) ends: [Vec2; 2],
    pub(crate) round: bool,
    pub(crate) radius: f32,
    /// The centre of mass that it gives its body.
    pub(crate) centre: Vec2,
    pub(crate) material: Material,
    pub(crate) layer: i32,
}

/// What a force does to an enemy.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BodySpec {
    /// Whether forces move it: Rigidbody2D.AddForce leaves a kinematic body alone (libunity 57EA30), and one
    /// that is not simulated has no steps.
    pub(crate) dynamic: bool,
    pub(crate) mass: f32,
    pub(crate) drag: f32,
    /// CollisionDetectionMode2D.Continuous, without which it can pass what it does not end in (58F4B8).
    pub(crate) continuous: bool,
    pub(crate) solid: Option<Solid>,
}

impl Solid {
    /// CircleCollider2D.Create 56E330.
    pub(crate) fn circle(
        frame: &Frame,
        offset: Vec2,
        radius: f32,
        material: Material,
        layer: i32,
    ) -> Self {
        let [x, y] = frame.lossy.map(f32::abs);
        let radius = (radius * x.max(y)).clamp(LEAST_RADIUS, MOST_RADIUS);
        let centre = frame.place(offset);
        // b2CircleShape::ComputeMass 58AC84 at the density 1 of a body without automatic mass (56EB10).
        let mass = radius * (radius * PI);
        Self {
            offset,
            ends: [centre; 2],
            round: true,
            radius,
            centre: balanced(mass, centre),
            material,
            layer,
        }
    }

    /// CapsuleCollider2D.Create 57A598, of a capsule that is `long` along its x axis or else along its y axis. It
    /// is `None` where the collider gets no shape.
    pub(crate) fn capsule(
        frame: &Frame,
        offset: Vec2,
        size: Vec2,
        long: bool,
        material: Material,
        layer: i32,
    ) -> Option<Self> {
        let ((x, y), (width, height)) = (offset, scale(0.5, size));
        let sides = [
            (x - width, y),
            (width + x, y),
            (x, y - height),
            (x, height + y),
        ];
        let [left, right, bottom, top] = sides.map(|side| frame.place(side));
        let measure = |from: Vec2, to: Vec2| {
            let way = sub(to, from);
            let long = length(way);
            (unit(way), if long < EPSILON { 0. } else { long })
        };
        let ((across, width), (up, height)) = (measure(left, right), measure(bottom, top));
        // One that is as wide as high has its caps a little beyond each other.
        let near = if (width - height).abs() <= SLOP {
            SLOP
        } else {
            0.
        };
        let ((from, to, way), long, thick) = if long {
            ((left, right, across), width, height)
        } else {
            ((bottom, top, up), height, width)
        };
        let radius = 0.5 * thick;
        if radius * radius < THIN {
            return None;
        }
        let shorter = if long > thick { thick } else { long - 0.0001 };
        let inset = scale(0.5 * (shorter + near), way);
        let ends = [add(from, inset), sub(to, inset)];
        // b2CapsuleShape::ComputeMass 58A340.
        let flat = radius * length(sub(ends[1], ends[0]));
        let mass = radius * (radius * PI) + (flat + flat);
        Some(Self {
            offset,
            ends,
            round: false,
            radius,
            centre: balanced(mass, scale(0.5, add(ends[0], ends[1]))),
            material,
            layer,
        })
    }

    /// Whether a collider in the layer `other` stops it.
    pub(crate) fn meets(&self, other: i32) -> bool {
        let pair =
            |&(a, b): &(i32, i32)| (self.layer, other) == (a, b) || (self.layer, other) == (b, a);
        MEETS.iter().any(pair)
    }
    fn hull(&self) -> Hull {
        let corners = if self.round {
            vec![self.ends[0]]
        } else {
            self.ends.to_vec()
        };
        Hull::new(corners, self.radius)
    }

    pub(super) fn bounds(&self, at: Vec2) -> Bounds {
        self.hull().bounds(at)
    }
}

/// b2Body::ResetMassData 58C800 of a body with one shape.
fn balanced(mass: f32, centre: Vec2) -> Vec2 {
    scale(1. / mass, scale(mass, centre))
}

/// What a circle may be small and large, and the square of the radius below which a capsule has no shape.
const LEAST_RADIUS: f32 = 0.0001;
const MOST_RADIUS: f32 = 1_000_000.;
const THIN: f32 = f32::from_bits(0x36d1_b717);
/// The skin of a box, Physics2D.defaultContactOffset, and of both shapes together.
const SKIN: f32 = 0.01;
/// Physics2D.velocityThreshold, below which nothing bounces.
const BOUNCING: f32 = 1.;
const VELOCITY_ITERATIONS: u32 = 8;
const POSITION_ITERATIONS: u32 = 3;
/// b2_linearSlop, b2_maxLinearCorrection, b2_aabbExtension, b2_maxSubSteps.
const SLOP: f32 = 0.005;
const MAX_CORRECTION: f32 = 0.2;
/// Physics2D.maxTranslationSpeed, how far a body goes at the most in one step (571184).
const MAX_TRANSLATION: f32 = 100.;
const MARGIN: f32 = 0.1;
const MAX_SUB_STEPS: u32 = 8;
const EPSILON: f32 = f32::EPSILON;
fn add(a: Vec2, b: Vec2) -> Vec2 {
    (a.0 + b.0, a.1 + b.1)
}
fn sub(a: Vec2, b: Vec2) -> Vec2 {
    (a.0 - b.0, a.1 - b.1)
}
fn scale(factor: f32, a: Vec2) -> Vec2 {
    (factor * a.0, factor * a.1)
}
fn dot(a: Vec2, b: Vec2) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
fn length(a: Vec2) -> f32 {
    dot(a, a).sqrt()
}
fn cross(a: Vec2, b: Vec2) -> f32 {
    a.0 * b.1 - a.1 * b.0
}
/// b2Cross(a, 1).
fn right(a: Vec2) -> Vec2 {
    (a.1, -a.0)
}
fn negate(a: Vec2) -> Vec2 {
    (-a.0, -a.1)
}
/// b2Vec2::Normalize, which leaves a vector that is too short.
fn unit(a: Vec2) -> Vec2 {
    let length = length(a);
    if length < EPSILON {
        a
    } else {
        scale(1. / length, a)
    }
}
/// The first of the points that is furthest along `axis` (b2DistanceProxy::GetSupport).
fn support(points: &[Vec2], axis: Vec2) -> usize {
    let mut best = 0;
    for (i, &p) in points.iter().enumerate() {
        if dot(axis, p) > dot(axis, points[best]) {
            best = i;
        }
    }
    best
}

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) lower: Vec2,
    pub(super) upper: Vec2,
}

impl Bounds {
    fn joined(self, other: Self) -> Self {
        let (low, high) = (other.lower, other.upper);
        Self {
            lower: (self.lower.0.min(low.0), self.lower.1.min(low.1)),
            upper: (self.upper.0.max(high.0), self.upper.1.max(high.1)),
        }
    }
    fn contains(&self, other: &Self) -> bool {
        self.lower.0 <= other.lower.0
            && self.lower.1 <= other.lower.1
            && other.upper.0 <= self.upper.0
            && other.upper.1 <= self.upper.1
    }
    fn overlaps(&self, other: &Self) -> bool {
        other.lower.0 <= self.upper.0
            && other.lower.1 <= self.upper.1
            && self.lower.0 <= other.upper.0
            && self.lower.1 <= other.upper.1
    }
    /// The box that the broad phase keeps (5853D4, 5855D4): it runs ahead of the motion.
    fn padded(self, motion: Vec2) -> Self {
        let (x, y) = scale(2., motion);
        let (lower, upper) = (self.lower, self.upper);
        Self {
            lower: (
                (lower.0 - MARGIN) + x.min(0.),
                (lower.1 - MARGIN) + y.min(0.),
            ),
            upper: (
                (upper.0 + MARGIN) + x.max(0.),
                (upper.1 + MARGIN) + y.max(0.),
            ),
        }
    }
}

/// A convex shape: its corners, counterclockwise, the normal of the edge after each, and its skin. A capsule is the
/// line between the centres of its caps (58AF98), and a circle its centre.
#[derive(Clone, Debug)]
struct Hull {
    corners: Vec<Vec2>,
    normals: Vec<Vec2>,
    radius: f32,
}

impl Hull {
    fn new(corners: Vec<Vec2>, radius: f32) -> Self {
        let next = corners.iter().cycle().skip(1);
        let edges = corners.iter().zip(next).map(|(&a, &b)| sub(b, a));
        let normals = edges.map(|edge| unit(right(edge))).collect();
        Self {
            corners,
            normals,
            radius,
        }
    }
    /// A box from one corner to the other, which begins at its lower right corner (58B02C).
    fn new_box((left, low): Vec2, (right, high): Vec2) -> Self {
        let corners = vec![(right, low), (right, high), (left, high), (left, low)];
        Self::new(corners, SKIN)
    }
    fn next(&self, corner: usize) -> usize {
        (corner + 1) % self.corners.len()
    }

    /// ComputeAABB 58A2B4, 58AC34.
    fn bounds(&self, at: Vec2) -> Bounds {
        let mut corners = self.corners.iter().map(|&corner| add(at, corner));
        let first = corners.next().expect("a shape has a corner");
        let (lower, upper) = corners.fold((first, first), |(low, high), p| {
            (
                (low.0.min(p.0), low.1.min(p.1)),
                (high.0.max(p.0), high.1.max(p.1)),
            )
        });
        let r = self.radius;
        Bounds {
            lower: (lower.0 - r, lower.1 - r),
            upper: (upper.0 + r, upper.1 + r),
        }
    }

    /// b2FindMaxSeparation 586BAC: how far `other` at `to` is away from the edge of this one at `from` that is the
    /// furthest from it, and which one that is.
    fn apart(&self, from: Vec2, other: &Self, to: Vec2) -> (f32, usize) {
        let shift = sub(from, to);
        let mut most = (f32::MIN, 0);
        for (edge, (&corner, &normal)) in self.corners.iter().zip(&self.normals).enumerate() {
            let corner = add(shift, corner);
            let gaps = other.corners.iter().map(|&p| dot(normal, sub(p, corner)));
            let least = gaps.fold(f32::MAX, f32::min);
            if least > most.0 {
                most = (least, edge);
            }
        }
        most
    }
}

/// Which one an obstacle is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ObstacleKey {
    /// By the order in which the map creates them.
    Wall(usize),
    /// The solid collider of the unit with this UID.
    Unit(u32),
    /// Of the unit with this UID, that of its ability with this path ID, by the order of the shapes.
    Aura(u32, i64, usize),
}

/// What no force moves but a pushed body runs into, in world space. It has the default material.
#[derive(Clone, Debug)]
pub(crate) struct Obstacle {
    key: ObstacleKey,
    layer: i32,
    hull: Hull,
}

impl Obstacle {
    fn wall((index, centre, [low, high]): (usize, Vec2, [Vec2; 2])) -> Self {
        Self {
            key: ObstacleKey::Wall(index),
            layer: TILE,
            hull: Hull::new_box(add(centre, low), add(centre, high)),
        }
    }
    /// A collider of a range around `at`.
    pub(crate) fn of_range(key: ObstacleKey, layer: i32, at: Vec2, shape: &Shape) -> Self {
        let hull = match *shape {
            Shape::Circle { center, radius } => Hull::new(vec![add(at, center)], radius),
            Shape::Box { center, size } => {
                let (centre, half) = (add(at, center), scale(0.5, size));
                Hull::new_box(sub(centre, half), add(centre, half))
            }
        };
        Self { key, layer, hull }
    }
    /// That of a unit at `at` that forces do not move.
    pub(crate) fn of_unit(key: ObstacleKey, at: Vec2, solid: &Solid) -> Self {
        let mut hull = solid.hull();
        for corner in &mut hull.corners {
            *corner = add(at, *corner);
        }
        Self {
            key,
            layer: solid.layer,
            hull,
        }
    }
}

/// b2ContactID: an end of an edge of one shape at the edge of the other, or where the line through a corner of
/// that edge cuts it.
#[derive(Clone, Copy, PartialEq)]
struct Feature {
    /// Whether the edge is that of the body.
    own: bool,
    edge: usize,
    end: usize,
    cut: bool,
}

#[derive(Clone, Copy)]
struct Point {
    /// Of the shape without the edge: of the body in its space, or of the obstacle in that of the world.
    at: Vec2,
    /// None for a corner at a corner, whichever they are.
    feature: Option<Feature>,
    /// What the solver applied along the normal and the tangent, for the next step to begin with.
    impulse: Vec2,
}

impl Point {
    fn new(at: Vec2, feature: Option<Feature>) -> Self {
        Self {
            at,
            feature,
            impulse: (0., 0.),
        }
    }
}

/// b2Manifold.
#[derive(Clone)]
struct Manifold {
    /// Whether the edge is that of the body, which `at` and `normal` are then in the space of.
    own: bool,
    /// Of the edge; `None` between two corners.
    normal: Option<Vec2>,
    /// The middle of the edge, or else the corner.
    at: Vec2,
    /// The radii in the order of the shapes.
    skins: [f32; 2],
    points: Vec<Point>,
}

/// b2ClipSegmentToLine 5867A8.
fn clip(ends: &[(Vec2, Feature)], normal: Vec2, offset: f32, edge: usize) -> Vec<(Vec2, Feature)> {
    let (a, b) = (ends[0], ends[1]);
    let (from, to) = (dot(normal, a.0) - offset, dot(normal, b.0) - offset);
    let mut kept = Vec::with_capacity(2);
    kept.extend((from <= 0.).then_some(a));
    kept.extend((to <= 0.).then_some(b));
    if from * to < 0. {
        let part = scale(from / (from - to), sub(b.0, a.0));
        let Feature { own, end, .. } = a.1;
        kept.push((
            add(a.0, part),
            Feature {
                own,
                edge,
                end,
                cut: true,
            },
        ));
    }
    kept
}

impl Manifold {
    /// Where the obstacle and the body at `at` touch.
    fn new(other: &Hull, own: &Hull, at: Vec2) -> Option<Self> {
        let skins = [other.radius, own.radius];
        match (&other.corners[..], &own.corners[..]) {
            // b2CollideCircles.
            (&[there], &[here]) => {
                let (gap, reach) = (sub(add(at, here), there), skins[0] + skins[1]);
                (dot(gap, gap) <= reach * reach).then(|| Self {
                    own: false,
                    normal: None,
                    at: there,
                    skins,
                    points: vec![Point::new(here, None)],
                })
            }
            (_, &[here]) => {
                let (normal, middle) = Self::circle(other, add(at, here), own.radius)?;
                Some(Self {
                    own: false,
                    normal: Some(normal),
                    at: middle,
                    skins,
                    points: vec![Point::new(here, None)],
                })
            }
            (&[there], _) => {
                let (normal, middle) = Self::circle(own, sub(there, at), other.radius)?;
                Some(Self {
                    own: true,
                    normal: Some(normal),
                    at: middle,
                    skins: [skins[1], skins[0]],
                    points: vec![Point::new(there, None)],
                })
            }
            _ => Self::polygons(other, own, at),
        }
    }

    /// b2CollidePolygons 586E04, to which Unity gave the corners.
    fn polygons(other: &Hull, own: &Hull, at: Vec2) -> Option<Self> {
        let (world, reach) = ((0., 0.), other.radius + own.radius);
        let (apart, edge) = other.apart(world, own, at);
        if apart > reach {
            return None;
        }
        let (back, side) = own.apart(at, other, world);
        if back > reach {
            return None;
        }
        // The edge is that of the body only if it parts them clearly better.
        let mine = back > apart + 0.0005;
        let (edge, (one, from), (two, to)) = if mine {
            (side, (own, at), (other, world))
        } else {
            (edge, (other, world), (own, at))
        };
        let next = one.next(edge);
        // b2FindIncidentEdge 586CDC: the edge that faces it the most.
        let mut facing = (f32::MAX, 0);
        for (i, &normal) in two.normals.iter().enumerate() {
            let along = dot(one.normals[edge], normal);
            if along < facing.0 {
                facing = (along, i);
            }
        }
        let side = [facing.1, two.next(facing.1)].map(|end| {
            let feature = Feature {
                own: mine,
                edge,
                end,
                cut: false,
            };
            (add(to, two.corners[end]), feature)
        });

        let (first, last) = (one.corners[edge], one.corners[next]);
        let (start, end) = (add(from, first), add(from, last));
        let tangent = unit(sub(last, first));
        let normal = right(tangent);
        let mut kept = clip(&side, negate(tangent), -dot(tangent, start), edge);
        if kept.len() == 2 {
            kept = clip(&kept, tangent, dot(tangent, end), next);
        }
        let point = |p, feature| Point::new(sub(p, to), feature);
        let skins = [other.radius, own.radius];
        if kept.len() == 2 {
            let front = dot(normal, start);
            kept.retain(|&(p, _)| dot(normal, p) - front <= reach);
            if !kept.is_empty() {
                return Some(Self {
                    own: mine,
                    normal: Some(normal),
                    at: scale(0.5, add(first, last)),
                    skins,
                    points: kept.into_iter().map(|(p, f)| point(p, Some(f))).collect(),
                });
            }
        }
        let nearest = |corner: Vec2| {
            let [a, b] = side.map(|(p, _)| (dot(sub(p, corner), sub(p, corner)), p));
            if b.0 > a.0 { a } else { b }
        };
        let (a, b) = (nearest(start), nearest(end));
        let (corner, (distance, p)) = if a.0 < b.0 { (start, a) } else { (end, b) };
        (distance <= reach * reach).then(|| Self {
            own: mine,
            normal: None,
            at: sub(corner, from),
            skins,
            points: vec![point(p, None)],
        })
    }

    /// b2CollidePolygonAndCircle: the normal, and the middle of the edge or the corner that is nearest to a circle
    /// around `centre`, in the space of the polygon.
    fn circle(polygon: &Hull, centre: Vec2, radius: f32) -> Option<(Vec2, Vec2)> {
        let reach = polygon.radius + radius;
        let mut nearest = (-f32::MAX, 0);
        for (edge, (&corner, &normal)) in polygon.corners.iter().zip(&polygon.normals).enumerate() {
            let gap = dot(normal, sub(centre, corner));
            if gap > reach {
                return None;
            }
            if gap > nearest.0 {
                nearest = (gap, edge);
            }
        }
        let (gap, edge) = nearest;
        let (start, end) = (polygon.corners[edge], polygon.corners[polygon.next(edge)]);
        let corner = |corner: Vec2| {
            let away = sub(centre, corner);
            (dot(away, away) <= reach * reach).then(|| (unit(away), corner))
        };
        let along = |from: Vec2, to: Vec2| dot(sub(centre, from), sub(to, from));
        if gap >= EPSILON {
            if along(start, end) <= 0. {
                return corner(start);
            }
            if along(end, start) <= 0. {
                return corner(end);
            }
        }
        Some((polygon.normals[edge], scale(0.5, add(start, end))))
    }

    /// The normal, away from the obstacle, and how far the skins are apart at a point
    /// (b2PositionSolverManifold 593514).
    fn gap(&self, point: &Point, at: Vec2) -> (Vec2, f32) {
        let between = if self.own {
            sub(point.at, add(at, self.at))
        } else {
            sub(add(at, point.at), self.at)
        };
        let normal = self.normal.unwrap_or_else(|| unit(between));
        let apart = (dot(between, normal) - self.skins[0]) - self.skins[1];
        (if self.own { negate(normal) } else { normal }, apart)
    }
}

#[derive(Clone)]
struct Contact {
    /// Counts up in the order of creation.
    born: usize,
    other: Obstacle,
    bounds: Bounds,
    manifold: Option<Manifold>,
    /// Within one step: when it stops the body, once known, and how often it did so.
    impact: Option<f32>,
    sub_steps: u32,
}

impl Contact {
    /// b2Contact::Update 591BDC. Returns whether they begin to touch (BeginContact).
    fn update(&mut self, own: &Hull, at: Vec2) -> bool {
        let old = self.manifold.take();
        self.manifold = Manifold::new(&self.other.hull, own, at);
        let Some(new) = &mut self.manifold else {
            return false;
        };
        let Some(old) = old else {
            return true;
        };
        for point in &mut new.points {
            if let Some(same) = old.points.iter().find(|p| p.feature == point.feature) {
                point.impulse = same.impulse;
            }
        }
        false
    }
}

/// b2ContactSolver::SolveVelocityConstraints 592C04. Without rotation two points of an edge are one
/// constraint, and against an obstacle, which does not move, the mass cancels out.
fn solve_velocity(
    manifolds: Vec<&mut Manifold>,
    material: Material,
    at: Vec2,
    mut velocity: Vec2,
    warm: bool,
) -> Vec2 {
    let Material { friction, bounce } = material;
    let default = Material::default().friction;
    // b2MixFriction and b2MixRestitution with an obstacle, which has the default material.
    let friction = if friction == default {
        default
    } else {
        (friction * default).sqrt()
    };
    let before = velocity;
    let mut constraints: Vec<_> = manifolds
        .into_iter()
        .map(|manifold| {
            let (normal, _) = manifold.gap(&manifold.points[0], at);
            let point = &mut manifold.points[0];
            let impulse = if warm { point.impulse } else { (0., 0.) };
            let against = dot(before, normal);
            let back = if against < -BOUNCING {
                -bounce * against
            } else {
                0.
            };
            (normal, right(normal), impulse, back, point)
        })
        .collect();
    for (normal, tangent, impulse, ..) in &constraints {
        let sum = add(scale(impulse.0, *normal), scale(impulse.1, *tangent));
        velocity = add(velocity, sum);
    }
    for _ in 0..VELOCITY_ITERATIONS {
        for (normal, tangent, impulse, back, _) in &mut constraints {
            let most = friction * impulse.0;
            let along = (impulse.1 - dot(velocity, *tangent)).min(most).max(-most);
            velocity = add(velocity, scale(along - impulse.1, *tangent));
            let against = (impulse.0 - (dot(velocity, *normal) - *back)).max(0.);
            velocity = add(velocity, scale(against - impulse.0, *normal));
            *impulse = (against, along);
        }
    }
    if warm {
        for (_, _, impulse, _, point) in constraints {
            point.impulse = impulse;
        }
    }
    velocity
}

/// b2ContactSolver::SolvePositionConstraints 593210, and that of the time of impact, on the centre of
/// mass, which is at `local` in the space of the body. Returns whether every point is far enough.
fn solve_position(
    manifolds: &[&mut Manifold],
    local: Vec2,
    centre: &mut Vec2,
    factor: f32,
    enough: f32,
) -> bool {
    let mut least = 0f32;
    for manifold in manifolds {
        for point in &manifold.points {
            let (normal, distance) = manifold.gap(point, sub(*centre, local));
            least = least.min(distance);
            let correction = (factor * (distance + SLOP)).clamp(-MAX_CORRECTION, 0.);
            *centre = add(*centre, scale(-correction, normal));
        }
    }
    least >= enough
}

/// A corner of the obstacle and one of the body, and their share in the closest points
/// (b2SimplexVertex).
#[derive(Clone, Copy)]
struct Vertex {
    pair: (usize, usize),
    corner: Vec2,
    cap: Vec2,
    between: Vec2,
    share: f32,
}

impl Vertex {
    fn new(tile: &[Vec2], caps: &[Vec2], at: Vec2, pair: (usize, usize)) -> Self {
        let (corner, cap) = (tile[pair.0], add(at, caps[pair.1]));
        Self {
            pair,
            corner,
            cap,
            between: sub(cap, corner),
            share: 1.,
        }
    }
}

/// b2Simplex::Solve2 587CAC and Solve3 587D48: keeps the vertices that hold the point closest to the
/// origin, or all three if they enclose it.
fn reduce(simplex: &mut Vec<Vertex>) {
    let edge = |i: usize, j: usize| {
        let (a, b): (Vec2, Vec2) = (simplex[i].between, simplex[j].between);
        let e = sub(b, a);
        (dot(b, e), dot(a, e), e)
    };
    let alone = |i: usize| {
        vec![Vertex {
            share: 1.,
            ..simplex[i]
        }]
    };
    let both = |i: usize, j: usize, (first, second, _): (f32, f32, Vec2)| {
        let whole = 1. / (first - second);
        let (a, b) = (first * whole, -(second * whole));
        vec![
            Vertex {
                share: a,
                ..simplex[i]
            },
            Vertex {
                share: b,
                ..simplex[j]
            },
        ]
    };
    *simplex = match simplex.len() {
        2 => match edge(0, 1) {
            (_, second, _) if second >= 0. => alone(0),
            (first, ..) if first <= 0. => alone(1),
            e => both(0, 1, e),
        },
        3 => {
            let [a, b, c] = [0, 1, 2].map(|i| simplex[i].between);
            let (ab, ac, bc) = (edge(0, 1), edge(0, 2), edge(1, 2));
            let whole = cross(ab.2, ac.2);
            let outside = [cross(b, c), cross(c, a), cross(a, b)].map(|part| whole * part <= 0.);
            if ab.1 >= 0. && ac.1 >= 0. {
                alone(0)
            } else if ab.0 > 0. && ab.1 < 0. && outside[2] {
                both(0, 1, ab)
            } else if ac.0 > 0. && ac.1 < 0. && outside[1] {
                both(0, 2, ac)
            } else if ab.0 <= 0. && bc.1 >= 0. {
                alone(1)
            } else if ac.0 <= 0. && bc.0 <= 0. {
                alone(2)
            } else if bc.0 > 0. && bc.1 < 0. && outside[0] {
                let mut kept = both(1, 2, bc);
                kept.swap(0, 1);
                kept
            } else {
                return;
            }
        }
        _ => return,
    };
}

/// b2Distance 587738 without the skins. `simplex` holds the vertices that it ended with, and before
/// the call those to begin with.
fn distance(tile: &[Vec2], caps: &[Vec2], at: Vec2, simplex: &mut Vec<Vertex>) -> f32 {
    // b2Simplex::GetMetric 589EB0.
    let metric = |simplex: &[Vertex]| match simplex {
        [a, b] => length(sub(a.between, b.between)),
        _ => 0.,
    };
    let before = metric(simplex);
    for vertex in simplex.iter_mut() {
        *vertex = Vertex::new(tile, caps, at, vertex.pair);
    }
    let now = metric(simplex);
    if simplex.len() > 1 && (now < 0.5 * before || 2. * before < now || now < EPSILON) {
        simplex.clear();
    }
    if simplex.is_empty() {
        simplex.push(Vertex::new(tile, caps, at, (0, 0)));
    }
    for _ in 0..20 {
        let known: Vec<_> = simplex.iter().map(|vertex| vertex.pair).collect();
        reduce(simplex);
        let toward = match simplex[..] {
            [a] => negate(a.between),
            [a, b] => {
                let e = sub(b.between, a.between);
                if cross(a.between, e) > 0. {
                    (-e.1, e.0)
                } else {
                    right(e)
                }
            }
            _ => return 0.,
        };
        if dot(toward, toward) < EPSILON * EPSILON {
            break;
        }
        let next = (support(tile, negate(toward)), support(caps, toward));
        if known.contains(&next) {
            break;
        }
        simplex.push(Vertex::new(tile, caps, at, next));
    }
    match simplex[..] {
        [a, b] => {
            let mix = |p, q| add(scale(a.share, p), scale(b.share, q));
            length(sub(mix(a.corner, b.corner), mix(a.cap, b.cap)))
        }
        _ => length(simplex[0].between),
    }
}

/// b2SeparationFunction 589350: what is closest, and the axis along which it parts.
enum Closest {
    Corners,
    /// With the middle of the edge of the obstacle, or of that of the body.
    Edge(Vec2),
    Side(Vec2),
}

struct Axis<'a> {
    tile: &'a [Vec2],
    caps: &'a [Vec2],
    along: Vec2,
    closest: Closest,
}

impl<'a> Axis<'a> {
    fn new(tile: &'a [Vec2], caps: &'a [Vec2], at: Vec2, simplex: &[Vertex]) -> Self {
        let a = &simplex[0];
        let (along, closest) = match simplex {
            [_, b] => {
                let (from, to, side) = if a.pair.0 == b.pair.0 {
                    (caps[a.pair.1], caps[b.pair.1], true)
                } else {
                    (a.corner, b.corner, false)
                };
                let normal = unit(right(sub(to, from)));
                let middle = scale(0.5, add(from, to));
                let (closest, gap) = if side {
                    (Closest::Side(middle), sub(a.corner, add(at, middle)))
                } else {
                    (Closest::Edge(middle), sub(a.cap, middle))
                };
                let normal = if dot(gap, normal) < 0. {
                    negate(normal)
                } else {
                    normal
                };
                (normal, closest)
            }
            _ => (unit(a.between), Closest::Corners),
        };
        Self {
            tile,
            caps,
            along,
            closest,
        }
    }

    /// FindMinSeparation 589738: the corner and the end that are the closest along the axis.
    fn pair(&self) -> (usize, usize) {
        let toward = negate(self.along);
        match self.closest {
            Closest::Corners => (support(self.tile, self.along), support(self.caps, toward)),
            Closest::Edge(_) => (0, support(self.caps, toward)),
            Closest::Side(_) => (support(self.tile, toward), 0),
        }
    }

    /// Evaluate 589BFC.
    fn separation(&self, (corner, end): (usize, usize), at: Vec2) -> f32 {
        let gap = match self.closest {
            Closest::Corners => sub(add(at, self.caps[end]), self.tile[corner]),
            Closest::Edge(middle) => sub(add(at, self.caps[end]), middle),
            Closest::Side(middle) => sub(self.tile[corner], add(at, middle)),
        };
        dot(gap, self.along)
    }
}

/// b2TimeOfImpact 588F7C: the part of the way of the body after which it touches the obstacle, if it does.
fn impact(other: &Hull, own: &Hull, position: impl Fn(f32) -> Vec2) -> Option<f32> {
    let (tile, caps) = (&other.corners[..], &own.corners[..]);
    // Closer than the reach of the skins: what it hits always has a manifold.
    let target = SLOP.max((own.radius + other.radius) - 3. * SLOP);
    let tolerance = 0.25 * SLOP;
    let mut simplex = Vec::with_capacity(3);
    let mut first = 0.;
    for _ in 0..20 {
        let gap = distance(tile, caps, position(first), &mut simplex);
        if gap <= 0. {
            return None;
        }
        if gap < target + tolerance {
            return Some(first);
        }
        let axis = Axis::new(tile, caps, position(first), &simplex);
        let mut last = 1.;
        // At most b2_maxPolygonVertices.
        for _ in 0..8 {
            let pair = axis.pair();
            let mut end = axis.separation(pair, position(last));
            if end > target + tolerance {
                return None;
            }
            if end > target - tolerance {
                first = last;
                break;
            }
            let mut start = axis.separation(pair, position(first));
            if start < target - tolerance {
                return None;
            }
            if start <= target + tolerance {
                return Some(first);
            }
            // The root in turn by bisection and by the secant.
            let (mut low, mut high) = (first, last);
            for i in 0..50 {
                let middle = if i % 2 == 0 {
                    0.5 * (low + high)
                } else {
                    low + (target - start) * (high - low) / (end - start)
                };
                let between = axis.separation(pair, position(middle));
                if (between - target).abs() < tolerance {
                    last = middle;
                    break;
                }
                if between > target {
                    (low, start) = (middle, between);
                } else {
                    (high, end) = (middle, between);
                }
            }
        }
    }
    None
}

/// What the world keeps of a body from one step to the next while its collider is enabled.
#[derive(Clone, Default)]
pub(crate) struct Contacts {
    padded: Option<Bounds>,
    /// The last one takes the place of one that ends (58CAF0).
    list: Vec<Contact>,
    created: usize,
    /// What began to touch it in this step.
    begun: Vec<ObstacleKey>,
}

/// The rescaling of a velocity that is too large (58E04C, 58E684).
fn limited(velocity: Vec2, dt: f32) -> Vec2 {
    let way = scale(dt, velocity);
    let square = dot(way, way);
    if square > MAX_TRANSLATION * MAX_TRANSLATION {
        scale(MAX_TRANSLATION / square.sqrt(), velocity)
    } else {
        velocity
    }
}

impl Contacts {
    /// b2Body::SynchronizeFixtures 58CA58 and b2ContactManager::FindNewContacts 58D708. The pairs come
    /// in the order of the obstacles: the walls as the map creates them, then `others`, which can have moved.
    fn synchronize(
        &mut self,
        (map, others): (&TileMap, &[Obstacle]),
        layer: impl Fn(i32) -> bool,
        own: &Hull,
        from: Vec2,
        to: Vec2,
    ) {
        let bounds = own.bounds(from).joined(own.bounds(to));
        let kept = self.padded.filter(|padded| padded.contains(&bounds));
        let padded = kept.unwrap_or_else(|| bounds.padded(sub(to, from)));
        self.padded = Some(padded);
        let walls = map.walls().take_while(|_| kept.is_none() && layer(TILE));
        let others = others.iter().filter(|other| layer(other.layer)).cloned();
        for other in walls.map(Obstacle::wall).chain(others) {
            let bounds = other.hull.bounds((0., 0.)).padded((0., 0.));
            let known = |c: &Contact| c.other.key == other.key;
            if !bounds.overlaps(&padded) || self.list.iter().any(known) {
                continue;
            }
            self.list.push(Contact {
                born: self.created,
                other,
                bounds,
                manifold: None,
                impact: None,
                sub_steps: 0,
            });
            self.created += 1;
        }
    }

    /// Whether the obstacle of a contact is still there, and where it is now.
    fn refresh(contact: &mut Contact, map: &TileMap, others: &[Obstacle]) -> bool {
        let ObstacleKey::Wall(index) = contact.other.key else {
            let mut others = others.iter();
            return others
                .find(|o| o.key == contact.other.key)
                .is_some_and(|now| {
                    contact.other = now.clone();
                    contact.bounds = now.hull.bounds((0., 0.)).padded((0., 0.));
                    true
                });
        };
        map.has_wall(index)
    }

    /// What has begun to touch the body since the last call.
    pub(super) fn begun(&mut self) -> Vec<ObstacleKey> {
        std::mem::take(&mut self.begun)
    }

    /// What touches the body, in the order in which it is solved: `first`, then the newest first
    /// (58D988).
    fn touching(&mut self, first: Option<usize>) -> Vec<&mut Manifold> {
        let mut contacts: Vec<_> = self.list.iter_mut().collect();
        contacts.sort_by_key(|c| (Some(c.born) != first, Reverse(c.born)));
        let manifolds = contacts.into_iter().map(|c| c.manifold.as_mut());
        manifolds.flatten().collect()
    }

    /// Moves the body at `position` in world space by `velocity` under a steady `force` among the walls of the map and
    /// other obstacles, and returns both after the step.
    pub(super) fn step(
        &mut self,
        around: (&TileMap, &[Obstacle]),
        body: &BodySpec,
        position: Vec2,
        velocity: Vec2,
        force: Vec2,
        dt: f32,
    ) -> (Vec2, Vec2) {
        // b2Island::Solve 58DDCC takes both in before the contacts.
        let mut velocity = add(velocity, scale(dt * (1. / body.mass), force));
        if body.drag != 0. {
            velocity = scale(1. / (1. + dt * body.drag), velocity);
        }
        let Some(solid) = &body.solid else {
            let velocity = limited(velocity, dt);
            return (add(position, scale(dt, velocity)), velocity);
        };
        let (local, own, material) = (solid.centre, &solid.hull(), solid.material);
        let meets = |layer| solid.meets(layer);
        self.synchronize(around, meets, own, position, position);
        // b2ContactManager::Collide 58D570.
        let mut i = 0;
        while let Some(contact) = self.list.get_mut(i) {
            let there = Self::refresh(contact, around.0, around.1);
            if there && self.padded.is_some_and(|p| p.overlaps(&contact.bounds)) {
                if contact.update(own, position) {
                    self.begun.push(contact.other.key);
                }
                (contact.impact, contact.sub_steps) = (None, 0);
                i += 1;
            } else {
                self.list.swap_remove(i);
            }
        }

        // On the centre of mass.
        let mut start = add(position, local);
        let at = sub(start, local);
        velocity = solve_velocity(self.touching(None), material, at, velocity, true);
        velocity = limited(velocity, dt);
        let mut end = add(start, scale(dt, velocity));
        let touching = self.touching(None);
        for _ in 0..POSITION_ITERATIONS {
            if solve_position(&touching, local, &mut end, 0.2, -3. * SLOP) {
                break;
            }
        }
        self.synchronize(around, meets, own, at, sub(end, local));

        // b2World::SolveTOI 58F30C: goes back to the first impact, and on from there without it. No obstacle is a
        // bullet, so that the body has to be one.
        if !body.continuous {
            return (sub(end, local), velocity);
        }
        let mut done = 0.;
        loop {
            let mut soonest = (1., None);
            for contact in &mut self.list {
                if contact.sub_steps > MAX_SUB_STEPS {
                    continue;
                }
                let time = *contact.impact.get_or_insert_with(|| {
                    let at = |t: f32| sub(add(scale(1. - t, start), scale(t, end)), local);
                    let part = impact(&contact.other.hull, own, at);
                    part.map_or(1., |part| (done + (1. - done) * part).min(1.))
                });
                if time < soonest.0 {
                    soonest = (time, Some(contact));
                }
            }
            let (time, Some(hit)) = soonest else {
                break;
            };
            if time > 1. - 10. * EPSILON {
                break;
            }
            hit.sub_steps += 1;
            let first = Some(hit.born);
            let part = (time - done) / (1. - done);
            start = add(start, scale(part, sub(end, start)));
            for contact in &mut self.list {
                if contact.update(own, sub(start, local)) {
                    self.begun.push(contact.other.key);
                }
            }
            // b2Island::SolveTOI 58E448 keeps no impulse.
            let touching = self.touching(first);
            for _ in 0..20 {
                if solve_position(&touching, local, &mut start, 0.75, -1.5 * SLOP) {
                    break;
                }
            }
            velocity = solve_velocity(touching, material, sub(start, local), velocity, false);
            let left = (1. - time) * dt;
            velocity = limited(velocity, left);
            end = add(start, scale(left, velocity));
            done = time;
            self.synchronize(around, meets, own, sub(start, local), sub(end, local));
            for contact in &mut self.list {
                contact.impact = None;
            }
        }
        (sub(end, local), velocity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::GridPosition;

    fn capsule(offset: Vec2, size: Vec2, long: bool) -> Solid {
        let material = Material::default();
        Solid::capsule(&Frame::BODY, offset, size, long, material, 19).unwrap()
    }
    fn bits((x, y): Vec2) -> [u32; 2] {
        [x.to_bits(), y.to_bits()]
    }

    /// The y of the offset and of the size of the capsules that enemies have, all of them .2 wide, then those of the
    /// centres of their caps and of the centre of mass, as an emulator of libunity gave them for 57A598, 58A340 and
    /// 58C800.
    const SHIPPED: [[u32; 5]; 3] = [
        [
            0xbdcc_ccd0,
            0x3ecc_ccce,
            0xbe4c_ccd0,
            0xb200_0000,
            0xbdcc_ccd0,
        ],
        [
            0xbdce_6450,
            0x3ecd_988e,
            0xbe4e_6450,
            0xb200_0000,
            0xbdce_6450,
        ],
        [0xbdcc_cccd, 0x3ecc_cccd, 0xbe4c_ccce, 0, 0xbdcc_ccce],
    ];
    #[test]
    fn a_capsule_has_the_shape_of_the_native_one() {
        for row in SHIPPED {
            let [offset, size, low, high, centre] = row.map(f32::from_bits);
            let own = capsule((0., offset), (0.2, size), false);
            let ends = own.ends.map(bits);
            assert_eq!(ends, [(0., low), (0., high)].map(bits), "{row:x?}");
            assert_eq!(bits(own.centre), bits((0., centre)), "{row:x?}");
            assert_eq!(own.radius.to_bits(), 0x3dcc_cccd, "{row:x?}");
        }
        // One that no prefab has: its caps are .16 apart, whichever way it lies.
        let upright = capsule((0., -0.1), (0.24, 0.4), false);
        let along = capsule((-0.1, 0.), (0.4, 0.24), true);
        let near = |a: Vec2, b: Vec2| length(sub(a, b)) < 1e-6;
        assert!(near(upright.ends[0], (0., -0.18)) && near(upright.ends[1], (0., -0.02)));
        assert!(near(along.ends[0], (-0.18, 0.)) && near(along.ends[1], (-0.02, 0.)));
        assert!((upright.radius - 0.12).abs() < 1e-6 && (along.radius - 0.12).abs() < 1e-6);
        // One that is wider than long is almost a circle, and one without a width is nothing.
        let flat = capsule((0., 0.), (0.4, 0.2), false);
        assert!(length(sub(flat.ends[1], flat.ends[0])) < 0.2001 && flat.radius == 0.2);
        let none = Solid::capsule(
            &Frame::BODY,
            (0., 0.),
            (0.004, 0.4),
            false,
            Material::default(),
            19,
        );
        assert!(none.is_none());
    }

    /// The object of a collider can be below the body, scaled, turned and mirrored.
    #[test]
    fn a_collider_lies_as_its_object_does() {
        let frame = Frame {
            // A quarter to the left, twice as long and half as wide.
            axes: [(0., 0.5), (-2., 0.)],
            lossy: [0.5, -2.],
            origin: (1., 1.),
        };
        let material = Material::default();
        let own = Solid::capsule(&frame, (0., 0.1), (0.4, 0.4), false, material, 19).unwrap();
        let near = |a: Vec2, b: Vec2| length(sub(a, b)) < 1e-6;
        // .8 long and .2 wide around (.8, 1).
        assert!((own.radius - 0.1).abs() < 1e-6);
        assert!(
            near(own.ends[0], (1.1, 1.)) && near(own.ends[1], (0.5, 1.)),
            "{own:?}"
        );
        let ball = Solid::circle(&frame, (0.2, 0.), 0.1, material, 9);
        assert_eq!((ball.radius, ball.ends[0]), (0.2, (1., 1.1)));
        assert_eq!(
            Solid::circle(&frame, (0., 0.), 0., material, 9).radius,
            0.0001
        );
    }

    fn body(solid: Option<Solid>) -> BodySpec {
        BodySpec {
            dynamic: true,
            mass: 1.,
            drag: 0.,
            continuous: true,
            solid,
        }
    }
    /// Where a body gets from `from` in one second by its velocity, and what it has touched.
    fn slide(
        around: (&TileMap, &[Obstacle]),
        body: &BodySpec,
        from: Vec2,
        velocity: Vec2,
        steps: u8,
    ) -> (Vec2, Vec<ObstacleKey>) {
        let mut contacts = Contacts::default();
        let (mut position, mut velocity) = (from, velocity);
        let mut begun = Vec::new();
        for _ in 0..steps {
            let dt = 1. / f32::from(steps);
            (position, velocity) = contacts.step(around, body, position, velocity, (0., 0.), dt);
            begun.extend(contacts.begun());
        }
        (position, begun)
    }
    fn wall_at(col: i32) -> TileMap {
        let mut map = TileMap::open(3, 8);
        map.tile_mut(GridPosition { row: 1, col }).wall = true;
        map
    }

    /// 58E04C: no body goes further than 100 in a step, with or without a shape.
    #[test]
    fn a_step_has_a_longest_way() {
        let map = TileMap::open(1, 1);
        let solid = capsule((0., -0.1), (0.2, 0.4), false);
        for solid in [None, Some(solid)] {
            let end = |speed| {
                slide((&map, &[]), &body(solid), (0., 50.), (speed, 0.), 1)
                    .0
                    .0
            };
            assert_eq!([99., 101., 1e6].map(end), [99., 100., 100.]);
        }
        assert_eq!(limited((300., 400.), 0.1), (300., 400.));
        assert_eq!(limited((3000., 4000.), 0.1), (600., 800.));
    }

    /// 58F4B8: only a body with the flag of continuous detection is stopped by what it has passed.
    #[test]
    fn a_discrete_body_passes_what_it_does_not_end_in() {
        let map = wall_at(3);
        let (ax, ay) = map.anchor();
        let from = (ax, ay + 1.);
        let solid = capsule((0., 0.), (0.2, 0.4), false);
        let mut own = body(Some(solid));
        let (end, begun) = slide((&map, &[]), &own, from, (6., 0.), 1);
        assert!((end.0 - ax - 2.4).abs() < 0.02, "{end:?}");
        assert_eq!(begun, [ObstacleKey::Wall(11)]);
        own.continuous = false;
        let (end, begun) = slide((&map, &[]), &own, from, (6., 0.), 1);
        assert_eq!((end, begun), ((ax + 6., ay + 1.), vec![]));
        // One of .24 stops earlier by the half of what it has more.
        let wide = body(Some(capsule((0., 0.), (0.24, 0.4), false)));
        let (wide, _) = slide((&map, &[]), &wide, from, (6., 0.), 60);
        own.continuous = true;
        let (slim, _) = slide((&map, &[]), &own, from, (6., 0.), 60);
        assert!((slim.0 - wide.0 - 0.02).abs() < 0.001, "{slim:?} {wide:?}");
    }

    /// 2986340: an edge between two tiles is a wall of .2, on the side to which it is turned.
    #[test]
    fn a_body_stops_at_an_edge() {
        let open = TileMap::open(3, 8);
        let (ax, ay) = open.anchor();
        let own = body(Some(capsule((0., 0.), (0.2, 0.4), false)));
        for (at, to, way, stop) in [
            ((1, 3), 1, 1., 3.3),
            ((1, 3), 3, 1., 2.3),
            ((1, 3), 3, -1., 2.7),
            ((1, 2), 1, -1., 2.7),
        ] {
            let mut map = open.clone();
            map.close_edge(
                GridPosition {
                    row: at.0,
                    col: at.1,
                },
                to,
                1,
            );
            let from = (ax + if way > 0. { 0. } else { 7. }, ay + 1.);
            let (end, begun) = slide((&map, &[]), &own, from, (way * 6., 0.), 60);
            assert!(
                (end.0 - ax - stop).abs() < 0.02,
                "{at:?} {to} {way}: {end:?}"
            );
            assert_eq!(begun, [ObstacleKey::Wall(24)]);
        }
    }

    /// The circle of an aura on the layer 12 stops a body on 9 and none on 19, and tells of itself once.
    #[test]
    fn a_body_runs_into_the_circle_of_an_aura() {
        let map = TileMap::open(3, 8);
        let (ax, ay) = map.anchor();
        let key = ObstacleKey::Aura(7, -1, 0);
        let shape = Shape::Circle {
            center: (0., 0.),
            radius: 0.5,
        };
        let aura = [Obstacle::of_range(key, 12, (ax + 3., ay + 1.), &shape)];
        let from = (ax, ay + 1.);
        let run = |layer, round: bool| {
            let mut solid = if round {
                Solid::circle(&Frame::BODY, (0., 0.), 0.1, Material::default(), layer)
            } else {
                capsule((0., 0.), (0.2, 0.4), false)
            };
            solid.layer = layer;
            slide((&map, &aura), &body(Some(solid)), from, (6., 0.), 60)
        };
        for round in [false, true] {
            let (end, begun) = run(9, round);
            assert!((end.0 - ax - 2.4).abs() < 0.02, "{end:?}");
            assert_eq!(begun, [key]);
            let (end, begun) = run(19, round);
            assert!((end.0 - ax - 6.).abs() < 0.001 && begun.is_empty());
        }
    }
}
