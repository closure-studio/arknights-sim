//! What the cursors of an enemy do in the battle.
use super::BattleController;
use crate::engine::{Fp, InstanceId, LegacyRandom};
use crate::entity::cursor::{At, Cursor, CursorOptions, Slot};
use crate::math::{Vec2, norm, within};
use crate::parts::checkpoint::{Here, Point, cell};
use crate::parts::cursor::{CursorClass, DirectionCursor, TracePositionCursor};
use crate::stage::map::{MotionMode, TileMap};
use crate::stage::route::RouteRef;
use crate::stage::{GridPosition, RouteMap, Stage};
use std::sync::Arc;

const REACH: f32 = f32::from_bits(0x3d4c_cccd);
const STABLY: f32 = 0.25;

impl BattleController {
    pub(crate) fn stage(&self) -> &Stage {
        self.game().expect("a battle that runs").stage()
    }
    pub(crate) fn map(&self) -> &TileMap {
        &self.stage().map
    }
    /// Battle.Map.random.
    pub(crate) fn map_random(&mut self) -> &mut LegacyRandom {
        &mut self.running_game().map_random
    }
    /// GetDirectionToGoBackFromInvalidPos 2971B04.
    pub(crate) fn go_back(&self, (x, y): Vec2) -> Vec2 {
        self.map().go_back(GridPosition::from_vector_position(x, y))
    }

    pub(crate) fn has_cursor(&self, at: At) -> bool {
        self.enemy(at.id).cursors[at.slot as usize].is_some()
    }
    pub(crate) fn cursor(&self, at: At) -> &Cursor {
        if !self.is_enemy(at.id) {
            return &self.route_preview(at.id).cursor;
        }
        let own = &self.enemy(at.id).cursors[at.slot as usize];
        own.as_ref().expect("a cursor that has been made")
    }
    pub(crate) fn cursor_mut(&mut self, at: At) -> &mut Cursor {
        if !self.is_enemy(at.id) {
            return &mut self.preview_mut(at.id).cursor;
        }
        let own = &mut self.enemy_mut(at.id).cursors[at.slot as usize];
        own.as_mut().expect("a cursor that has been made")
    }
    /// GetLocatorPosition 297C77C.
    pub(crate) fn locator(&self, at: At) -> Vec2 {
        let (x, y) = if self.is_enemy(at.id) {
            self.enemy(at.id).map_position()
        } else {
            self.route_preview(at.id).position
        };
        let (u, v) = self.cursor(at).offset;
        (x + u, y + v)
    }
    pub(crate) fn here(&self, at: At, index: usize) -> Here<'_> {
        Here {
            stage: self.stage(),
            cursor: self.cursor(at),
            index,
            locator: self.locator(at),
            now: self.fixed_play_time(),
            player_time: self.user_fixed_play_time().0,
            boss_wave: self.mode.boss_waves(self).map(|p| p.0),
        }
    }

    /// The constructor of DirectionCursor 297532C. The cursor takes its slot only when its first point has
    /// begun, so what that one does still finds the one that was there.
    pub(crate) fn start_cursor(
        &mut self,
        at: At,
        class: Arc<dyn CursorClass>,
        route: RouteRef,
        offset: Vec2,
        options: CursorOptions,
    ) {
        let enemy = self.enemy(at.id);
        let (position, profile, snapshot) = (enemy.map_position(), enemy.profile, enemy.snapshot);
        let game = self.running_game();
        let stage = &mut game.stage;
        stage.routes.profile(&stage.map, &route, profile);
        let mut cursor = Cursor::new(stage, class, route, offset, options, position, profile);
        cursor.snapshot = snapshot;
        let new = At {
            slot: Slot::New,
            ..at
        };
        self.enemy_mut(at.id).cursors[Slot::New as usize] = Some(cursor);
        self.reset_cursor(new);
        let (x, y) = self.enemy(at.id).map_position();
        self.cursor_mut(new).next_grid = GridPosition::from_vector_position(x, y);
        let cursors = &mut self.enemy_mut(at.id).cursors;
        cursors[at.slot as usize] = cursors[Slot::New as usize].take();
    }

    /// OnRouteChanged 297701C.
    pub(crate) fn change_route(&mut self, at: At, route: RouteRef) {
        let profile = self.cursor(at).profile;
        let stage = &mut self.running_game().stage;
        stage.routes.profile(&stage.map, &route, profile);
        let data = Arc::clone(&stage.routes.get(&route).data);
        let cursor = self.cursor_mut(at);
        cursor.tile_centers |= data.every_tile_center;
        cursor.node_centers |= data.every_node_center;
        cursor.points = data.checkpoints.iter().copied().map(Point::new).collect();
        (cursor.route, cursor.data) = (route, data);
        self.reset_cursor(at);
    }

    pub(crate) fn reset_cursor(&mut self, at: At) {
        let class = Arc::clone(&self.cursor(at).class);
        class.reset(self, at);
    }
    /// BasicCursor.Reset 297728C.
    pub(crate) fn rewind(&mut self, at: At) {
        self.cursor_mut(at).index = 0;
        self.enter_point(at);
    }
    /// _MoveNext 2977334.
    pub(crate) fn move_next(&mut self, at: At) {
        let cursor = self.cursor_mut(at);
        if cursor.index < cursor.points.len() {
            cursor.index = cursor.peek(cursor.index);
            self.enter_point(at);
        }
    }
    fn enter_point(&mut self, at: At) {
        let cursor = self.cursor_mut(at);
        cursor.set_moves_only(cursor.moves_only);
        let index = cursor.index;
        if let Some(point) = cursor.points.get(index) {
            point.class.begin(self, at, index);
        }
    }

    /// OnTick 297C424.
    pub(crate) fn tick_cursor(&mut self, at: At, dt: Fp, checks: bool) {
        let (locator, index) = (self.locator(at), self.cursor(at).index);
        if index >= self.cursor(at).points.len() {
            return;
        }
        let leads = self.cursor(at).leads(self.stage(), index, locator);
        let point = &mut self.cursor_mut(at).points[index];
        let class = point.class;
        class.tick(point, leads, dt);
        if checks && class.reached(&self.here(at, index)) {
            self.move_next(at);
        }
    }

    pub(crate) fn next_direction(&mut self, at: At) -> Vec2 {
        let class = Arc::clone(&self.cursor(at).class);
        class.direction(self, at)
    }

    /// _GetNextGrid 297AB50.
    fn next_grid(&mut self, at: At, grid: GridPosition) -> GridPosition {
        let cursor = self.cursor_mut(at);
        let point = cursor.ahead(|own, i| own.points[i].class.moves());
        let cursor = self.cursor(at);
        match point {
            Some(index) => {
                let class = cursor.points[index].class;
                class.next_grid(&self.here(at, index), grid)
            }
            None => cursor
                .node(self.stage(), RouteMap::Target, grid)
                .map_or(grid, |node| node.next_grid(grid)),
        }
    }

    /// The centre to which it goes before it looks at its points (2975C78-F98, 297A6AC-9B0). One without
    /// points goes from node to node.
    pub(crate) fn center_first(&mut self, at: At, grid: GridPosition) -> Option<Vec2> {
        let locator = self.locator(at);
        let cursor = self.cursor_mut(at);
        let key = |grid: GridPosition| (grid.row, grid.col);
        if cursor.tile_centers {
            if !cursor.visited.contains(&key(grid)) {
                if !within(locator, grid.center(), REACH) {
                    return Some(grid.center());
                }
                cursor.visited.insert(key(grid));
            }
            return None;
        }
        let by_node = cursor.node_centers;
        if !by_node && !cursor.points.is_empty() {
            return None;
        }
        if !by_node {
            return self.node_first(at, grid, STABLY);
        }
        let next = self.near_node(at, grid);
        if self.cursor(at).visited.contains(&key(next)) {
            return None;
        }
        if !within(locator, next.center(), REACH) {
            return Some(next.center());
        }
        self.cursor_mut(at).visited.insert(key(next));
        let next = self.next_grid(at, next);
        self.cursor_mut(at).next_grid = next;
        None
    }

    /// m_nextGrid, which starts again from `grid` once it is there no more.
    fn near_node(&mut self, at: At, grid: GridPosition) -> GridPosition {
        if grid != self.cursor(at).next_grid {
            let next = self.next_grid(at, grid);
            self.cursor_mut(at).next_grid = next;
        }
        self.cursor(at).next_grid
    }
    /// From node to node (visitEveryNodeStably): each until it is `reach` away.
    pub(crate) fn node_first(&mut self, at: At, grid: GridPosition, reach: f32) -> Option<Vec2> {
        let next = self.near_node(at, grid);
        if !self.map().passable(next, self.cursor(at).data.mode) {
            return None;
        }
        if !within(self.locator(at), next.center(), reach) {
            return Some(next.center());
        }
        let next = self.next_grid(at, next);
        self.cursor_mut(at).next_grid = next;
        None
    }

    /// _GetNextTarget 297A57C.
    pub(crate) fn next_target(&mut self, at: At) -> Vec2 {
        let locator = self.locator(at);
        let Some(grid) = cell(self.map(), locator) else {
            // SB3: prediction needs a point, whereas direction returns the correction itself.
            let (x, y) = self.go_back(locator);
            return (locator.0 + x, locator.1 + y);
        };
        let class = Arc::clone(&self.cursor(at).class);
        if let Some(center) = class.first(self, at, grid, false) {
            return center;
        }
        let cursor = self.cursor_mut(at);
        match cursor.ahead(|own, i| own.points[i].class.moves()) {
            Some(index) => cursor.target(index),
            None => cursor.data.end.center(),
        }
    }

    /// GetNextTurn 297AF50: where the route heads after `direction`, or (0, 0) at its end.
    pub(crate) fn next_turn(&mut self, at: At, (x, y): Vec2) -> Vec2 {
        let locator = self.locator(at);
        let Some(grid) = cell(self.map(), locator) else {
            return (0., 0.);
        };
        // SimilarDirection 2BFF590.
        let similar = |(u, v): Vec2| u * x + v * y > 0.9;
        let cursor = self.cursor_mut(at);
        let point = cursor.ahead(|own, i| {
            let point = &own.points[i];
            point.class.moves() && point.data.position != grid
        });
        let (map, direction) = match point {
            Some(index) => {
                let here = self.here(at, index);
                let direction = here.cursor.points[index].class.direction(&here);
                (RouteMap::Checkpoint(index), Some(direction))
            }
            None => (RouteMap::Target, None),
        };
        let node = self.cursor(at).node(self.stage(), map, grid);
        let node = node.expect("each cell on the map has a node");
        let direction = direction.unwrap_or_else(|| node.heading(grid));
        if similar(direction) {
            node.turn
        } else {
            direction
        }
    }

    /// PredictFuturePosition 297B30C: straight from point to point, and along the map only after the last.
    pub(crate) fn predict_position(
        &mut self,
        at: At,
        mut distance: f32,
        update: bool,
        skip_disappear: bool,
    ) -> Vec2 {
        let mut from = self.locator(at);
        let cursor = self.cursor_mut(at);
        let mut index = cursor.index;
        while index < cursor.points.len() {
            if cursor.points[index].class.placed() {
                let target = cursor.target(index);
                let (dx, dy) = (target.0 - from.0, target.1 - from.1);
                let length = (dx * dx + dy * dy).sqrt();
                if length >= distance {
                    if update {
                        cursor.index = index;
                    }
                    let part = distance / length;
                    let part = if part >= 0. { part.min(1.) } else { 0. };
                    return (from.0 + dx * part, from.1 + dy * part);
                }
                (distance, from) = (distance - length, target);
                if !skip_disappear {
                    // _CheckNextCpShouldNotSkip 297B644.
                    let next = cursor.peek(index);
                    let next = cursor.points.get(next);
                    if next.is_some_and(|point| point.class.disappears()) {
                        return target;
                    }
                }
            }
            let next = cursor.peek(index);
            if next == index {
                if update {
                    cursor.index = next;
                }
                return from;
            }
            index = next;
        }
        if update {
            cursor.index = cursor.points.len();
        }
        self.predict_without_points(at, from, distance)
    }

    /// GetPredictFuturePositionWithoutCheckpoints 29820A8. Its nodes are as far apart as the map says, so it
    /// overshoots none of them.
    fn predict_without_points(&self, at: At, pos: Vec2, distance: f32) -> Vec2 {
        let (stage, cursor) = (self.stage(), self.cursor(at));
        let end = cursor.data.end.center();
        // Nobody asks for another profile here (2981EB0).
        let route = stage.routes.get(&cursor.route);
        let node = |grid| route.node(&stage.map, 0, RouteMap::Target, grid);
        let mut grid = GridPosition::from_vector_position(pos.0, pos.1);
        let Some(mut own) = node(grid).filter(|node| node.valid()) else {
            let (dx, dy) = (end.0 - pos.0, end.1 - pos.1);
            let left = (dx * dx + dy * dy).sqrt();
            // MathUtil.GE and IsZero.
            if distance >= left - crate::math::EPS {
                return end;
            }
            let part = (distance / left).clamp(0., 1.);
            return (pos.0 + dx * part, pos.1 + dy * part);
        };
        let (cx, cy) = grid.center();
        let (hx, hy) = own.heading(grid);
        let before = (cx - pos.0) * hx + (cy - pos.1) * hy;
        if distance >= (before + own.to_final as f32) - crate::math::EPS {
            return end;
        }
        let mut left = (distance - before).max(0.);
        while let Some(next) = own.next.filter(|_| left > own.distance as f32) {
            left -= own.distance as f32;
            grid = next;
            own = node(grid).expect("the way leads over the map");
        }
        let ((x, y), (hx, hy)) = (grid.center(), own.heading(grid));
        (x + left * hx, y + left * hy)
    }
}

/// The place of the enemy `id` that is not the last one of its way (MOVE_CURSOR).
impl BattleController {
    /// moveCursor 2B7D814.
    pub(crate) fn common_move_cursor(&self, id: InstanceId) -> At {
        let traces = self.alive(id) && self.uses_trace_cursor(id);
        let slot = if traces { Slot::Trace } else { Slot::Main };
        At { id, slot }
    }
    /// usingTraceCursor 2B7DA1C.
    pub(crate) fn common_uses_trace_cursor(&self, id: InstanceId) -> bool {
        let tracer = self.enemy(id).tracer.as_ref();
        if let Some(uses) = tracer.and_then(|a| self.trace_cursor(a)) {
            return uses;
        }
        let trace = &self.enemy(id).cursors[Slot::Trace as usize];
        trace
            .as_ref()
            .is_some_and(|own| own.always_using || !own.marked)
    }

    /// CheckReached of the cursor at `at`, which knows whether the route is over.
    pub(crate) fn is_at_exit(&self, at: At) -> bool {
        self.cursor(at).class.clone().reached(self, at)
    }
    /// _CheckEnemyCanExit 2B8A3A8.
    pub(crate) fn can_exit(&self, id: InstanceId) -> bool {
        self.root_tile(id).is_some() && !self.cannot_exit(id) && self.mode.can_enemy_exit(self, id)
    }

    pub(crate) fn reconstruct_route(
        &mut self,
        id: InstanceId,
        end: GridPosition,
        points: Vec<crate::stage::route::CheckpointData>,
    ) {
        let at = At {
            id,
            slot: Slot::Main,
        };
        let route = self.cursor(at).route.clone();
        let stage = &mut self.running_game().stage;
        let mut data = (*stage.routes.get(&route).data).clone();
        data.end = end;
        data.checkpoints = points;
        let route = stage.routes.rebuild(&stage.map, data, Some(route));
        self.change_route(at, route);
    }
    pub(crate) fn assign_endpoint(&mut self, id: InstanceId, target: Option<GridPosition>) {
        let at = At {
            id,
            slot: Slot::Main,
        };
        let cursor = self.cursor(at);
        let (index, route) = (cursor.index, cursor.route.clone());
        let origin = self.enemy_mut(id).cached_route.get_or_insert(route).clone();
        let points = self.stage().routes.get(&origin).data.checkpoints.clone();
        self.reconstruct_route(id, target.unwrap_or(self.enemy(id).original_end), points);
        self.cursor_mut(at).index = index;
    }
    pub(crate) fn move_route_target(&mut self, id: InstanceId, at: GridPosition, offset: Vec2) {
        let route = &self
            .cursor(At {
                id,
                slot: Slot::Main,
            })
            .route;
        let mut data = (*self.stage().routes.get(route).data).clone();
        if data.checkpoints.len() != 2 {
            data.checkpoints.clear();
            data.move_and_wait(999999.);
        }
        let points = &mut data.checkpoints;
        points[0].kind = crate::stage::route::CheckpointData::MOVE;
        points[0].position = at;
        if offset.0 * offset.0 + offset.1 * offset.1 >= 1e-10 {
            points[0].reach_offset = offset;
        }
        points[1].kind = 1;
        points[1].position = at;
        points[1].time = 999999.;
        self.reconstruct_route(id, data.end, data.checkpoints);
    }

    // 2B7E234: an endpoint-only change saves a handle but no restorable index.
    pub(crate) fn restore_route(&mut self, id: InstanceId) -> bool {
        let e = self.enemy(id);
        let (Some(route), Some(index)) = (e.cached_route.clone(), e.cached_index) else {
            return false;
        };
        self.reassign_route(id, route, index);
        self.enemy_mut(id).cached_route = None;
        self.enemy_mut(id).cached_index = None;
        true
    }
    pub(crate) fn try_swap_route(&mut self, id: InstanceId, route: RouteRef) -> bool {
        let cursor = self.cursor(At {
            id,
            slot: Slot::Main,
        });
        let (old, index) = (cursor.route.clone(), cursor.index);
        let e = self.enemy_mut(id);
        e.cached_route = Some(old);
        e.cached_index = Some(index);
        self.reassign_route(id, route, 0);
        let route = &self.cursor(self.main_cursor(id)).route;
        let ok = self.route_leads(route, self.grid(id));
        if !ok {
            self.restore_route(id);
        }
        ok
    }

    /// ReassignRoute 2B7E2A0.
    pub(crate) fn reassign_route(&mut self, id: InstanceId, route: RouteRef, index: usize) {
        let at = At {
            id,
            slot: Slot::Main,
        };
        self.change_route(at, route);
        self.cursor_mut(at).index = index;
    }

    /// traceTargetCursor 2B7D614: along the route of the enemy until it has one of its own.
    pub(crate) fn trace_cursor_of(&mut self, id: InstanceId) -> At {
        let slot = Slot::Trace;
        let at = At { id, slot };
        if self.enemy(id).cursors[slot as usize].is_none() {
            let main = At {
                id,
                slot: Slot::Main,
            };
            let route = self.cursor(main).route.clone();
            let class = Arc::new(TracePositionCursor);
            self.start_cursor(at, class, route, (0., 0.), CursorOptions::default());
            self.reset_reached_offset(at, (0., 0.));
        }
        at
    }
    /// ResetReachedOffset 297CD14, by chance within `most`.
    pub(crate) fn reset_reached_offset(&mut self, at: At, most: Vec2) {
        let offset = self.map_random().vector2(most);
        self.set_reached_offset(at, offset);
    }
    /// ResetReachedOffset 297CDA0 with randomize=false, before RegisterTraceTile.
    pub(crate) fn set_reached_offset(&mut self, at: At, offset: Vec2) {
        let cursor = self.cursor_mut(at);
        (cursor.marked, cursor.reached_offset) = (false, offset);
    }
    /// Scheduler.GenerateRuntimeTraceRoute.
    pub(crate) fn trace_route(
        &mut self,
        to: GridPosition,
        mode: MotionMode,
        wait: bool,
    ) -> RouteRef {
        let stage = &mut self.running_game().stage;
        stage.routes.generate_trace(&stage.map, to, mode, wait)
    }
    /// CheckReachable 2983090: whether the route leads on from `from`.
    pub(crate) fn route_leads(&self, route: &RouteRef, from: GridPosition) -> bool {
        let stage = self.stage();
        let node = stage
            .routes
            .get(route)
            .node(&stage.map, 0, RouteMap::Target, from);
        node.is_some_and(|node| node.valid())
    }
    /// isCurrentValid 297CF1C.
    pub(crate) fn trace_leads(&self, at: At) -> bool {
        let (x, y) = self.locator(at);
        self.route_leads(
            &self.cursor(at).route,
            GridPosition::from_vector_position(x, y),
        )
    }

    pub(crate) fn direction_cursor() -> Arc<dyn CursorClass> {
        Arc::new(DirectionCursor)
    }

    /// The way from the enemy towards `to`, or nothing where it is there.
    pub(crate) fn towards(&self, id: InstanceId, to: Vec2) -> Vec2 {
        let (x, y) = self.enemy(id).map_position();
        norm((to.0 - x, to.1 - y))
    }
}
