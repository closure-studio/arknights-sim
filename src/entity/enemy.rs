use super::cursor::DirectionCursor;
use super::move_controller::MoveController;
use crate::engine::{Fp, LegacyRandom};
use crate::math::store;
use crate::stage::Stage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyState {
    Move = 1,
    Born = 6,
}

#[derive(Clone)]
enum State {
    Born { _remaining: Fp },
}

#[derive(Clone)]
pub struct Enemy {
    prefab_key: String,
    _template: usize,
    position: (f32, f32),
    _pos_in_last_frame: (f32, f32),
    state: State,
    cursor: DirectionCursor,
    controller: MoveController,
}

impl Enemy {
    /// Enemy.Init and OnBorn (0x2B866CC, 0x2B87424).
    pub(crate) fn spawn(
        stage: &Stage,
        template: usize,
        route_index: usize,
        random: &mut LegacyRandom,
        recycled: &mut [u32],
    ) -> Self {
        let Some(route) = &stage.routes[route_index] else {
            unreachable!("Stage::load requires an existing WALK or FLY route for SPAWN")
        };
        let Some((key, (_, prefab))) = stage.enemies.iter().nth(template) else {
            unreachable!("Stage::load requires a resolved template for each SPAWN")
        };
        // The recycled holders are always on top of the native LIFO pool.
        let pooled = recycled[template] > 0;
        let holder = if pooled {
            recycled[template] -= 1;
            store(prefab.holder)
        } else {
            prefab.holder
        };
        let (x, y) = route.spawn_random_range;
        let offset = (random.range_float(-x, x), random.range_float(-y, y));
        let position = store((
            route.start.col as f32 + offset.0,
            route.start.row as f32 + offset.1,
        ));
        Self {
            prefab_key: key.clone(),
            _template: template,
            position,
            _pos_in_last_frame: position,
            cursor: DirectionCursor::new(
                stage,
                route_index,
                position,
                offset,
                route.checkpoints.is_empty(),
            ),
            state: State::Born {
                _remaining: Fp::from(0),
            },
            controller: MoveController::start(position, holder, stage.map.anchor()),
        }
    }

    pub(crate) fn foot_offset(&self) -> (f32, f32) {
        self.controller.foot_offset
    }

    pub fn prefab_key(&self) -> &str {
        &self.prefab_key
    }

    pub fn map_position(&self) -> (f32, f32) {
        self.position
    }

    pub fn state(&self) -> Option<EnemyState> {
        match self.state {
            State::Born { .. } => Some(EnemyState::Born),
        }
    }

    pub fn cursor_index(&self) -> i32 {
        self.cursor.index
    }
}
