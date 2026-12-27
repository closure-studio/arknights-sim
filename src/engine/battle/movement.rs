//! How an enemy moves: one step along a cursor, its controller, the belts under it, its height and its tile
//! (chapter 18 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BuffEvent, EnemyState, Flag, Fp, InstanceId, ObjectPtr, RangeOptions, UnitEvent,
};
use crate::entity::cursor::{At, CursorOptions, Slot};
use crate::entity::{BlockManager, Heights, obstacle_force};
use crate::math::{EPS, Vec2, is_zero, norm, store};
use crate::stage::GridPosition;
use crate::stage::map::MotionMode;
use crate::stage::route::{RouteData, RouteRef};
use crate::trace::Event;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// What the server switches on or off for every battle (Torappu.RemoteConfig and DynamicConfig). A trace does
/// not have it.
#[derive(Clone, Copy, Debug)]
pub struct Remote {
    /// `enableDynamicTree`: blocking, separation and tracing search a tree instead of their lists.
    pub dynamic_tree: bool,
    /// `enableDelayUpdateTileForEnemy`: an enemy comes onto its tile only as it leaves BORN.
    pub delay_tile_update: bool,
}

impl Default for Remote {
    /// As measured on 2.8.01.
    fn default() -> Self {
        Self {
            dynamic_tree: false,
            delay_tile_update: true,
        }
    }
}

/// IConverter, one of the listeners of a tile that carries on whoever stands there.
pub(crate) trait Belt: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// AccumulateConveyorVelocityForEntity: adds what it gives the enemy `id` on `tile` to `velocity`.
    fn carry(
        &self,
        battle: &BattleController,
        id: InstanceId,
        tile: GridPosition,
        velocity: &mut Vec2,
    );
}

impl BattleController {
    /// The belts under `tile`, in the order in which they came.
    fn belts(&self, tile: GridPosition) -> &[Arc<dyn Belt>] {
        let belts = &self.game().expect("units exist only in a game").belts;
        belts.get(&(tile.row, tile.col)).map_or(&[], Vec::as_slice)
    }
    /// AddListener and RemoveListener of a tile.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "P6 ConveyorEnemyTileListener 3157FB4, the only belt"
        )
    )]
    pub(crate) fn lay_belt(&mut self, tile: GridPosition, belt: &Arc<dyn Belt>, on: bool) {
        let belts = &mut self.running_game().belts;
        let belts = belts.entry((tile.row, tile.col)).or_default();
        if on {
            belts.push(Arc::clone(belt));
        } else {
            belts.retain(|own| !Arc::ptr_eq(own, belt));
        }
    }

    pub(crate) fn remote(&self) -> Remote {
        self.remote
    }

    /// _CursorNeedCheckReached 2B8A624: what it is afraid of goes before what attracts it.
    pub(crate) fn checks_reached(&self, id: InstanceId, slot: Slot) -> bool {
        let enemy = self.enemy(id);
        let feared = enemy.feared();
        let attracted = enemy.unit.has(Flag::Attracted);
        match slot {
            Slot::Fear => feared,
            Slot::Attract => attracted && !feared,
            _ => !feared && !attracted,
        }
    }

    /// isMovingBySelf 2B7BD44.
    pub(crate) fn moves_by_itself(&self, id: InstanceId) -> bool {
        let enemy = self.enemy(id);
        !enemy.unit.disappeared && enemy.state() == Some(EnemyState::Move) && !enemy.hanging
    }

    /// _MoveByCursor 2B89244 along the cursor at `at`. It sets where the enemy looks and has last gone.
    pub(crate) fn move_by_cursor(&mut self, at: At, dt: f32) {
        let id = at.id;
        let enemy = self.enemy(id);
        if enemy.unit.attributes.flags.is_ground_bound() {
            self.enemy_mut(id).hanging = true;
            return;
        }
        let (x, y) = enemy.map_position();
        let speed = enemy.speed(self.stage());
        let grid = GridPosition::from_vector_position(x, y);
        if !self.map().contains(grid) {
            // SB3: an invalid position returns directly, without changing velocity.
            let (dx, dy) = self.map().go_back(grid);
            self.set_position(id, (x + (dx * speed) * dt, y + (dy * speed) * dt));
            self.enemy_mut(id).hanging = is_zero((dx, dy));
            self.look_along(id, (dx, dy), (1., 1.));
            return;
        }
        let class = Arc::clone(&self.cursor(at).class);
        let predicted = class.predict(self, at, speed * dt);
        let next = predicted.next;
        let away = (next.0 - x, next.1 - y);
        if predicted.reached {
            // SB1: snapping preserves both the last velocity and the obstacle ticker.
            self.set_position(id, next);
            let away = store(away);
            self.enemy_mut(id).hanging = is_zero(predicted.direction) || is_zero(away);
            self.look_along(id, predicted.direction, away);
            return;
        }
        let direction = self.next_direction(at);
        let (mut dx, mut dy) = self.move_delta(id, direction, dt);
        let to = GridPosition::from_vector_position(dx + x, dy + y);
        if to != grid && !self.map().passable(to, self.enemy(id).path) {
            // SB2: reflect the displacement, not the controller's velocity.
            let center = to.center();
            let n = norm((center.0 - x, center.1 - y));
            let t = dy * n.1 + dx * n.0;
            let t = t + t;
            dx -= n.0 * t;
            dy -= n.1 * t;
        }
        self.set_position(id, (dx + x, dy + y));
        self.look_along(id, norm(direction), away);
    }

    /// 2B8978C: it has gone along `direction`, and its next target lies `away`.
    fn look_along(&mut self, id: InstanceId, direction: Vec2, (x, y): Vec2) {
        self.look_where_it_goes(id, direction, (x, y));
        self.enemy_mut(id).last_direction = direction;
    }
    pub(crate) fn look_where_it_goes(&mut self, id: InstanceId, direction: Vec2, (x, y): Vec2) {
        // No turn in the last quarter tile.
        if !self.enemy(id).keeps_facing && !is_zero(direction) && x * x + y * y > 0.0625 {
            let to = self.route_facing(id, direction);
            self.face_to(id, to, false, false);
        }
    }

    /// _CalculateFaceDirection 2B88094: an almost vertical move faces the next turn.
    pub(crate) fn route_facing(&mut self, id: InstanceId, direction: Vec2) -> Vec2 {
        if !self.enemy(id).prefab.faces_motion && direction.1.abs() > 0.992 {
            let turn = self.next_turn(self.move_cursor(id), direction);
            if !is_zero(turn) {
                return turn;
            }
        }
        direction
    }

    /// _MoveByRoute 2B8916C.
    pub(crate) fn common_move_by_route(&mut self, id: InstanceId, dt: f32) {
        self.move_by_cursor(self.move_cursor(id), dt);
    }

    /// _MoveToFixedDirection 2B89A10.
    pub(crate) fn move_along(&mut self, id: InstanceId, direction: Vec2, dt: Fp) {
        let (dx, dy) = self.move_delta(id, direction, dt.as_float());
        let (x, y) = self.enemy(id).map_position();
        self.set_position(id, (dx + x, dy + y));
        let to = self.route_facing(id, direction);
        self.face_to(id, to, false, false);
    }

    /// CalculateMoveDelta of its controller.
    pub(crate) fn move_delta(&mut self, id: InstanceId, direction: Vec2, dt: f32) -> Vec2 {
        let class = Arc::clone(&self.enemy(id).steering.class);
        class.delta(self, id, direction, dt)
    }
    /// 29D3C70. A zero direction still steers the old velocity toward zero.
    pub(crate) fn common_move_delta(&mut self, id: InstanceId, direction: Vec2, dt: f32) -> Vec2 {
        let speed = self.enemy(id).speed(self.stage());
        if speed <= EPS || !self.enemy(id).unit.can_move() {
            self.enemy_mut(id).hanging = true;
            return (0.0, 0.0);
        }
        let (vx, vy) = self.enemy(id).steering.velocity;
        let direction = norm(direction);
        let (mut fx, mut fy) = self.steering_force(id, direction, speed);
        self.enemy_mut(id).hanging = is_zero(direction) && is_zero((fx, fy));
        let class = Arc::clone(&self.enemy(id).steering.class);
        (fx, fy) = class.steer(self, id, (fx, fy), direction);
        let mut x = vx + fx * dt;
        let mut y = vy + fy * dt;
        let speed_squared = x * x + y * y;
        if speed_squared > speed * speed {
            let length = speed_squared.sqrt();
            x = (x / length) * speed;
            y = (y / length) * speed;
        }
        self.enemy_mut(id).steering.velocity = (x, y);
        (x * dt, y * dt)
    }

    /// _CalculateSteeringForce 29D4180: `force` with what turns it towards the `direction`.
    pub(crate) fn common_steer(
        &self,
        id: InstanceId,
        (mut fx, mut fy): Vec2,
        (dx, dy): Vec2,
    ) -> Vec2 {
        let enemy = self.enemy(id);
        let (speed, own) = (enemy.speed(self.stage()), enemy.steering.class.base());
        let (vx, vy) = enemy.steering.velocity;
        let (factor, most) = match self.stage().steering {
            true => (own.steering_factor, own.max_force),
            false => (100., 100.),
        };
        fx += (dx * speed - vx) * factor;
        fy += (dy * speed - vy) * factor;
        let force_squared = fx * fx + fy * fy;
        if force_squared > most * most {
            let length = force_squared.sqrt();
            fx = most * (fx / length);
            fy = most * (fy / length);
        }
        (fx, fy)
    }

    /// CalculateIsHanging 29D4398: what pushes it aside while it walks.
    fn steering_force(&mut self, id: InstanceId, (dx, dy): Vec2, speed: f32) -> Vec2 {
        // This is a call counter: snapping and invalid-cell movement skip the controller.
        if self.enemy_mut(id).steering.obstacle_due.due() {
            let locator = self.locator(self.move_cursor(id));
            let enemy = self.enemy(id);
            let ((x, y), (u, v)) = (enemy.map_position(), enemy.steering.foot_offset);
            let half = enemy.steering.class.base().half_width;
            let (fx, fy) = obstacle_force(self.map(), enemy.path, half, locator, (x + u, y + v));
            let t = dx * fx + dy * fy;
            self.enemy_mut(id).steering.obstacle = (fx - dx * t, fy - dy * t);
        }
        let own = &self.enemy(id).steering;
        let (vx, vy) = own.velocity;
        let weight = ((vx * vx + vy * vy).sqrt() / speed).max(0.5);
        let (x, y) = (0.0 + own.obstacle.0 * weight, 0.0 + own.obstacle.1 * weight);
        let class = Arc::clone(&own.class);
        let (u, v) = class.force(self, id, speed);
        (x + u, y + v)
    }

    /// _ConveyorMove 29D5000 of the controller's own tick: what lies under it carries it on.
    pub(crate) fn ride_belt(&mut self, id: InstanceId, dt: Fp) {
        let dt = dt.as_float();
        let enemy = self.enemy(id);
        // _CanApplyConveyorMove 29D5264.
        if dt <= EPS
            || self.in_combat(id)
            || enemy.unit.has(Flag::Levitate)
            || enemy.state() == Some(EnemyState::Unbalance)
            || enemy.unit.attributes.flags.immune(Flag::Teleported)
        {
            return;
        }
        // TryGetConveyorVelocityForEntity 2996660.
        let Some(tile) = self.root_tile(id) else {
            return;
        };
        let mut velocity = (0., 0.);
        let belts = self.belts(tile).to_vec();
        for belt in belts {
            belt.carry(self, id, tile, &mut velocity);
        }
        if is_zero(velocity) {
            return;
        }
        let (x, y) = self.clamp_ride(id, (velocity.0 * dt, velocity.1 * dt));
        if !is_zero((x, y)) {
            let (a, b) = self.enemy(id).map_position();
            self.set_position(id, (x + a, y + b));
        }
    }

    /// _ClampConveyorDelta 29D53EC: half a tile at a time at most, up to the first that something stops.
    fn clamp_ride(&self, id: InstanceId, (dx, dy): Vec2) -> Vec2 {
        let length = (dx * dx + dy * dy).sqrt();
        let count = ((length + length).ceil() as i32).max(1);
        let step = (dx / count as f32, dy / count as f32);
        let (x, y) = self.enemy(id).map_position();
        let mut sum = (0., 0.);
        for _ in 0..count {
            let own = self.clamp_step(id, (x + sum.0, y + sum.1), step);
            sum = (sum.0 + own.0, sum.1 + own.1);
            if !is_zero((own.0 - step.0, own.1 - step.1)) {
                break;
            }
        }
        sum
    }

    /// _ClampConveyorDeltaSingleStep 29D56D8 and _ClampConveyorDeltaByBodyEdge 29D5B54.
    fn clamp_step(&self, id: InstanceId, (x, y): Vec2, (dx, dy): Vec2) -> Vec2 {
        let enemy = self.enemy(id);
        // _CanConveyorEnterGrid 29D5928: a hole takes everyone.
        let enters = |x: f32, y: f32| {
            let grid = GridPosition::from_vector_position(x, y);
            let map = self.map();
            map.contains(grid) && (map.passable(grid, enemy.path) || map.tile(grid).kinds & 2 != 0)
        };
        let (mut u, mut v) = (0., 0.);
        if enters(x + dx, y + dy) {
            (u, v) = (dx, dy);
        } else {
            if dx.abs() > EPS && enters(x + dx, y) {
                u = dx;
            }
            if dy.abs() > EPS && enters(x + u, dy + y) {
                v = dy;
            }
        }
        if u.abs() <= EPS {
            return (u, v);
        }
        let sign = if u > 0. { 1. } else { -1. };
        let half = enemy.steering.class.base().half_width * sign;
        if enters((x + u) + half, y + v) {
            return (u, v);
        }
        let grid = GridPosition::from_vector_position((x + u) + half, y + v);
        let edge = ((grid.col as f32 + sign * -0.5) - half) - x;
        (
            if u > 0. {
                edge.min(u).max(0.)
            } else {
                edge.max(u).min(0.)
            },
            v,
        )
    }

    /// OnTick 2BA1B98 of its HeightController.
    pub(crate) fn update_height(&mut self, id: InstanceId) {
        let enemy = self.enemy(id);
        let flags = &enemy.unit.attributes.flags;
        let (up, bound) = (flags.levitates(), flags.is_ground_bound());
        let moved = self.tile_rise(id);
        let flies = enemy.motion() == MotionMode::Fly;
        // needUpdateRootHeight 2B7BE1C.
        let follows = !flies && enemy.state() != Some(EnemyState::Blink) && !enemy.unit.disappeared;
        let default = if up {
            enemy.height.levitate
        } else {
            enemy.height.target
        };
        let by = Heights {
            base: if enemy.bound {
                self.grounded_height(id)
            } else {
                default
            },
            root: if follows || bound { moved } else { 0. },
            moved,
            now: enemy.high,
            own: enemy.prefab.height,
            ratio: enemy.prefab.spine,
            flies,
            bound,
        };
        let enemy = self.enemy_mut(id);
        if let Some(high) = enemy.height.tick(&by) {
            enemy.high = high;
        }
    }

    /// GroundBoundController.GetGroundedHeight 2BB015C.
    fn grounded_height(&self, id: InstanceId) -> f32 {
        let enemy = self.enemy(id);
        let offset = match enemy.motion {
            MotionMode::Walk => 0.,
            MotionMode::Fly => enemy.prefab.bound_offset,
        };
        let tile = self.root_tile(id);
        // Tile.height 2993734.
        let height = |tile| {
            let tile = self.map().tile(tile);
            tile.rise + tile.height + tile.overlap_height.unwrap_or(0.)
        };
        -(tile.map_or(0., height) + offset)
    }

    /// _GetRootTileDeltaHeight 2B8A830.
    fn tile_rise(&self, id: InstanceId) -> f32 {
        self.root_tile(id)
            .map_or(0., |tile| self.map().tile(tile).rise)
    }

    // 2BA196C/2BA1A54 update the displayed height now, not on the next tick.
    pub(crate) fn set_height_offset(&mut self, id: InstanceId, target: f32, instant: bool) {
        let root = instant.then(|| self.tile_rise(id));
        let enemy = self.enemy_mut(id);
        enemy.height.offset(target, root);
        if instant {
            enemy.high = -target;
        }
    }
    /// SetEnemyLevitateOffset 2BA1A94.
    pub(crate) fn raise_height(&mut self, id: InstanceId, offset: f32) {
        let grounded = self.enemy(id).unit.has(Flag::GroundBound);
        let from = match grounded {
            true => self.grounded_height(id),
            false => self.enemy(id).height.target,
        };
        self.enemy_mut(id).height.levitate = from - offset;
    }

    /// Enemy.Init 2B8649C.
    pub(super) fn common_init_enemy(&mut self, id: InstanceId, route: RouteRef) {
        let side = self.side_type(id);
        let game = self.running_game();
        let data = Arc::clone(&game.stage.routes.get(&route).data);
        let anchor = game.stage.map.anchor();
        let drawn = game.map_random.vector2(data.spawn_random_range);
        let only = self.only_unbalanced(id);
        let enemy = self.enemy_mut(id);
        enemy.only_unbalanced = only;
        enemy.unit.side = side;
        let offset = enemy.set_out(&data, anchor, drawn);
        enemy.unit.block = BlockManager::new(enemy.prefab.blocks, data.mode, false);
        let (foot, locate) = (enemy.foot_offset(), enemy.prefab.locate.clone());
        if let Some(locate) = locate {
            let range = self.make_range(locate, ObjectPtr::new(self, id));
            let options = RangeOptions {
                id: None,
                radius: -1.,
            };
            self.reset_range(&range, &options, &Default::default());
            self.enemy_mut(id).locate = Some(range);
        }
        self.init(id, false, None);
        self.record(Event::Foot {
            uid: self.instance_uid(id),
            offset: (foot.0.to_bits(), foot.1.to_bits()),
        });
        self.start_route(id, route, offset);
        self.init_current_tile(id);
    }

    /// The first cursor of an enemy, along the route by which it comes.
    fn start_route(&mut self, id: InstanceId, route: RouteRef, offset: Vec2) {
        let at = At {
            id,
            slot: Slot::Main,
        };
        let options = CursorOptions {
            moves_only: false,
            always: self.enemy(id).prefab.always_check,
        };
        let class = Self::direction_cursor();
        self.start_cursor(at, class, route, (-offset.0, -offset.1), options);
    }

    /// ChangePathMotionMode 2B86D84: it takes another way with the same points from where it is. The number of
    /// its point stays, but what that has counted begins again.
    pub(crate) fn change_path(&mut self, id: InstanceId, mode: MotionMode) {
        self.enemy_mut(id).path = mode;
        self.set_motion(id, mode);
        let at = At {
            id,
            slot: Slot::Main,
        };
        let (x, y) = self.enemy(id).map_position();
        let old = self.cursor(at);
        let (index, own) = (old.index, Arc::clone(&old.data));
        let route = self.generate_route(RouteData {
            // 2B86F34.
            every_checkpoint: true,
            checkpoints: own.checkpoints.clone(),
            ..RouteData::new(mode, GridPosition::from_vector_position(x, y), own.end)
        });
        let class = Self::direction_cursor();
        self.start_cursor(at, class, route, (0., 0.), CursorOptions::default());
        self.cursor_mut(at).index = index;
    }

    /// Scheduler.GenerateRuntimeRoute 296DE88. Nobody but its cursor knows the route, so no change of a tile
    /// ever reaches it.
    pub(crate) fn generate_route(&mut self, data: RouteData) -> RouteRef {
        let stage = &mut self.running_game().stage;
        stage.routes.generate(&stage.map, data)
    }

    pub(crate) fn nearest_endpoint(
        &mut self,
        from: GridPosition,
        start: bool,
        mode: MotionMode,
        avoid: bool,
    ) -> Option<(GridPosition, RouteRef)> {
        let stage = &mut self.running_game().stage;
        stage
            .routes
            .nearest(&stage.map, from, start, mode, avoid, stage.ignore_start)
    }
    pub(crate) fn routes_mut(&mut self) -> &mut crate::stage::route::Routes {
        &mut self.running_game().stage.routes
    }
    pub(crate) fn runtime_route(&mut self, serial: u32, data: RouteData) -> RouteRef {
        let old = self.routes_mut().runtime.get(&serial).cloned();
        let stage = &mut self.running_game().stage;
        let route = stage.routes.rebuild(&stage.map, data, old);
        stage.routes.runtime.insert(serial, route.clone());
        route
    }
    pub(crate) fn runtime_extra_route(&mut self, start: GridPosition, data: RouteData) -> RouteRef {
        let stage = &mut self.running_game().stage;
        let key = (start.row, start.col);
        let old = stage.routes.runtime_extra.get(&key).cloned();
        let route = stage.routes.rebuild(&stage.map, data, old);
        stage.routes.runtime_extra.insert(key, route.clone());
        route
    }

    /// set_changeableMotionMode 27AFD14 and OnMotionModeChanged 2B81F80.
    pub(crate) fn set_motion(&mut self, id: InstanceId, mode: MotionMode) {
        if std::mem::replace(&mut self.enemy_mut(id).motion, mode) != mode {
            self.raise(BuffEvent::MotionModeChanged, id, Layer::default());
            // 2B820E4.
            self.tell_tile_of_motion(id);
        }
    }
    /// OnEnemyMotionModeChanged of the tile that it has come onto, if any.
    pub(super) fn tell_tile_of_motion(&mut self, id: InstanceId) {
        if let Some(at) = self.root_tile(id) {
            let class = Arc::clone(&self.tile(at).class);
            class.motion_changed(self, at, id);
        }
    }
    /// ChangeMotionMode 2B8E5EC, or ResetMotionMode 2B8E688 without a `mode`: it goes on along its way otherwise than
    /// that asks for, and whoever is blocked with it is not any more.
    pub(crate) fn change_motion(&mut self, id: InstanceId, mode: Option<MotionMode>) {
        if self.is_character(id) {
            let motion = mode.unwrap_or(MotionMode::Walk);
            if self.character(id).motion != motion {
                self.character_mut(id).motion = motion;
                self.raise(BuffEvent::MotionModeChanged, id, Layer::default());
            }
            self.clear_blockees(id);
            return;
        }
        self.set_motion(id, mode.unwrap_or(self.enemy(id).path));
        self.release_block(id);
    }

    /// AddPathCostProfile 2B78268 and RemovePathCostProfile 2B7835C: what `profile` makes easier to walk through, until
    /// nobody asks for it any more.
    pub(crate) fn ask_path_profile(&mut self, id: InstanceId, profile: u8, on: bool) {
        if profile == 0 {
            return;
        }
        let enemy = self.enemy_mut(id);
        let count = enemy.profiles.entry(profile).or_default();
        match (on, *count) {
            (true, _) => {
                *count += 1;
                enemy.profile |= profile;
            }
            (false, 0 | 1) => {
                if enemy.profiles.remove(&profile) == Some(1) {
                    enemy.profile &= !profile;
                }
            }
            (false, _) => *count -= 1,
        }
        let profile = enemy.profile;
        // Each cursor asks its owner (pathCostProfile 2976208).
        let mut routes = Vec::new();
        for cursor in enemy.cursors.iter_mut().flatten() {
            cursor.profile = profile;
            routes.push(cursor.route.clone());
        }
        let stage = &mut self.running_game().stage;
        for route in routes {
            stage.routes.profile(&stage.map, &route, profile);
        }
    }

    /// Enemy._UpdateCurrentTile 2B7ECF0. The tile that it is on already is left alone unless by `force`, which
    /// puts it behind the others there.
    pub(crate) fn update_current_tile(&mut self, id: InstanceId, force: bool) {
        let tile = Some(self.grid(id)).filter(|&tile| self.on_map(tile));
        let old = self.root_tile(id);
        if old == tile && !force {
            return;
        }
        if let Some(old) = old {
            self.exit_tile(old, id);
        }
        self.enemy_mut(id).registered = tile;
        if let Some(tile) = tile {
            self.enter_tile(tile, id);
        }
        // Whoever hears of any of this can take it off the tile again, so each step asks anew.
        if let Some(tile) = self.root_tile(id) {
            let layer = self.unit(id).map_layer;
            self.update_side_on_map(id, tile);
            if self.unit(id).map_layer != layer {
                self.emit(UnitEvent::MapLayerChanged, id, Arg::Nothing);
            }
        }
        if let Some(tile) = self.root_tile(id) {
            self.root_tile_changed(id, tile);
        }
        if let Some(tile) = self.root_tile(id) {
            // _UpdateFrictionFactorAdditional 2B7E11C.
            let friction = self.tile(tile).class.friction();
            self.enemy_mut(id).tile_friction = friction;
        }
        if self.enemy(id).locate.is_none() {
            return;
        }
        self.leave_sub_tiles(id);
        for tile in self.located_tiles(id) {
            if self.root_tile(id) != Some(tile) {
                self.enter_tile(tile, id);
                self.enemy_mut(id).sub_tiles.push(tile);
            }
        }
    }
    /// The tiles beneath the colliders of its `_locateRange` (EntityLocateRange.FindTiles 2AA629C).
    pub(crate) fn located_tiles(&self, id: InstanceId) -> Vec<GridPosition> {
        let enemy = self.enemy(id);
        let range = enemy.locate.as_ref();
        range.map_or_else(Vec::new, |range| {
            self.find_tiles_in_range(range, enemy.map_position())
        })
    }
    /// _UpdatePlayerSideAndMapLayer 2B8A1F0.
    fn update_side_on_map(&mut self, id: InstanceId, tile: GridPosition) {
        let side = self.mode.player_side_on_map(self, id, tile);
        let layer = self.tile(tile).layer;
        let unit = self.unit_mut(id);
        (unit.map_layer, unit.player_side) = (layer, side);
    }
    /// Tile.AddEnemy 2998D5C.
    fn enter_tile(&mut self, at: GridPosition, id: InstanceId) {
        self.running_game().on_tiles.add(at, id);
        self.route_crossing(at, id, true);
        let class = Arc::clone(&self.tile(at).class);
        class.entered(self, at, id);
    }
    /// Tile.RemoveEnemy 2998E68. One that has not come onto it leaves it only without the switch.
    fn exit_tile(&mut self, at: GridPosition, id: InstanceId) {
        let had = self.running_game().on_tiles.remove(at, id);
        if had {
            self.route_crossing(at, id, false);
        }
        if had || !self.remote.delay_tile_update {
            let class = Arc::clone(&self.tile(at).class);
            class.left(self, at, id);
        }
    }
    /// The part of Enemy.Init for its tile. With the switch it only knows it (_InitCurrentTile 2B86C68), and is
    /// one of its enemies once it leaves BORN.
    pub(crate) fn init_current_tile(&mut self, id: InstanceId) {
        if self.remote.delay_tile_update {
            let tile = Some(self.grid(id)).filter(|&tile| self.on_map(tile));
            self.enemy_mut(id).registered = tile;
            if let Some(tile) = tile {
                self.update_side_on_map(id, tile);
            }
        } else {
            self.update_current_tile(id, false);
        }
    }
    fn leave_sub_tiles(&mut self, id: InstanceId) {
        for tile in std::mem::take(&mut self.enemy_mut(id).sub_tiles) {
            self.exit_tile(tile, id);
        }
    }

    /// The part of Enemy.OnFinish that takes it off its tiles (2B8D084, 2B8D134). That it was on the first one is
    /// forgotten only at the end of that.
    pub(crate) fn leave_tiles(&mut self, id: InstanceId) {
        if let Some(old) = self.root_tile(id) {
            self.exit_tile(old, id);
        }
        self.leave_sub_tiles(id);
    }

    /// OnRootTileChanged 2B8AF48 and 27C4198.
    pub(crate) fn common_root_tile_changed(&mut self, id: InstanceId, tile: GridPosition) {
        self.emit(UnitEvent::RootTileChanged, id, Arg::Nothing);
        let given = Layer {
            tile: Some(tile),
            ..Default::default()
        };
        self.raise(BuffEvent::OwnerRootTileChanged, id, given);
    }

    /// get_hatred 2B7A124, constants 9ED61D4 and 9ED1CB4: the nearer to the exit the more, and each taunt
    /// level outweighs that.
    pub(crate) fn enemy_hatred(&self, id: InstanceId) -> Fp {
        const GAP: f32 = 1e8;
        let enemy = self.enemy(id);
        // distToExit 2B794D8.
        let at = self.move_cursor(id);
        let distance = match self.has_cursor(at) {
            true => self.cursor(at).estimate(self.stage(), enemy.map_position()),
            false => 0.,
        };
        Fp::from_float(-distance).clamp(Fp::from_float(-GAP), Fp::from_float(GAP))
            + Fp::from_float(enemy.unit.taunt() as f32 * GAP)
    }
}
