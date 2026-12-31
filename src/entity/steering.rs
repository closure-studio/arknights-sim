//! What a move controller keeps of the enemy that it moves.
use crate::engine::PeriodicTicker;
use crate::math::Vec2;
use crate::math::norm;
use crate::parts::controller::MoveControllerClass;
use crate::stage::GridPosition;
use crate::stage::map::{EIGHT, MotionMode, TileMap};
use std::sync::Arc;

const OBSTACLE_OFFSET: f32 = -0.25;

#[derive(Clone)]
pub(crate) struct Steering {
    pub class: Arc<dyn MoveControllerClass>,
    /// m_lastVelocity.
    pub velocity: Vec2,
    /// m_lastObstacleAvoidForce and m_obstacleAvoidTicker, which counts the steps that ask the controller.
    pub obstacle: Vec2,
    pub obstacle_due: PeriodicTicker,
    /// m_lastSeparationForce and m_separationTicker of a SeparateMoveController.
    pub separation: Vec2,
    pub separation_due: PeriodicTicker,
    /// m_footOffset.
    pub foot_offset: Vec2,
}

impl Steering {
    /// m_footOffset of one at `p` whose foot is `d` away from it, on a map at `o`.
    pub fn foot(p: Vec2, d: Vec2, o: Vec2) -> Vec2 {
        // Fitted map → world → map round trip. Cancelling the anchor changes the bits.
        let offset = |p: f32, d: f32, o: f32| ((p + d) + o) - o - p;
        (offset(p.0, d.0, o.0), offset(p.1, d.1, o.1))
    }
    /// Reset 29D3928.
    pub fn new(class: &Arc<dyn MoveControllerClass>) -> Self {
        Self {
            class: Arc::clone(class),
            velocity: (0.0, 0.0),
            obstacle: (0.0, 0.0),
            obstacle_due: class.obstacle_ticker(),
            separation: (0.0, 0.0),
            separation_due: PeriodicTicker::new(class.separation_period()),
            foot_offset: (0., 0.),
        }
    }
}

/// _CalculateObstacleAvoidForce 29D4840 selects the cell by the locator but measures penetration by the foot.
pub(crate) fn obstacle_force(
    map: &TileMap,
    mode: MotionMode,
    half_width: f32,
    locator: Vec2,
    foot: Vec2,
) -> Vec2 {
    let grid = GridPosition::from_vector_position(locator.0, locator.1);
    if !map.contains(grid) {
        return (0.0, 0.0);
    }
    let center = grid.center();
    let neighbors = EIGHT.into_iter().map(|(row, col)| {
        let n = GridPosition {
            row: grid.row + row,
            col: grid.col + col,
        };
        (n, row, col)
    });
    let mut acc = (0.0, 0.0);
    if !map.passable(grid, mode) {
        // SB6: return the first nearest passable offset, without normalizing diagonals.
        let mut best = f32::MAX;
        for (n, row, col) in neighbors {
            if map.passable(n, mode) {
                let (x, y) = n.center();
                let dx = locator.0 - x;
                let dy = locator.1 - y;
                let distance = dx * dx + dy * dy;
                if distance < best {
                    best = distance;
                    acc = (col as f32, row as f32);
                }
            }
        }
        return acc;
    }
    for (n, row, col) in neighbors {
        // 29D4AC4: also what one could walk over but does not like to.
        if !map.contains(n) || !map.obstructs(n, mode) {
            continue;
        }
        let (x, y) = (col as f32, row as f32);
        let px = ((foot.0 + half_width * x) - center.0) * x;
        let py = ((foot.1 + half_width * 0.0) - center.1) * y;
        let ax = (px.max(0.0) + OBSTACLE_OFFSET) * col.abs() as f32;
        let ay = (py.max(0.0) + OBSTACLE_OFFSET) * row.abs() as f32;
        if ax > 0.0 && ay > 0.0 {
            let scale = 2.0 * ((ax + ay) * -0.5);
            acc.0 += scale * x;
            acc.1 += scale * y;
        } else if !(ax <= 0.0 && ay <= 0.0) && row.abs() + col.abs() == 1 {
            acc.0 -= 2.0 * (ax * x);
            acc.1 -= 2.0 * (ay * y);
        }
    }
    norm(acc)
}
