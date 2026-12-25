use super::map::{FOUR, TileMap};
use super::{GridPosition, RouteMap, RouteNode, Stage};
use crate::engine::Fp;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};

#[derive(Clone)]
pub(crate) struct Route {
    pub(crate) mode: i32,
    pub(crate) start: GridPosition,
    pub(crate) end: GridPosition,
    pub(crate) spawn_random_range: (f32, f32),
    pub(crate) checkpoints: Vec<Checkpoint>,
}

#[derive(Clone)]
pub(crate) enum Checkpoint {
    Move {
        target: GridPosition,
        remaining: i32,
    },
    WaitForSeconds {
        time: Fp,
    },
}

// Diagonal movement and profile 0 are fixed. Routes sharing a target can share immutable nodes.
pub(super) type Tables = HashMap<(GridPosition, i32), Vec<RouteNode>>;

impl Stage {
    /// Map.TryGetInitialLOrR (2969F14): the side of `column` on which the routes start, unless they
    /// start on both or all in it.
    pub(crate) fn starts_beside(&self, column: i32) -> Option<Ordering> {
        let sides = self.starts.iter().map(|start| start.cmp(&column));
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
        let route = self.routes.get(route_index)?.as_ref()?;
        let target = match map {
            RouteMap::Target => route.end,
            RouteMap::Checkpoint(i) => match route.checkpoints.get(i)? {
                Checkpoint::Move { target, .. } => *target,
                Checkpoint::WaitForSeconds { .. } => return None,
            },
        };
        self.map
            .contains(position)
            .then(|| self.tables[&(target, route.mode)][self.map.index(position)])
    }
}

pub(super) fn build(
    map: &TileMap,
    route: &mut Route,
    tables: &mut Tables,
) -> Result<(), &'static str> {
    let mut later = route.end;
    tables
        .entry((later, route.mode))
        .or_insert_with(|| generate(map, later, route.mode));
    let mut tail = 0;
    for checkpoint in route.checkpoints.iter_mut().rev() {
        let Checkpoint::Move { target, remaining } = checkpoint else {
            continue;
        };
        let target = *target;
        let distance = tables[&(later, route.mode)][map.index(target)].distance;
        if distance < 0 {
            return Err("routes[].checkpoints[].position");
        }
        tail += distance;
        *remaining = tail;
        tables
            .entry((target, route.mode))
            .or_insert_with(|| generate(map, target, route.mode));
        later = target;
    }
    if tables[&(later, route.mode)][map.index(route.start)].distance < 0 {
        return Err("routes[].startPosition");
    }
    Ok(())
}

/// SPFA.GenerateNextMap (0x297EDF4, 0x297F3A4). All admitted tiles have cost one and no blocked edges.
fn generate(map: &TileMap, target: GridPosition, mode: i32) -> Vec<RouteNode> {
    let mut nodes = vec![
        RouteNode {
            next: None,
            distance: -1
        };
        map.height * map.width
    ];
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
        let distance = nodes[i].distance.wrapping_add(1);
        for (dr, dc) in FOUR {
            let q = GridPosition {
                row: p.row + dr,
                col: p.col + dc,
            };
            if !map.passable(q, mode) {
                continue;
            }
            let j = map.index(q);
            if nodes[j].distance >= 0 && distance >= nodes[j].distance {
                continue;
            }
            nodes[j] = RouteNode {
                next: Some(p),
                distance,
            };
            if !open[j] {
                open[j] = true;
                queue.push_back(q);
            }
        }
    }
    // Earlier cells in row-major order already have shortened pointers.
    for i in 0..nodes.len() {
        let Some(mut q) = nodes[i].next else { continue };
        let p = GridPosition {
            row: (i / map.width) as i32,
            col: (i % map.width) as i32,
        };
        while let Some(b) = nodes[map.index(q)].next {
            if !ray(map, &nodes, p, b) {
                break;
            }
            q = b;
        }
        nodes[i].next = Some(q);
    }
    nodes
}

fn ray(map: &TileMap, nodes: &[RouteNode], a: GridPosition, b: GridPosition) -> bool {
    // A valid node is passable in all directions and never obstacle-like because level.rs
    // requires empty mapData.blockEdges, base Tile (no HoleTile) at mapData.tiles[].tileKey,
    // and no applicable rune at runes[].difficultyMask. Revisit go() if any rule changes.
    let bad = |p| nodes[map.index(p)].distance < 0;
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
    if m <= 1 {
        for row in a.row.min(b.row)..=a.row.max(b.row) {
            for col in a.col.min(b.col)..=a.col.max(b.col) {
                if bad(GridPosition { row, col }) {
                    return false;
                }
            }
        }
    }
    let mut error = -d;
    let mut y = y0;
    for x in x0..=x1 {
        if bad(cell(x, y)) {
            return false;
        }
        error += 2 * m;
        if error >= 0 && x < x1 {
            if bad(cell(x, y + step)) || bad(cell(x + 1, y)) {
                return false;
            }
            y += step;
            error -= 2 * d;
        }
    }
    true
}
