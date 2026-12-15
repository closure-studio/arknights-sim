use super::Board;
use crate::{
    FPS, Result,
    data::schema::{Checkpoint, Point, Route},
    simulation::clock::ticks,
};
use std::collections::{BTreeMap, VecDeque};
impl Board {
    fn path(&self, start: Point, end: Point, mask: u32) -> Result<Vec<Point>> {
        let mut queue = VecDeque::from([start]);
        let mut parents = BTreeMap::from([(start, start)]);
        while let Some(p) = queue.pop_front() {
            if p == end {
                let mut steps = vec![];
                let mut node = end;
                while node != start {
                    steps.push(node);
                    node = parents[&node];
                }
                steps.reverse();
                return Ok(steps);
            }
            for (dr, dc) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
                let next = Point {
                    row: p.row + dr,
                    col: p.col + dc,
                };
                if !parents.contains_key(&next)
                    && self
                        .tile(next.row as usize, next.col as usize)
                        .is_some_and(|t| t.passable_mask & mask != 0)
                {
                    parents.insert(next, p);
                    queue.push_back(next);
                }
            }
        }
        Err(format!("unreachable {start:?} -> {end:?}").into())
    }
    pub(super) fn trajectory(&self, route: &Route, speed: f64) -> Result<Vec<[f64; 2]>> {
        if speed <= 0.0 {
            return Err("invalid speed".into());
        }
        let frames = (FPS as f64 / speed).ceil() as usize;
        if !(1..=1_000_000).contains(&frames) {
            return Err("unsupported movement duration".into());
        }
        let mask = match route.motion_mode {
            0 => 1,
            1 => 2,
            _ => return Err("unsupported route motion mode".into()),
        };
        let mut p = route.start_position;
        for point in [p, route.end_position] {
            if self.tile(point.row as usize, point.col as usize).is_none() {
                return Err("route endpoint outside map".into());
            }
        }
        let mut track = vec![[p.row as f64, p.col as f64]];
        let end = Checkpoint {
            r#type: 0,
            position: route.end_position,
            time: 0.0,
        };
        for cp in route.checkpoints.iter().flatten().chain([&end]) {
            match cp.r#type {
                1 => {
                    let len = track.len().saturating_add(ticks(cp.time));
                    if len > 1_000_000 {
                        return Err("route too long".into());
                    }
                    track.resize(len, [p.row as f64, p.col as f64]);
                }
                0 => {
                    for target in self.path(p, cp.position, mask)? {
                        if track.len() + frames > 1_000_000 {
                            return Err("route too long".into());
                        }
                        for i in 1..=frames {
                            let interpolate = |a: i32, b: i32| {
                                a as f64 + (b - a) as f64 * i as f64 / frames as f64
                            };
                            track.push([
                                interpolate(p.row, target.row),
                                interpolate(p.col, target.col),
                            ]);
                        }
                        p = target;
                    }
                }
                _ => return Err("unsupported checkpoint".into()),
            }
        }
        Ok(track)
    }
}
