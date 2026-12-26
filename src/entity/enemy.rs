use super::contact::{Bounds, Capsule, Contacts};
use super::cursor::DirectionCursor;
use super::flags::Flags;
use super::move_controller::MoveController;
use super::unit::parse_direction;
use crate::engine::{Flag, Fp, LegacyRandom, TweenId};
use crate::math::{Vec2, is_zero, norm, store, within};
use crate::stage::map::{EIGHT, TileMap};
use crate::stage::{GridPosition, Stage};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyState {
    Move = 1,
    Attack = 2,
    Combat = 3,
    Stun = 4,
    Dead = 5,
    Born = 6,
    /// It has reached its exit, until its state machine stops in the same update.
    ReachExit = 7,
    /// Pushed: it slides, moves by nothing else and is not blocked. The first update that finds it
    /// slow enough only leaves the state, to `Stun` or `Frozen` if it is that and else to `Move`.
    Unbalance = 9,
    /// It is not to be found until it appears again. It does not move, but the times of its route run on.
    Disappear = 11,
    Frozen = 13,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Travel {
    pub distance: f32,
    pub sampled: Fp,
    pub invalid: i32,
    elapsed: Fp,
}

#[derive(Clone)]
pub struct Enemy {
    pub(crate) unit: super::Unit,
    prefab_key: String,
    template: usize,
    position: Vec2,
    last_sample: Vec2,
    sample: crate::engine::PeriodicTicker,
    pub(crate) travel: Travel,
    pub(crate) holder: Vec2,
    /// BornState.m_remainingTime.
    pub(crate) born_remaining: Fp,
    /// The velocity of its body in `Unbalance`, zero in every other state, until when it keeps that state
    /// however slow it is, and what its body touches there.
    pushed: Vec2,
    pushed_until: Fp,
    contacts: Contacts,
    /// Where it walks on after its exit.
    cont_dir: Vec2,
    cursor: DirectionCursor,
    controller: MoveController,
    pub(crate) blocker: Option<crate::engine::InstanceId>,
    pub(crate) ground: bool,
    /// m_currentTile, whose enemies it is one of.
    pub(crate) registered: Option<GridPosition>,
    pub(crate) level_type: i32,
    /// SourceApplyWay (2B788D0).
    pub(crate) way: u8,
    /// Enemy.enemyTags 2B7ABC4.
    pub(crate) tags: Arc<[String]>,
    pub(crate) volume: i32,
    pub(crate) life_reduction: i32,
    /// Its way to the place where it is blocked, and that place (m_blockTween).
    pub(crate) slide: Option<(TweenId, Vec2)>,
    /// See `EnemySpec::die`.
    pub(crate) die: Option<f32>,
    /// Consts.ENEMY_EXTRA_EP by its level, which its attribute does not have (2B7AADC).
    pub(crate) extra_ep: Fp,
    /// See `Prefab::capsule`.
    capsule: Option<Capsule>,
    /// See `Prefab::sideways`.
    sideways: bool,
}

impl Enemy {
    /// BattleOptions.MOVE_MULTIPLIER (26853E8), which loading requires of the level.
    const MOVE_MULTIPLIER: f32 = 0.5;
    /// The length of Physics2D.gravity (2686178-E0), of the player settings.
    const GRAVITY: f32 = 9.81;

    /// Enemy.Init and OnBorn (0x2B866CC, 0x2B87424).
    pub(crate) fn spawn(
        run: &crate::stage::Run,
        template: usize,
        route_index: usize,
        random: &mut LegacyRandom,
        pooled: bool,
        unit: super::Unit,
    ) -> Self {
        let stage = &run.stage;
        let Some(route) = &stage.routes[route_index] else {
            unreachable!("Stage::load requires an existing WALK or FLY route for SPAWN")
        };
        let Some((key, (data, prefab))) = stage.enemies.iter().nth(template) else {
            unreachable!("Stage::load requires a resolved template for each SPAWN")
        };
        let holder = if pooled {
            store(prefab.holder)
        } else {
            prefab.holder
        };
        let offset = random.vector2(route.spawn_random_range);
        let start = route.start.center();
        let position = store((start.0 + offset.0, start.1 + offset.1));
        let mut enemy = Self {
            unit,
            holder,
            blocker: None,
            registered: None,
            volume: run.enemies[template].volume,
            life_reduction: data.life_reduction,
            ground: route.mode == 0,
            level_type: data.level_type,
            way: data.way,
            tags: data.tags.clone(),
            slide: None,
            die: run.enemies[template].die,
            extra_ep: Fp::from(data.extra_ep),
            capsule: prefab.capsule,
            sideways: prefab.sideways,
            prefab_key: key.clone(),
            template,
            position,
            last_sample: position,
            sample: crate::engine::PeriodicTicker::waiting(5), // 2B8F288, 2B875F8
            travel: Travel::default(),
            cursor: DirectionCursor::new(route_index, position, offset, route),
            born_remaining: Fp::from(0),
            pushed: (0., 0.),
            pushed_until: Fp::from(0),
            contacts: Contacts::default(),
            cont_dir: (0., 0.),
            controller: MoveController::start(
                position,
                holder,
                stage.map.anchor(),
                data.move_speed,
                prefab,
            ),
        };
        enemy.unit.attributes.flags = Flags::new(&data.immunities);
        enemy.unit.fixed = prefab.fixed;
        enemy
    }

    /// Where its cursor leads next, which may already pass its first node.
    pub(crate) fn next_direction(&mut self, stage: &Stage) -> Vec2 {
        let locator = self.cursor.locator(self.position);
        self.cursor.next_direction(stage, locator)
    }

    /// 2B8D86C: sample the chord, not the sum of the steps since the last sample.
    pub(crate) fn sample_travel(&mut self, dt: Fp) {
        self.travel.elapsed = self.travel.elapsed + dt;
        if self.sample.due() {
            let (x, y) = self.map_position();
            let dx = x - self.last_sample.0;
            let dy = y - self.last_sample.1;
            let distance = (dx * dx + dy * dy).sqrt();
            self.travel.distance += distance;
            self.travel.sampled = self.travel.sampled + self.travel.elapsed;
            self.travel.elapsed = Fp::from(0);
            self.travel.invalid += i32::from(distance > 4.);
            self.last_sample = (x, y);
        }
    }
    pub(crate) fn stable_position(&self) -> Vec2 {
        self.slide.map_or(self.position, |(_, end)| end)
    }
    pub(crate) fn slide_to(&mut self, position: Vec2) {
        self.position = store(position);
    }
    /// Its way after the exit (m_contDirAfterEnd).
    pub(crate) fn pass_exit(&mut self, stage: &Stage) {
        self.cont_dir = self.cursor.direction_after_exit(stage);
    }
    /// The speed that Enemy.KnockBack 2B80F48 gives it along `direction`. The speeds add up.
    pub(crate) fn push(&mut self, direction: Vec2, force: f32, now: Fp) {
        // Rigidbody2D.AddForce with Impulse leaves a kinematic body alone (libunity 57EA30).
        if self.capsule.is_some() {
            let impulse = |d: f32| d * force * Self::MOVE_MULTIPLIER * 0.02;
            let (x, y) = self.pushed;
            self.pushed = (x + impulse(direction.0), y + impulse(direction.1));
        }
        self.pushed_until = now + Fp::from_float(0.1);
    }
    /// _UpdateFriction 2B98500, for a mass and a friction factor of 1. Returns whether it still slides.
    pub(crate) fn slows_down(&mut self, now: Fp, dt: Fp) -> bool {
        let (x, y) = self.pushed;
        let speed = (x * x + y * y).sqrt() + Self::GRAVITY * -0.5 * dt.as_float();
        let speed = speed.max(0.);
        let (x, y) = norm(self.pushed);
        self.pushed = (speed * x, speed * y);
        speed > 0.1 || now < self.pushed_until
    }
    /// _ResetPhysicsStatus, as it leaves `Unbalance` (2B97CC4).
    pub(crate) fn stand(&mut self) {
        self.pushed = (0., 0.);
        self.contacts = Contacts::default();
    }
    /// The state that its flags ask for, in this order in each of its states that asks (2B91CE8, 2B92C54,
    /// 2B9518C, 2B95740, 2B965E8, 2B984AC). It is the same one while it holds.
    pub(crate) fn abnormal_state(&self) -> Option<EnemyState> {
        if self.unit.stunned() {
            Some(EnemyState::Stun)
        } else {
            self.unit.has(Flag::Frozen).then_some(EnemyState::Frozen)
        }
    }
    /// TruncateCurrentPos, which ends each tick of its state machine (2B908E8).
    pub(crate) fn truncate(&mut self) {
        self.position = store(self.position);
    }
    /// The cursor of an enemy that is alive after its state and its buffs (2B8D5D8, 2B8D6D0).
    /// Returns whether it is at its exit.
    pub(crate) fn tick_cursor(&mut self, stage: &Stage, dt: Fp) -> bool {
        let locator = self.cursor.locator(self.position);
        self.cursor.tick(stage, locator, dt);
        self.cursor.at_exit(stage, locator)
    }
    /// OnTickAfterDead 2B8DA5C, for any other: one that left through its exit walks on.
    pub(crate) fn tick_after_dead(&mut self, stage: &Stage, dt: Fp) {
        if !is_zero(self.cont_dir) {
            let locator = self.cursor.locator(self.position);
            let (dx, dy) = self.move_delta(stage, locator, self.cont_dir, dt.as_float());
            self.position = store((dx + self.position.0, dy + self.position.1));
        }
    }

    /// Returns where the move makes it look, if it does.
    pub(crate) fn move_by_cursor(&mut self, stage: &Stage, dt: f32) -> Option<Vec2> {
        let (x, y) = self.position;
        let grid = GridPosition::from_vector_position(x, y);
        if !stage.map.contains(grid) {
            // SB3: an invalid position returns directly, without changing velocity.
            let (dx, dy) = stage.map.go_back(grid);
            let speed = self.controller.speed;
            self.position = store((x + (dx * speed) * dt, y + (dy * speed) * dt));
            return Some(self.route_facing(stage, (dx, dy)));
        }
        let locator = self.cursor.locator(self.position);
        let step = self.controller.speed * dt;
        let (target, reached) = self.cursor.predict_reached(stage, locator, step);
        if reached {
            // SB1: snapping preserves both the last velocity and the obstacle ticker.
            self.position = store(target);
            return None;
        }
        let direction = self.cursor.next_direction(stage, locator);
        let (mut dx, mut dy) = self.move_delta(stage, locator, direction, dt);
        let next = GridPosition::from_vector_position(dx + x, dy + y);
        if next != grid && !stage.map.passable(next, self.cursor.route(stage).mode) {
            // SB2: reflect the displacement, not the controller's velocity.
            let center = next.center();
            let n = norm((center.0 - x, center.1 - y));
            let t = dy * n.1 + dx * n.0;
            let t = t + t;
            dx -= n.0 * t;
            dy -= n.1 * t;
        }
        self.position = store((dx + x, dy + y));
        // 2B897BC–D8: no turn in the last quarter tile, which covers every snap above.
        (!within(target, (x, y), 0.25)).then(|| self.route_facing(stage, direction))
    }

    /// `_CalculateFaceDirection` (0x2B88094): an almost vertical move faces the next turn.
    pub(crate) fn route_facing(&self, stage: &Stage, direction: Vec2) -> Vec2 {
        if direction.1.abs() > 0.992 {
            let locator = self.cursor.locator(self.position);
            let turn = self.cursor.next_turn(stage, locator, direction);
            if !is_zero(turn) {
                return turn;
            }
        }
        direction
    }
    /// SetBodyDirectionWithPolicy 2B87B48, once its graphic looks `to` there.
    pub(crate) fn body_direction(&self, to: Vec2) -> u8 {
        match (self.sideways, self.unit.left) {
            (false, _) => parse_direction(to, 0.),
            // Unit.faceLOrR 2BC3D18.
            (true, false) => 1,
            (true, true) => 3,
        }
    }

    fn move_delta(&mut self, stage: &Stage, locator: Vec2, direction: Vec2, dt: f32) -> Vec2 {
        self.controller.delta(
            &stage.map,
            self.cursor.route(stage).mode,
            self.position,
            locator,
            direction,
            dt,
        )
    }

    pub(crate) fn template(&self) -> usize {
        self.template
    }

    /// The body in Physics2D.Simulate, whose world-space round trip the next MOVE reads before any
    /// deterministic truncation. A pushed one moves by its velocity until a highland tile stops it.
    pub(crate) fn simulate(&mut self, map: &TileMap, dt: f32) {
        let anchor = map.anchor();
        let mut world = (self.position.0 + anchor.0, self.position.1 + anchor.1);
        if let (Some(EnemyState::Unbalance), Some(capsule)) = (self.state(), &self.capsule) {
            let contacts = &mut self.contacts;
            (world, self.pushed) = contacts.step(map, capsule, world, self.pushed, dt);
        }
        self.position = (world.0 - anchor.0, world.1 - anchor.1);
    }

    /// UnbalanceState.OnAfterPhysicSimulate 2B98950 stores what it reads.
    pub(crate) fn after_simulate(&mut self, map: &TileMap) {
        let (anchor, end) = (map.anchor(), store(self.position));
        let world = (end.0 + anchor.0, end.1 + anchor.1);
        self.position = (world.0 - anchor.0, world.1 - anchor.1);
    }

    /// Whether it slides beside a highland tile: _CheckCollideWithHighLand 2B97D2C at the scope that
    /// OnTick asks for (2B98348). It compares boxes and does not ask the physics.
    pub(crate) fn beside_highland(&self, map: &TileMap) -> bool {
        let (Some(EnemyState::Unbalance), Some(capsule), true) =
            (self.state(), &self.capsule, self.ground)
        else {
            return false;
        };
        let (x, y) = self.position;
        let anchor = map.anchor();
        let Bounds { lower, upper } = capsule.bounds((x + anchor.0, y + anchor.1));
        let reach = |low: f32, high: f32| (high - low) * 0.5 + 0.005;
        let reach = (reach(lower.0, upper.0), reach(lower.1, upper.1));
        let own = GridPosition::from_vector_position(x, y);
        EIGHT.iter().any(|&(row, col)| {
            let near = |step: i32, tile: i32, centre: f32, reach: f32| {
                step == 0 || ((tile as f32 - centre).abs() - reach) - 0.5 < 0.
            };
            let tile = GridPosition {
                row: own.row + row,
                col: own.col + col,
            };
            map.highland(tile)
                && near(col, tile.col, x, reach.0)
                && near(row, tile.row, capsule.offset + y, reach.1)
        })
    }

    pub(crate) fn foot_offset(&self) -> (f32, f32) {
        self.controller.foot_offset
    }

    pub fn prefab_key(&self) -> &str {
        &self.prefab_key
    }

    /// Enemy.hatred 2B7A124, constants 9ED61D4 and 9ED1CB4: the nearer to the exit the more, and
    /// each taunt level outweighs that.
    pub(crate) fn hatred(&self, stage: &Stage) -> Fp {
        const GAP: f32 = 1e8;
        let distance = self.cursor.estimate(stage, self.position);
        Fp::from_float(-distance).clamp(Fp::from_float(-GAP), Fp::from_float(GAP))
            + Fp::from_float(self.unit.taunt() as f32 * GAP)
    }
    pub fn map_position(&self) -> (f32, f32) {
        self.position
    }

    pub fn state(&self) -> Option<EnemyState> {
        use EnemyState::*;
        let states = [
            Move, Attack, Combat, Stun, Dead, Born, ReachExit, Unbalance, Disappear, Frozen,
        ];
        let current = self.unit.machine.current();
        states.into_iter().find(|&state| state as i32 == current)
    }

    pub fn cursor_index(&self) -> i32 {
        self.cursor.index as i32
    }

    pub(crate) fn velocity(&self) -> Vec2 {
        self.controller.velocity
    }
}
