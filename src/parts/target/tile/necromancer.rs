//! NecromancerQueueTileSelector 2B2C530–2B2E388.
use super::*;
use crate::entity::{AbilityRef, States};
use std::collections::VecDeque;

#[derive(Debug)]
pub(super) struct Config {
    other: Option<String>,
    verify: bool,
    range: bool,
    morphs: bool,
}

pub(in crate::parts) fn read(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let mode = f.member(
        "_necromancerFilterType",
        &[("TECNO", 0), ("MORPHS", 1)],
        Scope("require TECNO or MORPHS"),
    )?;
    let other = if f.truth("_useOtherSelectorQueue")? {
        Some(f.word("_selectorAbilityName")?.unwrap_or_default())
    } else {
        f.ignore(Unused::Native, &["_selectorAbilityName"]);
        None
    };
    let config = Config {
        other,
        verify: f.truth("_verifyQueueTile")?,
        range: f.truth("_verifyInRange")?,
        morphs: mode == 1,
    };
    Ok(Arc::new(read_tiles(f, None, Some(config))?))
}

type Entries = VecDeque<(GridPosition, bool)>;
#[derive(Clone)]
enum Queue {
    Own(Entries),
    Borrow {
        name: String,
        bound: Option<AbilityRef>,
    },
}

/// 2B2C530: cache only a successful lookup, never a queue shared across battles.
fn queue<'a>(b: &'a mut BattleController, s: &SelectorRef) -> Option<&'a mut Entries> {
    let mut current = s.clone();
    let mut path = Vec::new();
    let mut source = None;
    while let Queue::Borrow { name, bound } = b.selector(&current).own.find::<Queue>()? {
        if path.contains(&current) {
            return None;
        }
        let ability = bound.clone().or_else(|| {
            let owner = b.selector(&current).owner.lock(b)?;
            b.named_ability(owner, name)
        })?;
        path.push(current);
        current = b.ability_selector(&ability)?;
        source = Some(ability);
    }
    for borrower in path {
        if let Queue::Borrow { bound, .. } = b.selector_mut(&borrower).own.get_mut::<Queue>() {
            *bound = source.clone();
        }
    }
    match b.selector_mut(&current).own.get_mut::<Queue>() {
        Queue::Own(entries) => Some(entries),
        Queue::Borrow { .. } => unreachable!(),
    }
}

/// 3362EE4/2B2C9C4: wrong class fails, but a queue not yet available only loses this push.
pub(in crate::parts) fn push(
    b: &mut BattleController,
    s: &SelectorRef,
    tile: GridPosition,
    ignore: bool,
) -> bool {
    if b.selector(s).own.find::<Queue>().is_none() {
        return false;
    }
    if let Some(q) = queue(b, s) {
        q.push_back((tile, ignore));
    }
    true
}

/// 2B11D90: NecromancerUpgradeTokenSelector takes no queue but that of this class.
pub(in crate::parts) fn has_queue(b: &BattleController, a: &AbilityRef) -> bool {
    b.ability_selector(a)
        .is_some_and(|s| b.selector(&s).own.find::<Queue>().is_some())
}

/// 2B12134.
pub(in crate::parts) fn next_tile(
    b: &mut BattleController,
    a: &AbilityRef,
) -> Option<GridPosition> {
    let s = b.ability_selector(a)?;
    queue(b, &s)?.pop_front().map(|(tile, _)| tile)
}

impl Config {
    pub(super) fn reset(&self, state: &mut States) {
        match state.find_mut::<Queue>() {
            Some(Queue::Own(entries)) => entries.clear(), // 2B2C81C
            Some(Queue::Borrow { bound, .. }) => *bound = None, // 2B2C7E8
            None => state.add(match &self.other {
                Some(name) => Queue::Borrow {
                    name: name.clone(),
                    bound: None,
                },
                None => Queue::Own(Entries::new()),
            }),
        }
    }

    /// 2B2CB40 consumes one entry before verification; even a rejected entry may already be in the list.
    pub(super) fn filter(
        &self,
        base: &Tiles,
        b: &mut BattleController,
        s: &SelectorRef,
        tiles: &mut Vec<GridPosition>,
    ) {
        let pending = queue(b, s).and_then(Entries::pop_front);
        if let Some((tile, ignore)) = pending {
            let own = b.selector(s);
            let valid = !self.verify || base.options.accepts(b, tile);
            let inside = !self.range
                || ignore
                || own
                    .range
                    .as_ref()
                    .zip(own.owner.lock(b))
                    .is_some_and(|(r, id)| {
                        b.find_tiles_in_range(r, b.ability_position(id))
                            .contains(&tile)
                            && base.validates_tile(b, own, tile)
                    });
            if valid && inside {
                tiles.push(tile);
            }
        }
        tiles.retain(|&t| b.bottom(t).is_none());
        let count = tiles.len();
        b.random_imp().shuffle(tiles, count);
        let selector = b.selector(s);
        let most = selector.given.most;
        // 2B2CF80 vs 2B2D020: TECNO promotes the queued tile after partitioning, MORPHS before.
        if !self.morphs {
            enemies_first(b, selector, tiles);
        }
        let first = pending.and_then(|(tile, _)| tiles.iter().position(|&t| t == tile));
        if let Some(i) = first {
            tiles.swap(0, i);
        }
        if self.morphs {
            let reserved = usize::from(first.is_some());
            let mut start = reserved;
            for i in reserved..count {
                if start >= most {
                    break;
                }
                if has_enemy(b, selector, tiles[i]) {
                    tiles.swap(start, i);
                    start += 1;
                }
            }
            if start < most.min(count) {
                fill_nearest(b, s, tiles, start, most.min(count));
            }
        }
        tiles.truncate(most);
    }
}

/// 2B2DC30/2B2E1D4: partial selection by squared XY distance, retaining the first minimum.
fn fill_nearest(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut [GridPosition],
    start: usize,
    end: usize,
) {
    let Some(owner) = b.selector(s).owner.lock(b) else {
        return;
    };
    let Some(enemies) = b
        .search_range(s, b.ability_position(owner))
        .filter(|v| !v.is_empty())
    else {
        return;
    };
    let tiles = &mut tiles[start..];
    let mut distances: Vec<_> = tiles
        .iter()
        .map(|t| {
            let (x, y) = t.center();
            enemies
                .iter()
                .map(|&id| {
                    let (u, v) = b.ability_position(id);
                    (x - u) * (x - u) + (y - v) * (y - v)
                })
                .fold(f32::MAX, f32::min)
        })
        .collect();
    for i in 0..end - start {
        let mut best = i;
        for j in i + 1..tiles.len() {
            if distances[j] < distances[best] {
                best = j;
            }
        }
        tiles.swap(i, best);
        distances.swap(i, best);
    }
}
