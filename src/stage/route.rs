//! The routes of a battle and the maps that lead along them.
use super::map::{FOUR, MotionMode, TileMap};
use super::{GridPosition, RouteMap, RouteNode, Stage};
use crate::engine::Fp;
use crate::engine::heap::{Handle, Heap};
use crate::math::{Vec2, norm};
use std::cmp::Ordering;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// RouteData.CheckpointData.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CheckpointData {
    /// CheckpointType, whose class `parts::checkpoint::CHECKPOINTS` holds.
    pub(crate) kind: i32,
    pub(crate) time: f32,
    pub(crate) position: GridPosition,
    pub(crate) reach_offset: Vec2,
    pub(crate) random_offset: bool,
    pub(crate) reach_distance: f32,
}

impl CheckpointData {
    pub(crate) const MOVE: i32 = 0;
    pub(crate) const APPEAR_AT_POS: i32 = 6;

    /// The kinds that have a map of their own (2981488).
    fn has_map(&self) -> bool {
        matches!(self.kind, Self::MOVE | 8 | 10)
    }
}

/// Torappu.RouteData.
#[derive(Clone, Debug)]
pub(crate) struct RouteData {
    pub(crate) mode: MotionMode,
    pub(crate) start: GridPosition,
    pub(crate) end: GridPosition,
    pub(crate) spawn_offset: Vec2,
    pub(crate) spawn_random_range: Vec2,
    pub(crate) diagonal: bool,
    pub(crate) every_tile_center: bool,
    pub(crate) every_node_center: bool,
    pub(crate) every_checkpoint: bool,
    pub(crate) checkpoints: Vec<CheckpointData>,
}

impl RouteData {
    pub(crate) fn move_and_wait(&mut self, time: f32) {
        let point = CheckpointData {
            kind: CheckpointData::MOVE,
            time: 0.,
            position: self.end,
            reach_offset: (0., 0.),
            random_offset: false,
            reach_distance: 0.,
        };
        self.checkpoints.push(point);
        if time > 0. {
            self.checkpoints.push(CheckpointData {
                kind: 1,
                time,
                position: GridPosition { row: 0, col: 0 },
                ..point
            });
        }
    }

    /// One that the battle makes: its constructor (44350B0) allows diagonals and asks for nothing else.
    pub(crate) fn new(mode: MotionMode, start: GridPosition, end: GridPosition) -> Self {
        Self {
            mode,
            start,
            end,
            spawn_offset: (0., 0.),
            spawn_random_range: (0., 0.),
            diagonal: true,
            every_tile_center: false,
            every_node_center: false,
            every_checkpoint: false,
            checkpoints: Vec::new(),
        }
    }
}

/// Route.Node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Node {
    pub(crate) next: Option<GridPosition>,
    /// Where the way turns after the next nodes that lie in one line, or (0, 0).
    pub(crate) turn: Vec2,
    pub(crate) distance: i32,
    /// With the way that is left after this map.
    pub(crate) to_final: i32,
}

impl Node {
    pub(crate) fn valid(&self) -> bool {
        self.distance >= 0
    }
    /// GetSafeNextGrid (2983930) stays in `grid`, its own, if there is no way on.
    pub(crate) fn next_grid(&self, grid: GridPosition) -> GridPosition {
        self.next.unwrap_or(grid)
    }
    /// GetSafeNextDirection (2982340).
    pub(crate) fn heading(&self, grid: GridPosition) -> Vec2 {
        let ((a, b), (u, v)) = (grid.center(), self.next_grid(grid).center());
        norm((u - a, v - b))
    }
}

type NextMap = Vec<Node>;

/// The maps of a route for one PathCostProfile.
#[derive(Clone, Default)]
struct Maps {
    target: NextMap,
    points: Vec<Option<NextMap>>,
}

/// Torappu.Battle.Route.
#[derive(Clone)]
pub(crate) struct Route {
    pub(crate) data: Arc<RouteData>,
    /// By PathCostProfile. That of nobody, 0, is always there.
    maps: BTreeMap<u8, Maps>,
}

pub(crate) type RouteRef = Handle<Route>;

impl Route {
    fn build(map: &TileMap, data: RouteData, profiles: impl IntoIterator<Item = u8>) -> Self {
        let maps = profiles
            .into_iter()
            .map(|p| (p, Maps::build(map, &data, p)));
        Self {
            maps: maps.collect(),
            data: Arc::new(data),
        }
    }

    /// GetTargetNextMap (29835CC) and GetCheckpointNextMap (2983358). `None` where a point has no map.
    pub(crate) fn node(
        &self,
        tiles: &TileMap,
        profile: u8,
        map: RouteMap,
        at: GridPosition,
    ) -> Option<Node> {
        let maps = &self.maps[&profile];
        let nodes = match map {
            RouteMap::Target => &maps.target,
            RouteMap::Checkpoint(i) => maps.points.get(i)?.as_ref()?,
        };
        tiles.contains(at).then(|| nodes[tiles.index(at)])
    }

    /// GetDistToFinal (2981664) from its start.
    pub(crate) fn distance(&self, tiles: &TileMap) -> f32 {
        let map = match self.data.checkpoints.is_empty() {
            true => RouteMap::Target,
            false => RouteMap::Checkpoint(0),
        };
        let node = self.node(tiles, 0, map, self.data.start);
        node.map_or(-1., |node| node.to_final as f32)
    }

    /// CheckReachable (2982E50): the last place where one appears counts as the start. It looks at the
    /// map of the end only.
    pub(crate) fn reachable(&self, tiles: &TileMap, avoid: bool, ignore_start: bool) -> bool {
        let points = self.data.checkpoints.iter();
        let mut appears = points.filter(|p| p.kind == CheckpointData::APPEAR_AT_POS);
        let start = appears.next_back().map_or(self.data.start, |p| p.position);
        let Some(node) = self.node(tiles, 0, RouteMap::Target, start) else {
            return false;
        };
        let own = if ignore_start {
            tiles.tile(start).cost
        } else {
            0
        };
        node.valid() && (!avoid || node.distance - own < TileMap::OBSTACLE)
    }
}

/// The routes of `Battle.Map`. A route that is in none of these lists, as each cursor that is made anew
/// has one, is not rebuilt when tiles change (296DE88, 2968D64).
#[derive(Clone, Default)]
pub(crate) struct Routes {
    all: Heap<Route>,
    endpoints: [Option<Vec<GridPosition>>; 2],
    pub(crate) level: Vec<Option<RouteRef>>,
    pub(crate) extra: Vec<Option<RouteRef>>,
    pub(crate) runtime: BTreeMap<u32, RouteRef>,
    trace: BTreeMap<(MotionMode, i32, i32), RouteRef>,
    pub(crate) runtime_extra: BTreeMap<(i32, i32), RouteRef>,
    /// m_batchDirtyMask, by MotionMask.
    dirty: u8,
    pub(crate) batching: bool,
}

impl Routes {
    pub(crate) fn get(&self, route: &RouteRef) -> &Route {
        self.all.get(route)
    }

    pub(crate) fn set_start(&mut self, route: &RouteRef, at: GridPosition) -> GridPosition {
        std::mem::replace(
            &mut Arc::make_mut(&mut self.all.get_mut(route).data).start,
            at,
        )
    }
    // 2971FE4 sorts the same cached list each time, so earlier ties affect later requests.
    pub(crate) fn nearest(
        &mut self,
        map: &TileMap,
        from: GridPosition,
        start: bool,
        mode: MotionMode,
        avoid: bool,
        ignore_start: bool,
    ) -> Option<(GridPosition, RouteRef)> {
        let slot = usize::from(start);
        let candidates = self.endpoints[slot].get_or_insert_with(|| {
            (0..map.height as i32)
                .flat_map(|row| (0..map.width as i32).map(move |col| GridPosition { row, col }))
                .filter(|&p| {
                    let tile = map.tile(p);
                    if start {
                        tile.key.contains("tile_start")
                    } else {
                        tile.key.contains("tile_end")
                    }
                })
                .collect()
        });
        let distance = |p: &GridPosition| from.row.abs_diff(p.row) + from.col.abs_diff(p.col);
        crate::sort::legacy_sort(candidates, |a, b| distance(a).cmp(&distance(b)));
        for i in 0..candidates.len() {
            let end = self.endpoints[slot].as_ref().unwrap()[i];
            let mut data = RouteData::new(mode, from, end);
            data.every_checkpoint = true;
            let route = self.generate(map, data);
            if self.get(&route).reachable(map, avoid, ignore_start) {
                return Some((end, route));
            }
        }
        None
    }

    /// GenerateRuntimeRoute (296DE88).
    pub(crate) fn generate(&mut self, map: &TileMap, data: RouteData) -> RouteRef {
        self.all.insert(Route::build(map, data, [0]))
    }

    /// 296DCF8, 296E34C: a second generation mutates the route, not the cursors' saved data.
    pub(crate) fn rebuild(
        &mut self,
        map: &TileMap,
        data: RouteData,
        old: Option<RouteRef>,
    ) -> RouteRef {
        if let Some(route) = old {
            let current = self.all.get_mut(&route);
            *current = Route::build(map, data, current.maps.keys().copied());
            route
        } else {
            self.generate(map, data)
        }
    }

    /// GenerateRuntimeTraceRoute (296E128). The first request alone decides whether to wait.
    pub(crate) fn generate_trace(
        &mut self,
        map: &TileMap,
        to: GridPosition,
        mode: MotionMode,
        wait: bool,
    ) -> RouteRef {
        let key = (mode, to.row, to.col);
        if let Some(route) = self.trace.get(&key) {
            return route.clone();
        }
        let zero = GridPosition { row: 0, col: 0 };
        let mut data = RouteData::new(mode, zero, to);
        if wait {
            data.move_and_wait(f32::MAX);
        }
        let route = self.generate(map, data);
        self.trace.insert(key, route.clone());
        route
    }

    /// _GetOrCreateProfiledNextMaps (29833A4).
    pub(crate) fn profile(&mut self, map: &TileMap, route: &RouteRef, profile: u8) {
        let route = self.all.get_mut(route);
        let build = || Maps::build(map, &route.data, profile);
        route.maps.entry(profile).or_insert_with(build);
    }
}

impl Routes {
    /// AccumulateDirtyRoutes (29691FC).
    /// 2968C68: enableBattleBatchTileUpdate is set in the measured client.
    pub(crate) fn begin_batch(&mut self) {
        self.dirty = 0;
        self.batching = true;
    }
    pub(crate) fn end_batch(&mut self, map: &TileMap, update: bool) {
        self.batching = false;
        if update {
            self.update_dirty(map);
        } else {
            self.dirty = 0;
        }
    }
    pub(crate) fn dirty(&mut self, mask: u8) {
        self.dirty |= mask;
    }

    /// The end of a batch of changes to the tiles.
    pub(crate) fn update_dirty(&mut self, map: &TileMap) {
        let dirty = std::mem::take(&mut self.dirty);
        for mode in [MotionMode::Walk, MotionMode::Fly] {
            if dirty & mode.bit() != 0 {
                self.update(map, mode);
            }
        }
    }

    /// UpdateRoutes (2968D64).
    fn update(&mut self, map: &TileMap, mode: MotionMode) {
        let listed = self.level.iter().chain(&self.extra).flatten();
        let listed = listed.chain(self.runtime.values());
        let listed = listed.chain(self.trace.values());
        for route in listed.chain(self.runtime_extra.values()) {
            let own = self.all.get_mut(route);
            if own.data.mode == mode {
                for (&profile, maps) in &mut own.maps {
                    *maps = Maps::build(map, &own.data, profile);
                }
            }
        }
    }

    /// Map.CheckAllRoutesReachable (2969538). It does not look at those that trace somebody.
    pub(crate) fn all_reachable(&self, map: &TileMap, avoid: bool, ignore_start: bool) -> bool {
        let listed = self.level.iter().chain(&self.extra).flatten();
        let mut listed = listed.chain(self.runtime.values());
        listed.all(|route| self.get(route).reachable(map, avoid, ignore_start))
    }
}

impl Stage {
    /// Map.TryCalculatePathFindingDistance (296E58C) on the map as it is now: how far `start` is from `to` for one
    /// that asks for the `profile`.
    pub(crate) fn path_distance(
        &self,
        mode: MotionMode,
        to: GridPosition,
        start: GridPosition,
        profile: u8,
    ) -> Option<i32> {
        if !self.map.contains(start) {
            return None;
        }
        let nodes = generate(&self.map, to, &RouteData::new(mode, start, to), profile);
        let node = nodes[self.map.index(start)];
        node.valid().then_some(node.distance)
    }
    /// Map.CheckReachable (29697C8), whose map leads to `from`. With `avoid` nothing between the two is like an
    /// obstacle; `to` itself can be (297FF14).
    pub(crate) fn reachable(
        &self,
        mode: MotionMode,
        from: GridPosition,
        to: GridPosition,
        avoid: bool,
    ) -> bool {
        let distance = self.path_distance(mode, from, to, 0);
        distance
            .is_some_and(|distance| !avoid || distance - self.map.tile(to).cost < TileMap::OBSTACLE)
    }
    /// Map.TryGetInitialLOrR (2969F14): the side of `column` on which the routes start, unless they
    /// start on both or all in it.
    pub(crate) fn starts_beside(&self, column: i32) -> Option<Ordering> {
        let sides = self.routes.level.iter().flatten();
        let sides = sides.map(|route| self.routes.get(route).data.start.col.cmp(&column));
        let mut sides = sides.filter(|side| side.is_ne());
        let first = sides.next()?;
        sides.all(|side| side == first).then_some(first)
    }

    pub fn route_node(
        &self,
        route_index: usize,
        map: RouteMap,
        position: GridPosition,
    ) -> Option<RouteNode> {
        let route = self.routes.level.get(route_index)?.as_ref()?;
        let node = self.routes.get(route).node(&self.map, 0, map, position)?;
        Some(RouteNode {
            next: node.next,
            distance: node.distance,
        })
    }
}

impl Maps {
    /// _ReconstructNextMapInto (29817FC): the end first and then the points from the last one on.
    fn build(map: &TileMap, data: &RouteData, profile: u8) -> Self {
        let mut target = generate(map, data.end, data, profile);
        turns(map, &mut target, data.end, None);
        let mut points: Vec<Option<NextMap>> = vec![None; data.checkpoints.len()];
        // The map that comes after the one in hand, and where one appears between the two.
        let (mut later, mut appears) = (None::<usize>, None::<GridPosition>);
        for (i, point) in data.checkpoints.iter().enumerate().rev() {
            if !point.has_map() {
                if point.kind == CheckpointData::APPEAR_AT_POS {
                    appears = Some(point.position);
                }
                continue;
            }
            let mut own = generate(map, point.position, data, profile);
            let next = later.map_or(&target, |i| points[i].as_ref().expect("a later map"));
            // Nobody turns towards a place that is not beside this one.
            let link = appears.is_none().then_some(&next[..]);
            turns(map, &mut own, point.position, link);
            let from = appears.take().unwrap_or(point.position);
            // _ComplementFinalDistance (2981D68).
            let tail = next[map.index(from)].to_final;
            for node in own.iter_mut().filter(|node| node.valid()) {
                node.to_final = node.distance.wrapping_add(tail);
            }
            (points[i], later) = (Some(own), Some(i));
        }
        Self { target, points }
    }
}

/// SPFA.GenerateNextMap (297EDF4, 297F3A4).
fn generate(map: &TileMap, target: GridPosition, data: &RouteData, profile: u8) -> NextMap {
    let mode = data.mode;
    let nobody = Node {
        next: None,
        turn: (0., 0.),
        distance: -1,
        to_final: -1,
    };
    let mut nodes = vec![nobody; map.height * map.width];
    if !map.passable(target, mode) {
        return nodes;
    }
    let mut open = vec![false; nodes.len()];
    nodes[map.index(target)].distance = 0;
    open[map.index(target)] = true;
    let mut queue = VecDeque::from([target]);
    while let Some(p) = queue.pop_front() {
        let i = map.index(p);
        open[i] = false;
        for (to, (dr, dc)) in FOUR.into_iter().enumerate() {
            let q = GridPosition {
                row: p.row + dr,
                col: p.col + dc,
            };
            // CheckPassableGoto 297F8BC: from there back to here.
            if !map.goes(q, mode, (to + 2) % 4) {
                continue;
            }
            let cost = match mode {
                MotionMode::Walk => map.tile(q).move_cost(profile),
                MotionMode::Fly => 1,
            };
            let distance = nodes[i].distance.wrapping_add(cost);
            let j = map.index(q);
            if nodes[j].valid() && distance >= nodes[j].distance {
                continue;
            }
            (nodes[j].next, nodes[j].distance) = (Some(p), distance);
            if !open[j] {
                open[j] = true;
                queue.push_back(q);
            }
        }
    }
    // Earlier cells in row-major order already have shortened pointers.
    let ray = Ray {
        map,
        nodes: &[],
        mode,
        profile,
    };
    for i in 0..nodes.len() {
        nodes[i].to_final = nodes[i].distance;
        let Some(mut q) = nodes[i].next else { continue };
        let p = GridPosition {
            row: (i / map.width) as i32,
            col: (i % map.width) as i32,
        };
        while let Some(b) = nodes[map.index(q)].next {
            let clear = if data.diagonal {
                Ray {
                    nodes: &nodes,
                    ..ray
                }
                .clear(p, b)
            } else {
                // _RaycastSegmentLine (2980918).
                p.row == b.row || p.col == b.col
            };
            if !clear {
                break;
            }
            q = b;
        }
        nodes[i].next = Some(q);
    }
    nodes
}

/// _GenerateNextTurn (2981B08) with `_GetNextTurn` (2983600): the first direction on the way that differs
/// from that of the node. `next` is the map that goes on from `target`.
fn turns(map: &TileMap, nodes: &mut [Node], target: GridPosition, next: Option<&[Node]>) {
    let after = next.map(|next| next[map.index(target)]);
    let mut done = vec![false; nodes.len()];
    done[map.index(target)] = true;
    nodes[map.index(target)].turn = after.map_or((0., 0.), |node| node.turn);
    let mut way = Vec::new();
    for i in 0..nodes.len() {
        let mut at = GridPosition {
            row: (i / map.width) as i32,
            col: (i % map.width) as i32,
        };
        let turn = loop {
            let own = map.index(at);
            if std::mem::replace(&mut done[own], true) {
                break nodes[own].turn;
            }
            way.push(own);
            let Some(next) = nodes[own].next else {
                break (0., 0.);
            };
            let (heading, turn, last) = match after {
                Some(after) if next == target => (
                    nodes[own].heading(at),
                    after.heading(target),
                    Some(after.turn),
                ),
                _ => {
                    let on = nodes[map.index(next)].heading(next);
                    (nodes[own].heading(at), on, None)
                }
            };
            let (dx, dy) = (turn.0 - heading.0, turn.1 - heading.1);
            if dx * dx + dy * dy >= 1e-10 {
                break turn;
            }
            if let Some(turn) = last {
                break turn;
            }
            at = next;
        };
        for own in way.drain(..) {
            nodes[own].turn = turn;
        }
    }
}

#[derive(Clone, Copy)]
struct Ray<'a> {
    map: &'a TileMap,
    nodes: &'a [Node],
    mode: MotionMode,
    profile: u8,
}

impl Ray<'_> {
    /// CheckObstacleLikeOrInvalid (2980B3C).
    fn bad(&self, p: GridPosition) -> bool {
        let own = self.map.tile(p);
        !self.nodes[self.map.index(p)].valid()
            || self.mode == MotionMode::Walk && own.obstacle_like(self.profile)
    }

    /// _RaycastBresenhamLine (29801E8).
    fn clear(&self, a: GridPosition, b: GridPosition) -> bool {
        let steep = (b.row - a.row).abs() > (b.col - a.col).abs();
        let axes = |p: GridPosition| {
            if steep {
                (p.row, p.col)
            } else {
                (p.col, p.row)
            }
        };
        let cell = |x, y| {
            if steep {
                GridPosition { row: x, col: y }
            } else {
                GridPosition { row: y, col: x }
            }
        };
        let (mut start, mut end) = (axes(a), axes(b));
        if start.0 > end.0 {
            std::mem::swap(&mut start, &mut end);
        }
        let ((x0, y0), (x1, y1)) = (start, end);
        let d = x1 - x0;
        let m = (y1 - y0).abs();
        let step = if y0 < y1 { 1 } else { -1 };
        // _CheckRectangeAllClear (29809E0).
        if m <= 1 {
            for row in a.row.min(b.row)..=a.row.max(b.row) {
                for col in a.col.min(b.col)..=a.col.max(b.col) {
                    if self.bad(GridPosition { row, col }) {
                        return false;
                    }
                }
            }
        }
        // Along the longer axis (UP or RIGHT) and across it, as numbers of FOUR.
        let along = if steep { 0 } else { 1 };
        let across = (if steep { 1 } else { 0 }) + if step > 0 { 0 } else { 2 };
        let goes = |p, to| self.map.goes(p, self.mode, to);
        let mut error = -d;
        let mut y = y0;
        for x in x0..=x1 {
            // 2980598 asks the last one too.
            if self.bad(cell(x, y)) || !goes(cell(x, y), along) {
                return false;
            }
            error += 2 * m;
            if error >= 0 && x < x1 {
                let (beside, ahead) = (cell(x, y + step), cell(x + 1, y));
                if self.bad(beside)
                    || self.bad(ahead)
                    || !goes(cell(x, y), across)
                    || !goes(ahead, across)
                    || !goes(beside, along)
                {
                    return false;
                }
                y += step;
                error -= 2 * d;
            }
        }
        true
    }
}

/// How long a point waits.
pub(crate) fn seconds(point: &CheckpointData) -> Fp {
    Fp::from_float(point.time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(row: i32, col: i32) -> GridPosition {
        GridPosition { row, col }
    }

    fn point(kind: i32, position: GridPosition) -> CheckpointData {
        CheckpointData {
            kind,
            time: 0.,
            position,
            reach_offset: (0., 0.),
            random_offset: false,
            reach_distance: 0.,
        }
    }

    /// The maps of a route, asked for by cell.
    fn made(map: &TileMap, data: RouteData) -> impl Fn(RouteMap, GridPosition) -> Node {
        let mut routes = Routes::default();
        let route = routes.generate(map, data);
        let map = map.clone();
        move |which, cell| routes.get(&route).node(&map, 0, which, cell).unwrap()
    }

    #[test]
    fn a_route_without_diagonals_still_joins_the_cells_of_a_line() {
        let map = TileMap::open(3, 3);
        let mut data = RouteData::new(MotionMode::Walk, at(0, 0), at(0, 2));
        data.diagonal = false;
        let node = made(&map, data);
        assert_eq!(node(RouteMap::Target, at(0, 0)).next, Some(at(0, 2)));
        // The other cells go to the corner first, and turn there.
        let corner = node(RouteMap::Target, at(2, 0));
        assert_eq!((corner.next, corner.distance), (Some(at(2, 2)), 4));
        assert_eq!(corner.turn, (0., -1.));
    }

    #[test]
    fn the_points_add_up_and_one_who_appears_goes_on_from_there() {
        let map = TileMap::open(1, 9);
        let mut data = RouteData::new(MotionMode::Walk, at(0, 0), at(0, 8));
        data.checkpoints = vec![point(0, at(0, 1)), point(0, at(0, 3))];
        let node = made(&map, data.clone());
        let first = node(RouteMap::Checkpoint(0), at(0, 0));
        assert_eq!((first.distance, first.to_final), (1, 8));
        data.checkpoints.insert(1, point(5, at(0, 0)));
        data.checkpoints.insert(2, point(6, at(0, 2)));
        let node = made(&map, data);
        let first = node(RouteMap::Checkpoint(0), at(0, 0));
        assert_eq!((first.distance, first.to_final), (1, 7));
        assert_eq!(first.turn, (0., 0.));
    }

    // 2968C68 and 26F08xx: both writes change the cells now and share a single pending walk rebuild.
    #[test]
    fn opening_route_batch_defers_and_combines_preset_changes() {
        let mut map = TileMap::open(1, 4);
        let mut routes = Routes::default();
        let walk = routes.generate(&map, RouteData::new(MotionMode::Walk, at(0, 0), at(0, 3)));
        routes.level = vec![Some(walk)];
        routes.begin_batch();
        for col in [1, 2] {
            map.tile_mut(at(0, col)).cost = 1000;
            routes.dirty(MotionMode::Walk.bit());
            assert!(routes.all_reachable(&map, true, false));
        }
        assert_eq!(routes.dirty, MotionMode::Walk.bit());
        routes.end_batch(&map, true);
        assert_eq!(routes.dirty, 0);
        assert!(!routes.batching);
        assert!(!routes.all_reachable(&map, true, false));
        for col in [1, 2] {
            map.tile_mut(at(0, col)).cost = 1;
            routes.dirty(MotionMode::Walk.bit());
            routes.update_dirty(&map);
            assert_eq!(routes.all_reachable(&map, true, false), col == 2);
        }
    }

    #[test]
    fn endpoint_starts_are_not_the_birth_delay_tiles() {
        let mut map = TileMap::open(1, 3);
        map.tile_mut(at(0, 0)).key = "tile_flystart".into();
        map.tile_mut(at(0, 0)).starts = true;
        map.tile_mut(at(0, 2)).key = "tile_start_cooperate".into();
        let mut routes = Routes::default();
        assert_eq!(
            routes
                .nearest(&map, at(0, 0), true, MotionMode::Fly, true, false)
                .unwrap()
                .0,
            at(0, 2)
        );
    }
    #[test]
    fn endpoint_order_survives_ties_but_not_across_clones() {
        let mut map = TileMap::open(5, 5);
        let (blocked, left, right) = (at(1, 2), at(2, 0), at(2, 4));
        for p in [blocked, left, right] {
            map.tile_mut(p).key = "special_tile_end_1".into();
        }
        map.tile_mut(blocked).passable = 0;
        map.tile_mut(blocked).goes = [0, 0];
        let mut routes = Routes::default();
        let nearest = |r: &mut Routes, p| {
            r.nearest(&map, p, false, MotionMode::Walk, true, false)
                .unwrap()
                .0
        };
        // The legacy partition swaps equal keys too.
        assert_eq!(nearest(&mut routes, at(2, 2)), right);
        let mut fork = routes.clone();
        assert_eq!(nearest(&mut fork, at(2, 1)), left);
        assert_eq!(nearest(&mut fork, at(2, 2)), right);
        assert_eq!(nearest(&mut routes, at(2, 2)), left);
        assert_eq!(
            routes.endpoints[0].as_deref().unwrap(),
            [blocked, left, right]
        );
    }
    #[test]
    fn a_wall_hides_the_end_and_an_obstacle_only_for_those_who_avoid_it() {
        let mut map = TileMap::open(1, 3);
        let mut routes = Routes::default();
        let data = |mode| RouteData::new(mode, at(0, 0), at(0, 2));
        let (walk, fly) = (
            routes.generate(&map, data(MotionMode::Walk)),
            routes.generate(&map, data(MotionMode::Fly)),
        );
        routes.level = vec![Some(walk.clone()), None, Some(fly)];
        assert!(routes.all_reachable(&map, true, false));
        map.tile_mut(at(0, 1)).cost = 1000;
        // Nothing sees the change before the batch ends.
        assert!(routes.all_reachable(&map, true, false));
        routes.dirty(MotionMode::Walk.bit());
        routes.update_dirty(&map);
        assert!(!routes.all_reachable(&map, true, false));
        assert!(routes.all_reachable(&map, false, false));
        // One of the wall's own is left out only as the start.
        map.tile_mut(at(0, 1)).cost = 1;
        map.tile_mut(at(0, 0)).cost = 1000;
        routes.dirty(MotionMode::Walk.bit());
        routes.update_dirty(&map);
        assert!(!routes.all_reachable(&map, true, false));
        assert!(routes.all_reachable(&map, true, true));
        // A route of its own keeps what it was built with.
        let own = routes.generate(&map, data(MotionMode::Walk));
        map.tile_mut(at(0, 1)).passable = 0;
        routes.dirty(MotionMode::Walk.bit());
        routes.update_dirty(&map);
        assert!(!routes.get(&walk).reachable(&map, false, false));
        assert!(routes.get(&own).reachable(&map, false, false));
        // One that traces somebody is made once for each cell.
        let trace = routes.generate_trace(&map, at(0, 2), MotionMode::Walk, false);
        assert!(trace == routes.generate_trace(&map, at(0, 2), MotionMode::Walk, true));
        assert!(routes.get(&trace).data.checkpoints.is_empty());
        let fly = routes.generate_trace(&map, at(0, 2), MotionMode::Fly, true);
        assert!(trace != fly);
        assert_eq!(
            routes.get(&fly).data.checkpoints[1].time.to_bits(),
            0x7f7fffff
        );
    }
    /// 297189C: an edge stops both ways across it, for its own modes, and the shortcuts past it (2980598).
    #[test]
    fn an_edge_is_closed_from_both_sides_for_its_modes() {
        use MotionMode::{Fly, Walk};
        let distance = |map: &TileMap, mode, from, to| {
            let node = made(map, RouteData::new(mode, from, to));
            let node = node(RouteMap::Target, from);
            (node.distance, node.next == Some(to))
        };
        let (left, right) = (at(0, 0), at(0, 2));
        let free = TileMap::open(2, 3);
        assert_eq!(distance(&free, Walk, left, right), (2, true));
        for (tile, to) in [(at(0, 1), 1), (at(0, 2), 3)] {
            let mut map = free.clone();
            map.close_edge(tile, to, Walk.bit());
            for (from, to) in [(left, right), (right, left)] {
                assert_eq!(distance(&map, Walk, from, to), (4, false), "{to:?}");
                assert_eq!(distance(&map, Fly, from, to), (2, true), "{to:?}");
            }
            // Nobody looks across the edge from the other row either.
            let node = made(&map, RouteData::new(Walk, at(1, 0), right));
            assert_ne!(node(RouteMap::Target, at(1, 0)).next, Some(right));
            assert_eq!(map.walls().count(), 1);
        }
        // Only an edge for those who fly alone has no collider.
        let mut map = free.clone();
        map.close_edge(at(0, 1), 1, Fly.bit());
        assert_eq!(distance(&map, Walk, left, right), (2, true));
        assert_eq!(map.walls().count(), 0);
        map.close_edge(at(0, 1), 1, 0);
        assert_eq!(map.walls().count(), 1);
    }
}
