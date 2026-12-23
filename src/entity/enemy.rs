use super::ability::AbilityId;
use super::cursor::DirectionCursor;
use super::move_controller::MoveController;
use crate::engine::{Fp, LegacyRandom};
use crate::math::{Vec2, is_zero, norm, store, within};
use crate::stage::{GridPosition, Stage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyState {
    Move = 1,
    Attack = 2,
    Combat = 3,
    Stun = 4,
    Dead = 5,
    Born = 6,
}

#[derive(Clone)]
enum State {
    Born { remaining: Fp },
    Move,
    Attack,
    Combat,
    Stun,
    Dead,
    Finished { cont_dir: Vec2 },
}

pub(crate) struct TickOutcome {
    pub(crate) transition: Option<(i32, i32)>,
    pub(crate) reached_exit: bool,
    pub(crate) cursor_index: i32,
    pub(crate) position: Vec2,
    pub(crate) velocity: Vec2,
}

#[derive(Clone)]
pub struct Enemy {
    pub(crate) unit: super::Unit,
    prefab_key: String,
    template: usize,
    position: Vec2,
    pub(crate) holder: Vec2,
    state: State,
    cursor: DirectionCursor,
    controller: MoveController,
    pub(crate) blocker: Option<crate::engine::InstanceId>,
    pub(crate) ground: bool,
    pub(crate) volume: i32,
    pub(crate) life_reduction: i32,
    tween: Option<(Vec2, Vec2, Fp)>,
}

impl Enemy {
    const REACH_EXIT: i32 = 7;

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
        let (x, y) = route.spawn_random_range;
        let offset = (random.range_float(-x, x), random.range_float(-y, y));
        let start = route.start.center();
        let position = store((start.0 + offset.0, start.1 + offset.1));
        let mut enemy = Self {
            unit,
            holder,
            blocker: None,
            volume: run.enemies[template].volume,
            life_reduction: data.life_reduction,
            ground: route.mode == 0,
            tween: None,
            prefab_key: key.clone(),
            template,
            position,
            cursor: DirectionCursor::new(route_index, position, offset, route),
            state: State::Born {
                remaining: Fp::from(0),
            },
            controller: MoveController::start(
                position,
                holder,
                stage.map.anchor(),
                data.move_speed,
                prefab,
            ),
        };
        enemy.unit.stun_immune = data.stun_immune;
        // InitFaceTo (0x2B87800) asks the cursor, which may already pass its first node.
        let locator = enemy.cursor.locator(position);
        let direction = enemy.cursor.next_direction(stage, locator);
        enemy.unit.face(direction);
        enemy
    }

    pub(crate) fn block(&mut self, owner: crate::engine::InstanceId, target: Vec2) {
        self.blocker = Some(owner);
        self.tween = Some((self.position, target, Fp::from(0)));
    }
    /// Enemy.ReleaseFromBlocker 2B89B80: with or without a blocker, the block displacement is killed
    /// where it is (2B89CD4-D1C).
    pub(crate) fn unblock(&mut self) -> Option<crate::engine::InstanceId> {
        self.tween = None;
        self.blocker.take()
    }
    pub(crate) fn stable_position(&self) -> Vec2 {
        self.tween.map_or(self.position, |(_, end, _)| end)
    }
    // Enemy._MoveToBlockPosition 2B8097C; Tween.Tick 3A51F58.
    pub(crate) fn tween(&mut self, dt: Fp) {
        let Some((start, end, t)) = &mut self.tween else {
            return;
        };
        *t = *t + dt;
        let duration = Fp::from_float(0.2);
        if *t >= duration {
            self.position = store(*end);
            self.tween = None;
            return;
        }
        let f = (*t / duration).as_float();
        self.position = store((
            start.0 + (end.0 - start.0) * f,
            start.1 + (end.1 - start.1) * f,
        ));
    }
    /// The change as `(from, to)`, `to` = -1 once finished.
    fn transition(&mut self, next: State) -> (i32, i32) {
        let from = self.state().unwrap() as i32;
        self.state = next;
        (
            from,
            self.state().map_or(super::Unit::FINISHED, |s| s as i32),
        )
    }
    pub(crate) fn die(&mut self) -> [(i32, i32); 2] {
        [
            self.transition(State::Dead),
            self.transition(State::Finished { cont_dir: (0., 0.) }),
        ]
    }
    /// REACH_EXIT, then the end. STUN refuses REACH_EXIT (2B95848–88), so FinishMe stops the
    /// machine in STUN (27BE424, 462C6D0).
    pub(crate) fn exit(&mut self, stage: &Stage) -> (i32, i32) {
        let cont_dir = self.cursor.direction_after_exit(stage);
        let (from, finished) = self.transition(State::Finished { cont_dir });
        let stunned = from == EnemyState::Stun as i32;
        (from, if stunned { finished } else { Self::REACH_EXIT })
    }
    pub(crate) fn resume_move(&mut self) -> (i32, i32) {
        self.transition(State::Move)
    }
    /// Enemy.OnTick (0x2B8D4C0). Only the state at entry runs its tick.
    pub(crate) fn on_tick(&mut self, stage: &Stage, dt: Fp, attack: bool) -> TickOutcome {
        let (abilities, slots) = (&self.unit.abilities, self.unit.slots());
        let casting = |slot: Option<AbilityId>| slot.is_some_and(|a| abilities[a.0].cast.is_some());
        let transition = match &mut self.state {
            State::Born { remaining } => {
                *remaining = *remaining - dt;
                (*remaining <= Fp::from(0)).then(|| self.resume_move())
            }
            // Each of the three polls the flag first (2B91CE8, 2B92C54, 2B9518C); BORN does not.
            State::Move | State::Attack | State::Combat if self.unit.stunned() => {
                Some(self.transition(State::Stun))
            }
            State::Stun if !self.unit.stunned() => Some(self.resume_move()),
            State::Move if self.blocker.is_some() => Some(self.transition(State::Combat)),
            State::Move if attack => Some(self.transition(State::Attack)),
            State::Move => {
                self.move_by_cursor(stage, dt.as_float());
                None
            }
            State::Attack if !casting(slots.attack.map(|(ability, _)| ability)) => {
                Some(self.resume_move())
            }
            State::Combat if !casting(slots.combat) && self.blocker.is_none() => {
                Some(self.resume_move())
            }
            State::Attack | State::Combat | State::Stun | State::Dead | State::Finished { .. } => {
                None
            }
        };
        self.position = store(self.position);
        let reached_exit = match self.state {
            State::Finished { cont_dir } => {
                if !is_zero(cont_dir) {
                    let locator = self.cursor.locator(self.position);
                    let (dx, dy) = self.move_delta(stage, locator, cont_dir, dt.as_float());
                    self.position = store((dx + self.position.0, dy + self.position.1));
                }
                false
            }
            State::Dead
            | State::Born { .. }
            | State::Move
            | State::Attack
            | State::Combat
            | State::Stun => {
                let locator = self.cursor.locator(self.position);
                self.cursor.tick(stage, locator, dt);
                self.cursor.at_exit(stage, locator)
            }
        };
        TickOutcome {
            transition,
            reached_exit,
            cursor_index: self.cursor_index(),
            position: self.position,
            velocity: self.controller.velocity,
        }
    }

    fn move_by_cursor(&mut self, stage: &Stage, dt: f32) {
        let (x, y) = self.position;
        let grid = GridPosition::from_vector_position(x, y);
        if !stage.map.contains(grid) {
            // SB3: an invalid position returns directly, without changing velocity.
            let (dx, dy) = stage.map.go_back(grid);
            let speed = self.controller.speed;
            self.position = store((x + (dx * speed) * dt, y + (dy * speed) * dt));
            self.face_route(stage, (dx, dy));
            return;
        }
        let locator = self.cursor.locator(self.position);
        let step = self.controller.speed * dt;
        let (target, reached) = self.cursor.predict_reached(stage, locator, step);
        if reached {
            // SB1: snapping preserves both the last velocity and the obstacle ticker.
            self.position = store(target);
            return;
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
        if !within(target, (x, y), 0.25) {
            self.face_route(stage, direction);
        }
    }

    /// `_CalculateFaceDirection` (0x2B88094): an almost vertical move faces the next turn.
    fn face_route(&mut self, stage: &Stage, direction: Vec2) {
        let mut facing = direction;
        if direction.1.abs() > 0.992 {
            let locator = self.cursor.locator(self.position);
            let turn = self.cursor.next_turn(stage, locator, direction);
            if !is_zero(turn) {
                facing = turn;
            }
        }
        self.unit.face(facing);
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

    pub(crate) fn write_back_position(&mut self, anchor: Vec2) {
        // The next MOVE reads this world-space round trip before any deterministic truncation.
        let (x, y) = self.position;
        self.position = ((x + anchor.0) - anchor.0, (y + anchor.1) - anchor.1);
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
        match self.state {
            State::Born { .. } => Some(EnemyState::Born),
            State::Attack => Some(EnemyState::Attack),
            State::Combat => Some(EnemyState::Combat),
            State::Stun => Some(EnemyState::Stun),
            State::Dead => Some(EnemyState::Dead),
            State::Move => Some(EnemyState::Move),
            State::Finished { .. } => None,
        }
    }

    pub fn cursor_index(&self) -> i32 {
        self.cursor.index as i32
    }
}
