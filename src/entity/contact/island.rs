use super::*;

pub(crate) struct Motion<'a> {
    pub uid: u32,
    pub body: BodySpec,
    pub position: &'a mut Vec2,
    pub velocity: &'a mut Vec2,
    pub force: Vec2,
    pub contacts: &'a mut Contacts,
}

struct Member<'a> {
    uid: u32,
    solid: Solid,
    hull: Hull,
    continuous: bool,
    contacts: &'a mut Contacts,
}

struct Sweep {
    local: Vec2,
    start: Vec2,
    end: Vec2,
    done: f32,
    velocity: Vec2,
    inverse: f32,
}
impl Sweep {
    fn at(&self) -> Vec2 {
        sub(self.end, self.local)
    }
    fn advance(&self, time: f32) -> Vec2 {
        let part = (time - self.done) / (1. - self.done);
        add(self.start, scale(part, sub(self.end, self.start)))
    }
    fn interpolate(&self, from: f32, t: f32) -> Vec2 {
        let start = if from == self.done {
            self.start
        } else {
            self.advance(from)
        };
        sub(add(scale(1. - t, start), scale(t, self.end)), self.local)
    }
    fn integrate(&mut self, dt: f32) {
        self.velocity = limited(self.velocity, dt);
        self.end = add(self.start, scale(dt, self.velocity));
    }
}

#[derive(Clone, Copy)]
struct Pair {
    a: usize,
    b: Option<usize>,
}
impl Pair {
    fn difference(self, get: impl Fn(usize) -> Vec2) -> Vec2 {
        let a = get(self.a);
        self.b.map_or(a, |b| sub(a, get(b)))
    }
    fn velocity(self, s: &[Sweep]) -> Vec2 {
        self.difference(|i| s[i].velocity)
    }
    fn at(self, s: &[Sweep]) -> Vec2 {
        self.difference(|i| s[i].at())
    }
    // 592C04: with fixed rotation the normal and tangent have the same effective mass.
    fn apply(self, s: &mut [Sweep], delta: Vec2, field: fn(&mut Sweep) -> &mut Vec2) {
        let delta = if let Some(b) = self.b {
            let (ma, mb) = (s[self.a].inverse, s[b].inverse);
            let impulse = scale(1. / (ma + mb), delta);
            let other = field(&mut s[b]);
            *other = sub(*other, scale(mb, impulse));
            scale(ma, impulse)
        } else {
            delta
        };
        let own = field(&mut s[self.a]);
        *own = add(*own, delta);
    }
}

struct Constraint<'a> {
    pair: Pair,
    manifold: &'a mut Manifold,
    friction: f32,
    bounce: f32,
}

fn velocity(links: &mut [Constraint<'_>], s: &mut [Sweep], warm: bool) {
    let mut impulses: Vec<_> = links
        .iter()
        .map(|c| {
            let point = &c.manifold.points[0];
            let (normal, _) = c.manifold.gap(point, c.pair.at(s));
            let v = dot(c.pair.velocity(s), normal);
            let back = if v < -BOUNCING { -c.bounce * v } else { 0. };
            (
                normal,
                right(normal),
                back,
                if warm { point.impulse } else { (0., 0.) },
            )
        })
        .collect();
    fn field(v: &mut Sweep) -> &mut Vec2 {
        &mut v.velocity
    }
    for (c, &(n, t, _, p)) in links.iter().zip(&impulses) {
        c.pair.apply(s, add(scale(p.0, n), scale(p.1, t)), field);
    }
    for _ in 0..VELOCITY_ITERATIONS {
        for (c, (normal, tangent, back, p)) in links.iter().zip(&mut impulses) {
            let pair = c.pair;
            let most = c.friction * p.0;
            let along = (p.1 - dot(pair.velocity(s), *tangent)).min(most).max(-most);
            pair.apply(s, scale(along - p.1, *tangent), field);
            let against = (p.0 - (dot(pair.velocity(s), *normal) - *back)).max(0.);
            pair.apply(s, scale(against - p.0, *normal), field);
            *p = (against, along);
        }
    }
    if warm {
        for (c, (_, _, _, p)) in links.iter_mut().zip(impulses) {
            c.manifold.points[0].impulse = p;
        }
    }
}

fn position(links: &[Constraint<'_>], s: &mut [Sweep], toi: bool) {
    let (iterations, factor, enough) = if toi {
        (20, 0.75, -1.5 * SLOP)
    } else {
        (POSITION_ITERATIONS, 0.2, -3. * SLOP)
    };
    for _ in 0..iterations {
        let mut least = 0f32;
        for c in links {
            for point in &c.manifold.points {
                let (normal, distance) = c.manifold.gap(point, c.pair.at(s));
                least = least.min(distance);
                let correction = (factor * (distance + SLOP)).clamp(-MAX_CORRECTION, 0.);
                c.pair.apply(s, scale(-correction, normal), |v| &mut v.end);
            }
        }
        if least >= enough {
            break;
        }
    }
}

fn synchronize(
    members: &mut [Member<'_>],
    s: &[Sweep],
    around: (&TileMap, &[Obstacle]),
    initial: Option<&[Vec2]>,
) {
    let bounds = |i: usize, h: &Hull| {
        if let Some(at) = initial {
            return (h.bounds(at[i]), (0., 0.));
        }
        let (from, to) = (sub(s[i].start, s[i].local), s[i].at());
        (h.bounds(from).joined(h.bounds(to)), sub(to, from))
    };
    let peers: Vec<_> = members
        .iter()
        .enumerate()
        .filter(|(_, m)| m.solid.meets(m.solid.layer))
        .map(|(i, m)| {
            let (area, way) = bounds(i, &m.hull);
            (
                Obstacle {
                    key: ObstacleKey::Unit(m.uid),
                    layer: m.solid.layer,
                    hull: m.hull.clone(),
                    material: m.solid.material,
                    peer: Some(i),
                },
                area.padded(way),
            )
        })
        .collect();
    for (i, m) in members.iter_mut().enumerate() {
        let (area, way) = bounds(i, &m.hull);
        let peers = &peers[peers.partition_point(|(o, _)| o.peer <= Some(i))..];
        let contacts = &mut m.contacts;
        contacts.synchronize(around, |layer| m.solid.meets(layer), area, way, peers);
        let Some(at) = initial else { continue };
        contacts.before_solve = contacts.created;
        let mut k = 0;
        while let Some(c) = contacts.list.get_mut(k) {
            if !Contacts::refresh(c, around.0, around.1, peers)
                || !m.solid.meets(c.other.layer)
                || !contacts.padded.unwrap().overlaps(&c.bounds)
            {
                contacts.list.swap_remove(k);
                continue;
            }
            let relative = Pair {
                a: i,
                b: c.other.peer,
            }
            .difference(|j| at[j]);
            if c.update(&m.hull, relative) {
                contacts.begun.push(c.other.key);
            }
            c.sub_steps = 0;
            k += 1;
        }
    }
}

// 58D988: resolve the impact first, then the newest contact of each body first.
fn constraints<'a>(
    members: &'a mut [Member<'_>],
    active: &[bool],
    first: Option<(usize, usize)>,
) -> Vec<Constraint<'a>> {
    let mut links = Vec::new();
    for (i, m) in members.iter_mut().enumerate().filter(|(i, _)| active[*i]) {
        let a = m.solid.material;
        for c in &mut m.contacts.list {
            let Some(manifold) = &mut c.manifold else {
                continue;
            };
            if c.other.peer.is_some_and(|j| !active[j]) {
                continue;
            }
            let b = c.other.material;
            let friction = if a.friction == b.friction {
                a.friction
            } else {
                (a.friction * b.friction).sqrt()
            };
            let key = (Some((i, c.born)) != first, i, Reverse(c.born));
            links.push((
                key,
                Constraint {
                    pair: Pair {
                        a: i,
                        b: c.other.peer,
                    },
                    manifold,
                    friction,
                    bounce: a.bounce.max(b.bounce),
                },
            ));
        }
    }
    links.sort_by_key(|(key, _)| *key);
    links.into_iter().map(|(_, c)| c).collect()
}

// 58F30C: both sweeps start at the later time, and either body can be the bullet.
fn soonest(members: &[Member<'_>], s: &[Sweep]) -> Option<(f32, usize, usize)> {
    let mut best = 1. - 10. * EPSILON;
    let mut hit = None;
    for (i, m) in members.iter().enumerate() {
        for (k, c) in m.contacts.list.iter().enumerate() {
            let pair = Pair {
                a: i,
                b: c.other.peer,
            };
            if c.sub_steps > MAX_SUB_STEPS
                || !(m.continuous || pair.b.is_some_and(|b| members[b].continuous))
            {
                continue;
            }
            let from = pair.b.map_or(s[i].done, |b| s[i].done.max(s[b].done));
            let at = |t| pair.difference(|j| s[j].interpolate(from, t));
            if let Some(part) = impact(&c.other.hull, &m.hull, at) {
                let time = from + (1. - from) * part;
                if time < best {
                    best = time;
                    hit = Some((time, i, k));
                }
            }
        }
    }
    hit
}

fn island(members: &[Member<'_>], seed: usize) -> Vec<bool> {
    let mut active = vec![false; members.len()];
    active[seed] = true;
    loop {
        let mut changed = false;
        for (i, m) in members.iter().enumerate() {
            for c in &m.contacts.list {
                if let Some(j) = c.other.peer.filter(|_| c.manifold.is_some()) {
                    if active[i] != active[j] {
                        active[i] = true;
                        active[j] = true;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return active;
        }
    }
}

impl Motion<'_> {
    pub(crate) fn step<T>(moving: &mut [(T, Self)], around: (&TileMap, &[Obstacle]), dt: f32) {
        if moving.is_empty() {
            return;
        }
        let mut members = Vec::new();
        let mut s = Vec::new();
        let mut initial = Vec::new();
        for (_, m) in moving.iter_mut() {
            let inverse = 1. / m.body.mass;
            let mut v = add(*m.velocity, scale(dt * inverse, m.force));
            if m.body.drag != 0. {
                v = scale(1. / (1. + dt * m.body.drag), v);
            }
            let Some(solid) = m.body.solid else {
                *m.velocity = limited(v, dt);
                *m.position = add(*m.position, scale(dt, *m.velocity));
                continue;
            };
            initial.push(*m.position);
            let start = add(*m.position, solid.centre);
            s.push(Sweep {
                local: solid.centre,
                start,
                end: start,
                done: 0.,
                velocity: v,
                inverse,
            });
            members.push(Member {
                uid: m.uid,
                solid,
                hull: solid.hull(),
                continuous: m.body.continuous,
                contacts: m.contacts,
            });
        }
        synchronize(&mut members, &s, around, Some(&initial));
        let mut solved = vec![false; s.len()];
        for i in 0..s.len() {
            if solved[i] {
                continue;
            }
            let active = island(&members, i);
            let mut links = constraints(&mut members, &active, None);
            velocity(&mut links, &mut s, true);
            for (j, v) in s.iter_mut().enumerate().filter(|(j, _)| active[*j]) {
                v.integrate(dt);
                solved[j] = true;
            }
            position(&links, &mut s, false);
        }
        synchronize(&mut members, &s, around, None);
        while let Some((time, i, k)) = soonest(&members, &s) {
            let hit = &mut members[i].contacts.list[k];
            hit.sub_steps += 1;
            let first = (i, hit.born);
            let mut active = vec![false; s.len()];
            active[i] = true;
            if let Some(j) = hit.other.peer {
                active[j] = true;
            }
            let at: Vec<_> = s.iter().map(|v| v.advance(time)).collect();
            for (a, m) in members.iter_mut().enumerate() {
                for c in &mut m.contacts.list {
                    let pair = Pair { a, b: c.other.peer };
                    if !active[a] && !pair.b.is_some_and(|j| active[j]) {
                        continue;
                    }
                    let relative = pair.difference(|j| sub(at[j], s[j].local));
                    if c.update(&m.hull, relative) {
                        m.contacts.begun.push(c.other.key);
                    }
                }
            }
            let active = island(&members, i);
            for (j, v) in s.iter_mut().enumerate().filter(|(j, _)| active[*j]) {
                v.end = at[j];
            }
            let mut links = constraints(&mut members, &active, Some(first));
            position(&links, &mut s, true);
            velocity(&mut links, &mut s, false);
            for (_, v) in s.iter_mut().enumerate().filter(|(j, _)| active[*j]) {
                v.start = v.end;
                v.done = time;
                v.integrate((1. - time) * dt);
            }
            synchronize(&mut members, &s, around, None);
        }
        for ((_, m), v) in moving
            .iter_mut()
            .filter(|(_, m)| m.body.solid.is_some())
            .zip(s)
        {
            *m.velocity = v.velocity;
            *m.position = v.at();
        }
    }
}
