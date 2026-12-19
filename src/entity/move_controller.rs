use crate::math::{EPS, Vec2, norm};
use crate::stage::GridPosition;
use crate::stage::map::{EIGHT, TileMap};
use crate::stage::prefab::Prefab;

const OBSTACLE_PERIOD: u32 = 3;
const MIN_WEIGHT: f32 = 0.5;
const OBSTACLE_OFFSET: f32 = -0.25;

#[derive(Clone)]
pub(super) struct MoveController {
    pub(super) speed: f32,
    steering_factor: f32,
    max_force: f32,
    half_width: f32,
    pub(super) velocity: Vec2,
    obstacle: Vec2,
    obstacle_tick: u32,
    pub(super) foot_offset: Vec2,
}

impl MoveController {
    pub(super) fn start(p: Vec2, d: Vec2, o: Vec2, speed: f32, prefab: &Prefab) -> Self {
        // Fitted map → world → map round trip. Cancelling the anchor changes the bits.
        let offset = |p: f32, d: f32, o: f32| ((p + d) + o) - o - p;
        Self {
            speed,
            steering_factor: prefab.steering_factor,
            max_force: prefab.max_steering_force,
            half_width: prefab.half_body_width,
            velocity: (0.0, 0.0),
            obstacle: (0.0, 0.0),
            obstacle_tick: 0,
            foot_offset: (offset(p.0, d.0, o.0), offset(p.1, d.1, o.1)),
        }
    }

    /// CalculateMoveDelta (0x29D3C70). A zero direction still steers the old velocity toward zero.
    pub(super) fn delta(
        &mut self,
        map: &TileMap,
        mode: i32,
        position: Vec2,
        locator: Vec2,
        direction: Vec2,
        dt: f32,
    ) -> Vec2 {
        let speed = self.speed;
        if speed <= EPS {
            return (0.0, 0.0);
        }
        let (vx, vy) = self.velocity;
        let (dx, dy) = norm(direction);
        // This is a call counter: snapping and invalid-cell movement skip the controller.
        if self.obstacle_tick == 0 {
            let foot = (
                position.0 + self.foot_offset.0,
                position.1 + self.foot_offset.1,
            );
            let (fx, fy) = self.obstacle_force(map, mode, locator, foot);
            let t = dx * fx + dy * fy;
            self.obstacle = (fx - dx * t, fy - dy * t);
        }
        self.obstacle_tick = (self.obstacle_tick + 1) % OBSTACLE_PERIOD;
        let weight = ((vx * vx + vy * vy).sqrt() / speed).max(MIN_WEIGHT);
        let mut fx = 0.0 + self.obstacle.0 * weight;
        let mut fy = 0.0 + self.obstacle.1 * weight;
        fx += (dx * speed - vx) * self.steering_factor;
        fy += (dy * speed - vy) * self.steering_factor;
        let force_squared = fx * fx + fy * fy;
        if force_squared > self.max_force * self.max_force {
            let length = force_squared.sqrt();
            fx = self.max_force * (fx / length);
            fy = self.max_force * (fy / length);
        }
        let mut x = vx + fx * dt;
        let mut y = vy + fy * dt;
        let speed_squared = x * x + y * y;
        if speed_squared > speed * speed {
            let length = speed_squared.sqrt();
            x = (x / length) * speed;
            y = (y / length) * speed;
        }
        self.velocity = (x, y);
        (x * dt, y * dt)
    }

    /// ObstacleForce (0x29D4840) selects the cell by locator but measures penetration by foot.
    fn obstacle_force(&self, map: &TileMap, mode: i32, locator: Vec2, foot: Vec2) -> Vec2 {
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
            // Only base Tiles are admitted, so no passable tile is obstacle-like.
            if !map.contains(n) || map.passable(n, mode) {
                continue;
            }
            let (x, y) = (col as f32, row as f32);
            let px = ((foot.0 + self.half_width * x) - center.0) * x;
            let py = ((foot.1 + self.half_width * 0.0) - center.1) * y;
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
}
