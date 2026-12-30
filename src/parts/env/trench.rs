//! Act55SideManager: a trench must be reachable from an entrance and lead to an exit.
use super::*;
use crate::engine::Arg;
use crate::stage::map::{FOUR, MotionMode::Walk};
use std::collections::HashSet;

struct Trench;
impl Manager for Trench {}

pub(in crate::parts) fn read(_: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Trench))
}

#[derive(Default)]
struct Layout {
    starts: Vec<Grid>,
    ends: Vec<Grid>,
    trenches: Vec<Grid>,
}
#[derive(Clone, Default)]
struct Links {
    layout: Arc<Layout>,
    logged: HashSet<(Grid, Grid)>,
    pending: bool,
}

// 28DA19C–28DA208: BLOCKING_TRAP_KEYS, shared by slot checks and both callbacks.
fn blocks(b: &B, id: Id) -> bool {
    matches!(
        b.unit_key(id),
        "trap_342_dsjhye" | "trap_347_dsjfye" | "trap_355_dsjsye"
    )
}

impl Component for Trench {
    fn init(&self, b: &mut B, me: Part) {
        let mut layout = Layout::default();
        let tile = b
            .board(Some(&b.environment(me.uid).unwrap().board))
            .project("tile.");
        for g in b.all_tiles() {
            match &*b.tile(g).key {
                "tile_start" => layout.starts.push(g),
                "tile_end" => layout.ends.push(g),
                "tile_trench" => {
                    layout.trenches.push(g);
                    b.tile_mut(g).board.assign(&tile);
                }
                _ => {}
            }
        }
        b.env_state(me).add(Links {
            layout: Arc::new(layout),
            ..Default::default()
        });
        for event in [BattleEvent::UnitBorn, BattleEvent::UnitFinish] {
            let changed = move |b: &mut B, (id, _): (Option<Id>, Arg)| {
                if id.is_some_and(|id| b.is_character(id) && blocks(b, id)) {
                    b.env_state(me).get_mut::<Links>().pending = true;
                }
            };
            b.env_listen(me.uid, event, Arc::new(changed));
        }
    }
    fn post_init(&self, b: &mut B, me: Part) {
        refresh(b, me);
    }
    fn tick(&self, b: &mut B, me: Part, _: Fp) {
        if std::mem::take(&mut b.env_state(me).get_mut::<Links>().pending) {
            refresh(b, me);
        }
    }
}

// 28D875C: reverse swaps the edge, not the order of neighbours.
fn neighbours(b: &B, g: Grid, reverse: bool) -> impl Iterator<Item = Grid> + '_ {
    let map = b.map();
    FOUR.into_iter()
        .enumerate()
        .filter_map(move |(dir, (row, col))| {
            let next = Grid {
                row: g.row + row,
                col: g.col + col,
            };
            let (from, to, dir) = if reverse {
                (next, g, (dir + 2) % 4)
            } else {
                (g, next, dir)
            };
            (map.goes(from, Walk, dir) && map.passable(to, Walk)).then_some(next)
        })
}

// 28D7D84: seed every source before expanding the first trench. Only the FIFO determines order.
fn reachable(b: &B, open: &HashSet<Grid>, seeds: &[Grid], reverse: bool) -> Vec<Grid> {
    let mut queue = seeds.to_vec();
    let mut seen = HashSet::new();
    let mut i = 0;
    while i < queue.len() {
        for next in neighbours(b, queue[i], reverse) {
            if open.contains(&next) && seen.insert(next) {
                queue.push(next);
            }
        }
        i += 1;
    }
    queue.drain(..seeds.len());
    queue
}

fn refresh(b: &mut B, me: Part) {
    let layout = b.env_state(me).get::<Links>().layout.clone();
    let open = layout
        .trenches
        .iter()
        .copied()
        .filter(|&g| !b.occupants(g).any(|id| blocks(b, id)))
        .collect();
    let mut connected = reachable(b, &open, &layout.starts, false);
    let back = reachable(b, &open, &layout.ends, true);
    connected.retain(|g| back.contains(g));
    // 28D80F8: each ordered start/end pair counts once, even after reconnection.
    if !connected.is_empty()
        && b.env_state(me).get::<Links>().logged.len() < layout.starts.len() * layout.ends.len()
    {
        for &start in &layout.starts {
            let through = reachable(b, &open, &[start], false);
            for &end in &layout.ends {
                if neighbours(b, end, true).any(|g| through.contains(&g))
                    && b.env_state(me)
                        .get_mut::<Links>()
                        .logged
                        .insert((start, end))
                {
                    crate::parts::node::log::add(b, "SIMPLE,,act55side_trench_link".into(), 1);
                }
            }
        }
    }
    // 28D771C: all attaches precede all detaches. The executor owns repeated subscriptions.
    let mut send = |g, name| {
        b.change_env(
            me.uid,
            Change {
                tile: Some(g),
                name,
                ..Default::default()
            },
        )
    };
    for &g in &connected {
        send(g, "connected_trench_buff_attach");
    }
    for &g in &layout.trenches {
        if !connected.contains(&g) {
            send(g, "connected_trench_buff_detach");
        }
    }
}
