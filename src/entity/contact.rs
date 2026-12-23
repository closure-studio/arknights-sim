//! The contacts of a pushed enemy with the highland tiles: b2World::Step (libunity 58FCFC) of the
//! Box2D 2.3 in Unity, for one body that does not turn, an upright capsule of mass 1, among fixed
//! boxes of 1 by 1. The order of the operations is that of the native code, as each one rounds.

use crate::math::Vec2;
use crate::stage::GridPosition;
use crate::stage::map::TileMap;
use std::cmp::Reverse;

/// The capsule of an enemy: the y of its offset, of the centres of its two caps, the lower first,
/// and of the centre of mass it gives its body. Each x is 0.
#[derive(Clone, Copy)]
pub(crate) struct Capsule {
    pub(crate) offset: f32,
    pub(crate) ends: [f32; 2],
    pub(crate) centre: f32,
}

impl Capsule {
    pub(crate) const RADIUS: f32 = 0.1;

    /// b2CapsuleShape::ComputeAABB 58A2B4.
    pub(super) fn bounds(&self, at: Vec2) -> Bounds {
        let [low, high] = self.ends;
        Bounds {
            lower: (at.0 - Self::RADIUS, (at.1 + low) - Self::RADIUS),
            upper: (at.0 + Self::RADIUS, (at.1 + high) + Self::RADIUS),
        }
    }
}

/// The skin of a box, Physics2D.defaultContactOffset, and of both shapes together.
const SKIN: f32 = 0.01;
const REACH: f32 = SKIN + Capsule::RADIUS;
/// Of two colliders without a material (570094).
const FRICTION: f32 = 0.4;
const VELOCITY_ITERATIONS: u32 = 8;
const POSITION_ITERATIONS: u32 = 3;
/// b2_linearSlop, b2_maxLinearCorrection, b2_aabbExtension, b2_maxSubSteps.
const SLOP: f32 = 0.005;
const MAX_CORRECTION: f32 = 0.2;
const MARGIN: f32 = 0.1;
const MAX_SUB_STEPS: u32 = 8;
const EPSILON: f32 = f32::EPSILON;
/// Of the edges of a box, which begins at its lower right corner (58B02C) and goes to the left.
const NORMALS: [Vec2; 4] = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)];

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

/// The corners of a tile in world space, and the centres of the caps in that of the body.
type Tile = [Vec2; 4];
type Caps = [Vec2; 2];

/// b2ContactID: an end of the capsule at an edge of the tile, or where the line through a corner of
/// that edge cuts the capsule.
#[derive(Clone, Copy, PartialEq)]
struct Feature {
    edge: usize,
    end: usize,
    cut: bool,
}

#[derive(Clone, Copy)]
struct Point {
    /// Of the capsule, in the space of the body.
    at: Vec2,
    /// None for the end of the capsule at a corner of the tile, whichever they are.
    feature: Option<Feature>,
    /// What the solver applied along the normal and the tangent, for the next step to begin with.
    impulse: Vec2,
}

/// b2Manifold: `at` is the middle of the edge that has the normal, or else the corner of the tile.
#[derive(Clone)]
struct Manifold {
    normal: Option<Vec2>,
    at: Vec2,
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
        let end = a.1.end;
        kept.push((
            add(a.0, part),
            Feature {
                edge,
                end,
                cut: true,
            },
        ));
    }
    kept
}

impl Manifold {
    /// b2CollidePolygons 586E04, to which Unity gave the corners. The sides of the capsule are never
    /// further from the tile than its own edges are from the capsule, so they give no normal.
    fn new(tile: &Tile, caps: &Caps, at: Vec2) -> Option<Self> {
        // b2FindMaxSeparation 586BAC.
        let mut nearest = (f32::MIN, 0);
        for (edge, (&corner, &normal)) in tile.iter().zip(&NORMALS).enumerate() {
            let corner = add(negate(at), corner);
            let [low, high] = caps.map(|cap| dot(normal, sub(cap, corner)));
            if low.min(high) > nearest.0 {
                nearest = (low.min(high), edge);
            }
        }
        let (separation, edge) = nearest;
        if separation > REACH {
            return None;
        }
        let (normal, next) = (NORMALS[edge], (edge + 1) % 4);
        // b2FindIncidentEdge 586CDC: the side of the capsule that faces the edge, counterclockwise.
        let side = if normal.0 > 0. { [1, 0] } else { [0, 1] };
        let side = side.map(|end| {
            (
                add(at, caps[end]),
                Feature {
                    edge,
                    end,
                    cut: false,
                },
            )
        });

        let (start, end) = (tile[edge], tile[next]);
        let tangent = (-normal.1, normal.0);
        let mut kept = clip(&side, negate(tangent), -dot(tangent, start), edge);
        if kept.len() == 2 {
            kept = clip(&kept, tangent, dot(tangent, end), next);
        }
        let point = |p, feature| Point {
            at: sub(p, at),
            feature,
            impulse: (0., 0.),
        };
        if kept.len() == 2 {
            let front = dot(normal, start);
            kept.retain(|&(p, _)| dot(normal, p) - front <= REACH);
            if !kept.is_empty() {
                return Some(Self {
                    normal: Some(normal),
                    at: scale(0.5, add(start, end)),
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
        (distance <= REACH * REACH).then(|| Self {
            normal: None,
            at: corner,
            points: vec![point(p, None)],
        })
    }

    /// The normal, away from the tile, and how far the skins are apart at a point
    /// (b2PositionSolverManifold 593514).
    fn gap(&self, point: &Point, at: Vec2) -> (Vec2, f32) {
        let between = sub(add(at, point.at), self.at);
        let normal = self.normal.unwrap_or_else(|| unit(between));
        (normal, (dot(between, normal) - SKIN) - Capsule::RADIUS)
    }
}

#[derive(Clone)]
struct Contact {
    /// Counts up in the order of creation.
    born: usize,
    grid: GridPosition,
    tile: Tile,
    bounds: Bounds,
    manifold: Option<Manifold>,
    /// Within one step: when it stops the body, once known, and how often it did so.
    impact: Option<f32>,
    sub_steps: u32,
}

impl Contact {
    /// b2Contact::Update 591BDC.
    fn update(&mut self, caps: &Caps, at: Vec2) {
        let old = self.manifold.take();
        self.manifold = Manifold::new(&self.tile, caps, at);
        if let (Some(new), Some(old)) = (&mut self.manifold, old) {
            for point in &mut new.points {
                if let Some(same) = old.points.iter().find(|p| p.feature == point.feature) {
                    point.impulse = same.impulse;
                }
            }
        }
    }
}

/// b2ContactSolver::SolveVelocityConstraints 592C04. With the mass 1 and no rotation, two points of an
/// edge are one constraint. The tile does not move, and nothing bounces.
fn solve_velocity(manifolds: Vec<&mut Manifold>, at: Vec2, mut velocity: Vec2, warm: bool) -> Vec2 {
    let mut constraints: Vec<_> = manifolds
        .into_iter()
        .map(|manifold| {
            let (normal, _) = manifold.gap(&manifold.points[0], at);
            let point = &mut manifold.points[0];
            let impulse = if warm { point.impulse } else { (0., 0.) };
            (normal, right(normal), impulse, point)
        })
        .collect();
    for (normal, tangent, impulse, _) in &constraints {
        let sum = add(scale(impulse.0, *normal), scale(impulse.1, *tangent));
        velocity = add(velocity, sum);
    }
    for _ in 0..VELOCITY_ITERATIONS {
        for (normal, tangent, impulse, _) in &mut constraints {
            let most = FRICTION * impulse.0;
            let along = (impulse.1 - dot(velocity, *tangent)).min(most).max(-most);
            velocity = add(velocity, scale(along - impulse.1, *tangent));
            let against = (impulse.0 - dot(velocity, *normal)).max(0.);
            velocity = add(velocity, scale(against - impulse.0, *normal));
            *impulse = (against, along);
        }
    }
    if warm {
        for (_, _, impulse, point) in constraints {
            point.impulse = impulse;
        }
    }
    velocity
}

/// b2ContactSolver::SolvePositionConstraints 593210, and that of the time of impact, on the centre of
/// mass. Returns whether every point is far enough.
fn solve_position(
    manifolds: &[&mut Manifold],
    capsule: &Capsule,
    centre: &mut Vec2,
    factor: f32,
    enough: f32,
) -> bool {
    let mut least = 0f32;
    for manifold in manifolds {
        for point in &manifold.points {
            let (normal, distance) = manifold.gap(point, sub(*centre, (0., capsule.centre)));
            least = least.min(distance);
            let correction = (factor * (distance + SLOP)).clamp(-MAX_CORRECTION, 0.);
            *centre = add(*centre, scale(-correction, normal));
        }
    }
    least >= enough
}

/// A corner of the tile and an end of the capsule, and their share in the closest points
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
    fn new(tile: &Tile, caps: &Caps, at: Vec2, pair: (usize, usize)) -> Self {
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
fn distance(tile: &Tile, caps: &Caps, at: Vec2, simplex: &mut Vec<Vertex>) -> f32 {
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
    /// With the middle of the edge of the tile, or of the side of the capsule.
    Edge(Vec2),
    Side(Vec2),
}

struct Axis<'a> {
    tile: &'a Tile,
    caps: &'a Caps,
    along: Vec2,
    closest: Closest,
}

impl<'a> Axis<'a> {
    fn new(tile: &'a Tile, caps: &'a Caps, at: Vec2, simplex: &[Vertex]) -> Self {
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

/// b2TimeOfImpact 588F7C: the part of the way of the body after which it touches the tile, if it does.
fn impact(tile: &Tile, caps: &Caps, position: impl Fn(f32) -> Vec2) -> Option<f32> {
    // Closer than REACH: what it hits always has a manifold.
    let target = SLOP.max((Capsule::RADIUS + SKIN) - 3. * SLOP);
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
pub(super) struct Contacts {
    padded: Option<Bounds>,
    /// The last one takes the place of one that ends (58CAF0).
    list: Vec<Contact>,
    created: usize,
}

impl Contacts {
    /// b2Body::SynchronizeFixtures 58CA58 and b2ContactManager::FindNewContacts 58D708. The pairs come
    /// in the order of the tiles, which Map._InitTilesAndWidgets 29661F0 creates by row and column.
    fn synchronize(&mut self, map: &TileMap, capsule: &Capsule, from: Vec2, to: Vec2) {
        let bounds = capsule.bounds(from).joined(capsule.bounds(to));
        if self.padded.is_some_and(|padded| padded.contains(&bounds)) {
            return;
        }
        let padded = bounds.padded(sub(to, from));
        self.padded = Some(padded);
        let grids = (0..map.height as i32)
            .flat_map(|row| (0..map.width as i32).map(move |col| GridPosition { row, col }));
        for grid in grids.filter(|&grid| map.highland(grid)) {
            let (x, y) = add(grid.center(), map.anchor());
            let own = Bounds {
                lower: ((x - 0.5) - SKIN, (y - 0.5) - SKIN),
                upper: ((x + 0.5) + SKIN, (y + 0.5) + SKIN),
            };
            let bounds = own.padded((0., 0.));
            if !bounds.overlaps(&padded) || self.list.iter().any(|c| c.grid == grid) {
                continue;
            }
            self.list.push(Contact {
                born: self.created,
                grid,
                tile: [(0.5, -0.5), (0.5, 0.5), (-0.5, 0.5), (-0.5, -0.5)]
                    .map(|corner| add((x, y), corner)),
                bounds,
                manifold: None,
                impact: None,
                sub_steps: 0,
            });
            self.created += 1;
        }
    }

    /// What touches the body, in the order in which it is solved: `first`, then the newest first
    /// (58D988).
    fn touching(&mut self, first: Option<usize>) -> Vec<&mut Manifold> {
        let mut contacts: Vec<_> = self.list.iter_mut().collect();
        contacts.sort_by_key(|c| (Some(c.born) != first, Reverse(c.born)));
        let manifolds = contacts.into_iter().map(|c| c.manifold.as_mut());
        manifolds.flatten().collect()
    }

    /// Moves the body at `position` in world space by `velocity`, and returns both after the step.
    pub(super) fn step(
        &mut self,
        map: &TileMap,
        capsule: &Capsule,
        position: Vec2,
        velocity: Vec2,
        dt: f32,
    ) -> (Vec2, Vec2) {
        let caps = capsule.ends.map(|y| (0., y));
        let local = (0., capsule.centre);
        self.synchronize(map, capsule, position, position);
        // b2ContactManager::Collide 58D570.
        let mut i = 0;
        while let Some(contact) = self.list.get_mut(i) {
            if self.padded.is_some_and(|p| p.overlaps(&contact.bounds)) {
                contact.update(&caps, position);
                (contact.impact, contact.sub_steps) = (None, 0);
                i += 1;
            } else {
                self.list.swap_remove(i);
            }
        }

        // b2Island::Solve 58DDCC, on the centre of mass.
        let mut start = add(position, local);
        let at = sub(start, local);
        let mut velocity = solve_velocity(self.touching(None), at, velocity, true);
        let mut end = add(start, scale(dt, velocity));
        let touching = self.touching(None);
        for _ in 0..POSITION_ITERATIONS {
            if solve_position(&touching, capsule, &mut end, 0.2, -3. * SLOP) {
                break;
            }
        }
        self.synchronize(map, capsule, at, sub(end, local));

        // b2World::SolveTOI 58F30C: goes back to the first impact, and on from there without it.
        let mut done = 0.;
        loop {
            let mut soonest = (1., None);
            for contact in &mut self.list {
                if contact.sub_steps > MAX_SUB_STEPS {
                    continue;
                }
                let time = *contact.impact.get_or_insert_with(|| {
                    let at = |t: f32| sub(add(scale(1. - t, start), scale(t, end)), local);
                    let part = impact(&contact.tile, &caps, at);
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
                contact.update(&caps, sub(start, local));
            }
            // b2Island::SolveTOI 58E448 keeps no impulse.
            let touching = self.touching(first);
            for _ in 0..20 {
                if solve_position(&touching, capsule, &mut start, 0.75, -1.5 * SLOP) {
                    break;
                }
            }
            velocity = solve_velocity(touching, sub(start, local), velocity, false);
            end = add(start, scale((1. - time) * dt, velocity));
            done = time;
            self.synchronize(map, capsule, sub(start, local), sub(end, local));
            for contact in &mut self.list {
                contact.impact = None;
            }
        }
        (sub(end, local), velocity)
    }
}
