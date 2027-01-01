//! TileSelector: which tiles a trigger asks for, and the kinds of filter that shorten them.
pub(in crate::parts) mod necromancer;
pub(in crate::parts) mod stone;

use super::options::{CATEGORIES, SIDES, UNIT_TYPES, motion};
use crate::engine::OptionsData;
use crate::engine::{
    BattleController, BattleEvent, Blackboard, Fp, Given, InstanceId, Listener, Selector,
    SelectorClass, SelectorRef, TileFilter, UnitEvent, Weights,
};
use crate::parts::node::angel2::DeployPoint;
use crate::parts::tile_filters;
use crate::read::Rule::{Abilities, Levels, Scope};
use crate::read::{Fields, Result, Unused};
use crate::sort::legacy_sort;
use crate::stage::{GridPosition, Tile};
use std::sync::Arc;

/// The most without a limit (2B2C8E8).
const MOST: i32 = 256;
/// SharedConsts.SPAWN_ON_TILE_BLACKLIST (99E0FD0).
pub(in crate::parts) const BLACKLIST: [&str; 4] =
    ["tile_start", "tile_end", "tile_telin", "tile_telout"];

/// ALL: it leaves the tiles as they are (2B2EA14).
pub(in crate::parts) fn all(_: &mut BattleController, _: &SelectorRef, _: &mut Vec<GridPosition>) {}

/// 2B30298 / 2B383A0: front, back, left, right; sort before trimming.
pub(in crate::parts) fn cardinal_neighbours(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let Some(id) = selector.owner.lock(b) else {
        tiles.clear();
        return;
    };
    let root = b.grid(id);
    let facing = b.unit(id).direction as usize;
    let mut slots = [None; 4];
    if facing < 4 {
        for (slot, turn) in slots.iter_mut().zip([0, 2, 3, 1]) {
            let (row, col) = crate::stage::map::FOUR[(facing + turn) % 4];
            let at = GridPosition {
                row: root.row + row,
                col: root.col + col,
            };
            if tiles.contains(&at)
                && b.bottom(at)
                    .is_none_or(|who| b.unit_key(who) == b.unit_key(id))
            {
                *slot = Some(at);
            }
        }
    }
    tiles.clear();
    tiles.extend(slots.into_iter().flatten());
    // 2B3FE1C / 99EF09C / 674F9C4: swap only for a positive whole-second difference.
    for end in (1..tiles.len()).rev() {
        for i in 0..end {
            let swap = match (b.bottom(tiles[i]), b.bottom(tiles[i + 1])) {
                (None, _) => false,
                (Some(_), None) => true,
                (Some(a), Some(c)) => (b.unit(a).created - b.unit(c).created).as_int() > 0,
            };
            if swap {
                tiles.swap(i, i + 1);
            }
        }
    }
    tiles.truncate(selector.given.most);
}

/// 2B2EBE4: free tiles only, and of those the one of the point that the node `Deploy` shares, then the ones behind,
/// to the left, to the right and in front of it, as the owner faces.
pub(in crate::parts) fn around_deploy_point(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    tiles.retain(|&at| b.bottom(at).is_none());
    let selector = b.selector(s);
    let Some(id) = selector.owner.lock(b).filter(|&id| b.is_character(id)) else {
        return;
    };
    let shared = b.shared(id).extra.as_ref();
    let Some(&DeployPoint((x, y))) =
        shared.and_then(|own| (**b.extra_data.get(own)).read().downcast_ref())
    else {
        return;
    };
    let center = GridPosition::from_vector_position(x, y);
    // 2B2ED28
    if !b.on_map(center) {
        return;
    }
    let facing = usize::from(b.unit(id).direction);
    let around = [2, 3, 1, 0].map(|turn| {
        let (row, col) = crate::stage::map::FOUR[(facing + turn) % 4];
        GridPosition {
            row: center.row + row,
            col: center.col + col,
        }
    });
    let ranked = std::iter::once(center).chain(around);
    *tiles = ranked.filter(|at| tiles.contains(at)).collect();
    tiles.truncate(selector.given.most);
}

#[derive(Clone, Debug)]
struct EnemyBuff(String);

/// 2B30EB8–2B31118: GetEnemies, not a second TargetOptions query.
pub(in crate::parts) fn enemy_with_buff(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let key = &b.selector(s).own.get::<EnemyBuff>().0;
    tiles.retain(|&at| {
        b.enemies_on(at).iter().any(|&id| {
            b.instance_uid(id) != 0
                && b.enabled_buffs(id, key, crate::engine::By::Anyone)
                    .next()
                    .is_some()
        })
    });
}

#[derive(Clone, Debug)]
struct Equipment {
    count: String,
    mark: String,
}

/// TileSelector._DoFilter #32 (2B2FD8C); 2B2FF2C uses a fixed profession mask.
pub(in crate::parts) fn equipment(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let keys = b.selector(s).own.get::<Equipment>();
    if keys.count.is_empty() {
        return;
    }
    tiles.retain(|&at| {
        let tile = b.tile(at);
        let usable = if b.original_highland(at) {
            tile.buildable != 0
        } else {
            b.map().passable(at, crate::stage::map::MotionMode::Walk)
        };
        usable
            && tile.board.int(&keys.count).is_none_or(|n| n < 1)
            && b.bottom(at).is_none_or(|id| {
                b.profession(id) & !0x27f == 0
                    && b.enabled_buffs(id, &keys.mark, crate::engine::By::Anyone)
                        .next()
                        .is_none()
            })
    });
}

#[derive(Debug)]
struct CharacterFilter {
    all: bool,
    exclude_camouflaged: bool,
    keys: Vec<String>,
    random: bool,
    by_distance: bool,
}

/// _CheckCharacter 2B3BCA8.
fn checks_character(b: &BattleController, selector: &Selector, id: InstanceId) -> bool {
    let filter = selector.own.get::<Arc<CharacterFilter>>();
    filter.all
        || selector.options.as_ref().is_some_and(|o| o.verify(b, id))
            && !(filter.exclude_camouflaged && b.is_camouflaged(id))
}

// An enemy on the tile is not its Character.
fn character(b: &BattleController, selector: &Selector, at: GridPosition) -> Option<InstanceId> {
    b.bottom(at).filter(|&id| checks_character(b, selector, id))
}

/// 2B2F508/299600C: GetCharacter here bypasses the selector's character options.
pub(in crate::parts) fn unmarked_empty(
    b: &mut BattleController,
    _: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    tiles.retain(|&at| !b.tile_marked(at, 2) && b.bottom(at).is_none());
}

/// _DoFilter 2B2FD24.
pub(in crate::parts) fn without_character(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    tiles.retain(|&at| character(b, selector, at).is_none());
}

/// _DoFilter 2B2EAB8.
pub(in crate::parts) fn with_character(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    tiles.retain(|&at| character(b, selector, at).is_some());
}

/// _FilterByKalts2Skill3 2B334A0: the tiles whose Character is one of the owner's own tokens.
pub(in crate::parts) fn own_tokens(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let owner = selector.owner.lock(b).filter(|&id| b.is_character(id));
    let tokens: Vec<_> = owner.into_iter().flat_map(|id| b.tokens(id)).collect();
    tiles.retain(|&at| character(b, selector, at).is_some_and(|id| tokens.contains(&id)));
}

/// _ExcludeOwnerRootTile 2B3B7D8 as a filter of its own (2B2F2F8). It neither draws nor cuts.
pub(in crate::parts) fn without_own_root(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let owner = b.selector(s).owner.lock(b);
    let root = owner.and_then(|id| b.root_tile(id));
    tiles.retain(|&at| Some(at) != root);
}

/// _DoFilter 2B300F0: GetCharacter without the options, and all that is left shuffled once.
pub(in crate::parts) fn empty_at_random(
    b: &mut BattleController,
    _: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    if tiles.is_empty() {
        return;
    }
    tiles.retain(|&at| b.bottom(at).is_none());
    let count = tiles.len();
    b.random_imp().shuffle(tiles, count);
}

/// 2B30B48, 2B319E4: collect around the owner's rally points, preserving candidate order until shuffle.
pub(in crate::parts) fn around_rally(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let owner = selector.owner.lock(b);
    let points: Vec<_> = tiles
        .iter()
        .rev()
        .copied()
        .filter(|&at| {
            b.bottom(at).is_some_and(|id| {
                b.is_rally(id)
                    && checks_character(b, selector, id)
                    && owner.is_some()
                    && b.fetch_host(id) == owner
            })
        })
        .collect();
    tiles.retain(|&at| {
        let [x, y, z] = b.tile_point(at);
        points.iter().any(|&point| {
            let [u, v, w] = b.tile_point(point);
            let d2 = (x - u) * (x - u) + (y - v) * (y - v) + (z - w) * (z - w);
            // 2B31A28/2B3C5E4: compare the squared 3D distance itself with 1.5.
            point != at && d2 < 1.5 - crate::math::EPS
        })
    });
    let most = selector.given.most;
    let count = tiles.len();
    b.random_imp().shuffle(tiles, count);
    tiles.truncate(most);
}

/// _DoFilter 2B304C4 / 2B2F1C0, weights 2B3D9A0 / 2B3DD18.
pub(in crate::parts) fn crowd(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
    most: bool,
) {
    let selector = b.selector(s);
    let Some(owner) = selector.owner.lock(b) else {
        return;
    };
    let mut ranked = Vec::new();
    tiles.retain(|&at| {
        let Some(id) = character(b, selector, at) else {
            return false;
        };
        if b.is_camouflaged_to(b.unit(owner).side, id) {
            return false;
        }
        // 2B3CD20: neighbours use only _CheckCharacter, not the extra camouflage check.
        let center = b.grid(id);
        let mut count = 1;
        for (row, col) in crate::stage::map::EIGHT {
            let near = GridPosition {
                row: center.row + row,
                col: center.col + col,
            };
            if b.on_map(near) && character(b, selector, near).is_some() {
                count += 1;
            }
        }
        ranked.push((at, if most { -count } else { count }, -b.hatred(id)));
        true
    });
    if ranked.is_empty() {
        tiles.extend(b.root_tile(owner));
    } else {
        rank_tiles(b, tiles, ranked);
    }
    tiles.truncate(selector.given.most);
}

/// _DoFilter 2B2F794: rank the living characters, then swap the blocker's tile to the front.
pub(in crate::parts) fn blocker_then_hatred(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let mut ranked = Vec::new();
    tiles.retain(|&at| {
        let Some(id) = character(b, selector, at) else {
            return false;
        };
        if b.alive(id) {
            // 2B3D808: weight rejection does not remove the tile.
            ranked.push((at, 0, -b.hatred(id)));
        }
        true
    });
    rank_tiles(b, tiles, ranked);
    let blocker = selector
        .owner
        .lock(b)
        .filter(|&id| b.is_enemy(id))
        .and_then(|id| b.blocker(id))
        .filter(|&id| b.alive(id))
        .and_then(|id| b.root_tile(id));
    if let Some(i) = blocker.and_then(|tile| tiles.iter().position(|&t| t == tile)) {
        tiles.swap(0, i); // 2B35008, before the limit and any final shuffle.
    }
    tiles.truncate(selector.given.most);
}

/// _DoFilter 2B2FFE8/2B30060: only tile keys, even on occupied tiles.
pub(in crate::parts) fn matching_keys(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let filter = b.selector(s).own.get::<Arc<CharacterFilter>>();
    tiles.retain(|&at| filter.keys.iter().any(|k| k == &*b.tile(at).key));
    if filter.random {
        let count = tiles.len();
        b.random_imp().shuffle(tiles, count);
    }
}

/// 2B2FC7C, 2B31950, 2B327C0. Both branches shuffle before testing the preferred keys.
pub(in crate::parts) fn preferred(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    without_character(b, s, tiles);
    let count = tiles.len();
    b.random_imp().shuffle(tiles, count);
    let selector = b.selector(s);
    let filter = selector.own.get::<Arc<CharacterFilter>>();
    let most = selector.given.most.min(count);
    if filter.random {
        matching_keys(b, s, tiles);
        tiles.truncate(most);
    } else {
        let mut matched = 0;
        for key in &filter.keys {
            for i in 0..count {
                if matched == most {
                    break;
                }
                let at = tiles[i];
                if key == &*b.tile(at).key || b.bottom(at).is_some_and(|id| b.unit_key(id) == key) {
                    tiles.swap(matched, i);
                    matched += 1;
                }
            }
        }
        tiles.truncate(matched);
    }
}

fn admits(b: &BattleController, s: &Selector, id: InstanceId) -> bool {
    s.options.as_ref().is_some_and(|o| o.verify(b, id))
        && (!s.class.checks_tile_hit_range()
            || s.owner
                .lock(b)
                .is_some_and(|owner| b.in_tile_hit_range(id, b.grid(owner))))
}

fn has_enemy(b: &BattleController, s: &Selector, tile: GridPosition) -> bool {
    b.units_on(tile)
        .into_iter()
        .any(|id| b.is_enemy(id) && admits(b, s, id))
}

fn enemies_first(b: &BattleController, s: &Selector, tiles: &mut [GridPosition]) -> usize {
    let mut count = 0;
    for i in 0..tiles.len() {
        if has_enemy(b, s, tiles[i]) {
            tiles.swap(count, i);
            count += 1;
        }
    }
    count
}

pub(in crate::parts) fn random_enemy_first(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    // 2B301FC: shuffle the entire list once; empty tiles can fill remaining slots.
    let count = tiles.len();
    b.random_imp().shuffle(tiles, count);
    let selector = b.selector(s);
    enemies_first(b, selector, tiles);
    tiles.truncate(selector.given.most);
}

pub(in crate::parts) fn vacant(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    tiles.retain(|&t| b.bottom(t).is_none() && !has_enemy(b, selector, t));
}

/// 2B3C8E4 / 2B3F564: stable descending squared float distance to owner.
fn farthest_first(b: &BattleController, owner: InstanceId, tiles: &mut [GridPosition]) {
    let (ox, oy) = b.ability_position(owner);
    let dist = |at: GridPosition| {
        let (x, y) = at.center();
        let (dx, dy) = (x - ox, y - oy);
        dx * dx + dy * dy
    };
    const EPS: f32 = 1e-5;
    tiles.sort_by(|&a, &c| {
        let (da, dc) = (dist(a), dist(c));
        if da < dc - EPS {
            std::cmp::Ordering::Greater
        } else if dc < da - EPS {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

/// _DoFilter #19 NEAREST_TO_TRACETARGET 2B3084C: tiles as near to the trace target as the first of their group
/// follow by their distance to the owner.
pub(in crate::parts) fn nearest_to_trace_target(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut [GridPosition],
) {
    use crate::math::{EPS, Vec2};
    let owner = b.selector(s).owner.lock(b).filter(|&id| b.is_enemy(id));
    let Some(owner) = owner.filter(|_| !tiles.is_empty()) else {
        return;
    };
    let Some(target) = crate::parts::ability::trace::current(b, owner) else {
        return;
    };
    let (target, owner) = (b.ability_position(target), b.ability_position(owner));
    let to = |at: Vec2, tile: &GridPosition| {
        let (x, y) = tile.center();
        (x - at.0) * (x - at.0) + (y - at.1) * (y - at.1)
    };
    let by = |at| move |a: &GridPosition, c: &GridPosition| to(at, a).total_cmp(&to(at, c));
    // 2B3FC3C
    legacy_sort(tiles, by(target));
    let mut first = 0;
    for i in 1..tiles.len() {
        if (to(target, &tiles[first]) - to(target, &tiles[i])).abs() > EPS {
            // 2B3FCF0. Nothing sorts the last group (2B35938).
            legacy_sort(&mut tiles[first..i], by(owner));
            first = i;
        }
    }
}

/// TileSelector._DoFilter #28 (2B2EFF8 / 2B33A2C).
pub(in crate::parts) fn nearest_with_target(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let owner = selector.owner.lock(b).filter(|&id| b.is_character(id));
    let Some(owner) = owner.filter(|_| !tiles.is_empty()) else {
        tiles.clear();
        return;
    };
    if b.in_combat(owner) {
        // 2B33ACC: its own tile replaces the first one, wherever that one is.
        tiles[0] = b
            .root_tile(owner)
            .expect("a character in combat has a tile");
    } else {
        farthest_first(b, owner, tiles);
        // 2B3C6CC asks everybody on the tile, not only enemies. Without any the farthest stays.
        let holds = |&tile: &GridPosition| {
            let mut there = b.units_on(tile).into_iter();
            there.any(|id| admits(b, selector, id))
        };
        if let Some(at) = tiles.iter().rposition(holds) {
            tiles.swap(0, at);
        }
    }
    tiles.truncate(selector.given.most);
}

/// TileSelector._DoFilter #46 MCGRAF_SKILL_3 (2B31178 / 2B3418C–2B343EC).
pub(in crate::parts) fn mcgraf_skill_3(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let Some(owner) = selector.owner.lock(b).filter(|&id| b.is_character(id)) else {
        tiles.clear();
        return;
    };
    if tiles.is_empty() {
        return;
    }
    let (dr, dc) = match b.unit(owner).direction {
        0 => (1, 0),
        1 => (0, 1),
        2 => (-1, 0),
        3 => (0, -1),
        _ => (0, 0),
    };
    farthest_first(b, owner, tiles);
    let mut chosen = tiles[0];
    for &tile in tiles.iter().rev() {
        let next = GridPosition {
            row: tile.row + dr,
            col: tile.col + dc,
        };
        if (b.map().contains(next) && b.tile(next).highland) || has_enemy(b, selector, tile) {
            chosen = tile;
            break;
        }
    }
    tiles.clear();
    tiles.push(chosen);
}

#[derive(Clone, Copy, Debug)]
struct FixedDistance(usize);

/// 2B33C50–DC4 / 2B33DE0–F54, 2BFEF30: retain the origin, but not diagonals on the forward side.
pub(in crate::parts) fn forward(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    use crate::math::{DIRECTIONS, EPS, is_zero};
    let selector = b.selector(s);
    let Some(owner) = selector.owner.lock(b).filter(|&id| b.is_character(id)) else {
        return;
    };
    let Some(&(dx, dy)) = DIRECTIONS.get(usize::from(b.unit(owner).direction)) else {
        return;
    };
    let (x, y) = b.ability_position(owner);
    let offset = |tile: GridPosition| {
        let (u, v) = tile.center();
        (u - x, v - y)
    };
    tiles.retain(|&tile| {
        let (u, v) = offset(tile);
        is_zero((u, v)) || (dx * v - dy * u).abs() <= EPS && dx * u + dy * v > EPS
    });
    // 2B3FBA8: farthest first before the general shuffle.
    let distance = |tile| {
        let (u, v) = offset(tile);
        u * u + v * v
    };
    tiles.sort_by(|&a, &c| distance(c).total_cmp(&distance(a)));
    // 2B33F58–88: count from the near end, falling back to the farthest available.
    if let Some(fixed) = selector.own.find::<FixedDistance>() {
        tiles.drain(..tiles.len().saturating_sub(fixed.0 + 1));
    }
    tiles.truncate(selector.given.most);
}

/// 2B3160C/2B3452C: shrink before the general shuffle, but only with a facing character.
pub(in crate::parts) fn front_first(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    use crate::math::{DIRECTIONS, EPS};
    use crate::parts::node::r3_w3::fear::angle;
    let selector = b.selector(s);
    let Some(owner) = selector.owner.lock(b).filter(|&id| b.is_character(id)) else {
        return;
    };
    let Some(&face) = DIRECTIONS.get(usize::from(b.unit(owner).direction)) else {
        return;
    };
    let (x, y) = b.ability_position(owner);
    let rank = |tile: GridPosition| {
        let (u, v) = tile.center();
        let (dx, dy) = (u - x, v - y);
        (angle(face, (dx, dy)), dx * dx + dy * dy)
    };
    // 2B3C8CC/2B3F6B4: tolerant comparisons need not be transitive.
    for end in (1..tiles.len()).rev() {
        for i in 0..end {
            let (a, d) = rank(tiles[i]);
            let (other, dist) = rank(tiles[i + 1]);
            if a > other + EPS || (a >= other - EPS && d < dist - EPS) {
                tiles.swap(i, i + 1);
            }
        }
    }
    tiles.truncate(selector.given.most);
}

/// 2B318B4: shrink before the general shuffle in OnPostFilter, even when unsorted.
pub(in crate::parts) fn nearest_vacant(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let Some(owner) = selector.owner.lock(b).filter(|&id| b.is_character(id)) else {
        return;
    };
    without_character(b, s, tiles);
    let selector = b.selector(s);
    if selector.own.get::<Arc<CharacterFilter>>().by_distance {
        nearest_first(tiles, b.ability_position(owner));
    }
    tiles.truncate(selector.given.most);
}

/// How _DoFilter 2B34B94 asks for a place.
#[derive(Clone, Copy, Debug)]
struct OwnRespawn {
    ignore_type: bool,
    ignore_advanced: bool,
}

/// _DoFilter 2B34B94: where the owner could respawn as it faces now.
pub(in crate::parts) fn own_respawn(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let owner = selector.owner.lock(b).filter(|&id| b.is_character(id));
    let Some(id) = owner else {
        return tiles.clear();
    };
    let how = *selector.own.get::<OwnRespawn>();
    let direction = b.unit(id).direction;
    tiles.retain(|&at| {
        crate::parts::node::respawn::buildable(
            b,
            id,
            at,
            direction,
            how.ignore_type,
            how.ignore_advanced,
        )
    });
}

// 2B3E510/2B3F4D0: stable bubble sort; MathUtil.GT (99EA740) is not a total order.
fn nearest_first(tiles: &mut [GridPosition], (x, y): crate::math::Vec2) {
    let distance = |t: GridPosition| {
        let (u, v) = t.center();
        (u - x) * (u - x) + (v - y) * (v - y)
    };
    for end in (1..tiles.len()).rev() {
        let mut sorted = true;
        for i in 0..end {
            if distance(tiles[i]) > distance(tiles[i + 1]) + crate::math::EPS {
                tiles.swap(i, i + 1);
                sorted = false;
            }
        }
        if sorted {
            break;
        }
    }
}

/// 2B308E0 and 2B2F050 both discard occupied character tiles before testing entities.
pub(in crate::parts) fn around_owner(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    around(b, b.selector(s), tiles, false);
}
pub(in crate::parts) fn around_input(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    around(b, b.selector(s), tiles, true);
}
// FilterTileWithinSliceInplace 2B01268 puts weighted tiles first by swapping, not removing.
fn rank_tiles(
    b: &BattleController,
    tiles: &mut [GridPosition],
    mut ranked: Vec<(GridPosition, i32, Fp)>,
) {
    ranked.sort_by(|&(a, p, x), &(c, q, y)| {
        p.cmp(&q)
            .then_with(|| Weights::compare(x, y, Fp::EN3))
            .then_with(|| b.tile_uid(a).cmp(&b.tile_uid(c)))
    });
    for (i, (at, _, _)) in ranked.into_iter().enumerate() {
        let j = tiles.iter().position(|&t| t == at).unwrap();
        tiles.swap(i, j);
    }
}

fn around(b: &BattleController, s: &Selector, tiles: &mut Vec<GridPosition>, input: bool) {
    tiles.retain(|&at| b.bottom(at).is_none());
    let Some(owner) = s.owner.lock(b) else { return };
    let center = if input {
        let Some(a) = s
            .ability
            .as_ref()
            .map(|a| b.ability(a))
            .filter(|a| a.meta.standard)
        else {
            return;
        };
        let (x, y) = a.cast.point;
        GridPosition::from_vector_position(x, y)
    } else {
        b.grid(owner)
    };
    let include = input && tiles.contains(&center);
    let ranked = entities_first(b, s, tiles);
    let count = ranked.len();
    rank_tiles(b, tiles, ranked);
    if count < tiles.len().min(s.given.most) {
        let direction = usize::from(b.unit(owner).direction);
        // Jump tables 9ED5D28/30: forward, backward, left, right.
        let neighbours = [0, 2, 3, 1].map(|turn| {
            let (dr, dc) = crate::stage::map::FOUR[(direction + turn) % 4];
            let at = GridPosition {
                row: center.row + dr,
                col: center.col + dc,
            };
            (direction < 4 && tiles.contains(&at)).then_some(at)
        });
        tiles.truncate(count);
        for at in neighbours.into_iter().flatten() {
            if !tiles.contains(&at) {
                tiles.push(at);
            }
        }
    }
    // 2B36420: if the input survived, swap it to the front or put it back before shrinking.
    if include {
        if let Some(i) = tiles.iter().position(|&at| at == center) {
            tiles.swap(0, i);
        } else {
            tiles.insert(0, center);
        }
    }
    tiles.truncate(s.given.most);
}

/// The tiles `p..k` become those closest to the `found` targets. _GetNearestTile 2B3C208 passes over a tile with
/// a character; a nearest tile already chosen gives none.
fn nearest_free(
    b: &BattleController,
    found: Vec<InstanceId>,
    tiles: &mut [GridPosition],
    mut p: usize,
    k: usize,
) -> usize {
    for id in found {
        let [x, y, z] = b.root_position(id);
        let distance = |&tile: &GridPosition| {
            let [a, c, d] = b.tile_point(tile);
            (a - x) * (a - x) + (c - y) * (c - y) + (d - z) * (d - z)
        };
        if let Some((j, _)) = tiles
            .iter()
            .enumerate()
            .filter(|&(_, &tile)| b.bottom(tile).is_none())
            .min_by(|(_, a), (_, c)| distance(a).total_cmp(&distance(c)))
            .filter(|&(j, _)| j >= p)
        {
            tiles.swap(p, j);
            p += 1;
            if p == k {
                break;
            }
        }
    }
    p
}

/// Swaps the tiles with an admitted entity to the front. 2B3D3FC weighs every entity there, not just that one.
fn entities_first(
    b: &BattleController,
    s: &Selector,
    tiles: &mut [GridPosition],
) -> Vec<(GridPosition, i32, Fp)> {
    let mut ranked = Vec::new();
    for i in 0..tiles.len() {
        let at = tiles[i];
        let units = b.units_on(at);
        if units.iter().any(|&id| admits(b, s, id)) {
            let weight = units.into_iter().map(|id| -b.hatred(id)).max().unwrap();
            tiles.swap(i, ranked.len());
            ranked.push((at, 0, weight));
        }
    }
    ranked
}

/// _DoFilter #10, 2B2F5BC and 2B31E54: unlike #7 it keeps occupied tiles, ranks by every entity and never draws.
pub(in crate::parts) fn hatred_then_nearest(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    let selector = b.selector(s);
    let owner = selector.owner.lock(b);
    let k = tiles.len().min(selector.given.most);
    let ranked = entities_first(b, selector, tiles);
    let p = ranked.len();
    rank_tiles(b, tiles, ranked);
    if let Some(owner) = owner.filter(|_| p < k) {
        let found = b.search_range(s, b.ability_position(owner));
        let found = found.unwrap_or_default();
        if found.is_empty() {
            // 2B332D0: rootTile (slot 52) replaces the whole list, also what was ranked.
            tiles.clear();
            tiles.extend(b.root_tile(owner));
        } else {
            nearest_free(b, found, tiles, p, k);
        }
    }
    tiles.truncate(k);
}

/// 2B306B4–2B34E88. The nearest pass also runs with an empty first slice.
pub(in crate::parts) fn enemy_then_nearest(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &mut Vec<GridPosition>,
) {
    tiles.retain(|&t| b.bottom(t).is_none());
    let selector = b.selector(s);
    let Some(owner) = selector.owner.lock(b) else {
        tiles.clear();
        return;
    };
    let k = tiles.len().min(selector.given.most);
    let mut p = enemies_first(b, selector, tiles);
    // _CheckHatredEnemyOnTile (2B3CF14) weighs all valid enemies, not just the admitting one.
    let mut weighed: Vec<_> = tiles[..p]
        .iter()
        .filter_map(|&tile| {
            let weight = b
                .units_on(tile)
                .into_iter()
                .filter(|&id| b.is_enemy(id))
                .map(|id| -b.hatred(id))
                .max()?;
            Some((tile, weight))
        })
        .collect();
    weighed.sort_by_key(|row| row.1);
    p = weighed.len().min(k);
    for (i, (tile, _)) in weighed.into_iter().take(p).enumerate() {
        let at = tiles.iter().position(|t| *t == tile).unwrap();
        tiles.swap(i, at);
    }
    if p < k {
        let found = b.search_range(s, b.ability_position(owner));
        p = nearest_free(b, found.unwrap_or_default(), tiles, p, k);
    }
    for i in p..k {
        let j = b.random_imp().range_int(i as i32, tiles.len() as i32);
        tiles.swap(i, j as usize);
    }
    tiles.truncate(k);
}

/// TileSelector.Options, as far as a tile here has what they ask for.
#[derive(Debug)]
pub(in crate::parts) struct Options {
    mode: Option<i32>,
    allowed: Option<String>,
    excluded: Option<String>,
    extra: bool,
    cost: Option<(i32, i32)>,
    /// `buildableType` and `allowNoneBuildableType`, and the same of the passable mask.
    buildable: (i32, bool),
    passable: (i32, bool),
    /// `checkBuildableOrPassable`: one of the two is enough.
    either: bool,
    /// `advancedBuildableMask` and `advancedBuildableMaskExcept`, unless `allowAllAdvancedBuildableMask`.
    conditions: Option<(i32, bool)>,
    /// `heightType`, if `checkHeightType`: whether it is highland.
    height: Option<i32>,
    /// `tileTypesMask` and `exceptTileTypes`, if `checkTileTypes`.
    kinds: Option<(i32, bool)>,
}

/// TileTypesMask, cs 1111449.
const KINDS: &[(&str, i32)] = &[
    ("NONE", 0),
    ("DEFAULT", 1),
    ("HOLE", 2),
    ("END", 4),
    ("START", 8),
    ("FAKE_HIGHLAND", 16),
    ("RESPAWN_ABNORMAL", 32),
];
impl Options {
    pub(in crate::parts) fn read(f: &mut dyn Fields) -> Result<Self> {
        let buildable = (
            f.number("buildableType", super::options::BUILDABLE),
            f.truth("allowNoneBuildableType"),
        );
        let passable = (
            f.number("passableMask", super::options::MOTIONS),
            f.truth("allowNonePassableMask"),
        );
        let either = f.truth("checkBuildableOrPassable");
        let all = f.truth("allowAllAdvancedBuildableMask");
        let conditions = f.number("advancedBuildableMask", crate::parts::tile::ADVANCED);
        let except = f.truth("advancedBuildableMaskExcept");
        let asks_height = f.truth("checkHeightType");
        let height = f.number("heightType", &[("LOWLAND", 0), ("HIGHLAND", 1)]);
        let asks_kinds = f.truth("checkTileTypes");
        let kinds = f.number("tileTypesMask", KINDS);
        let except_kinds = f.truth("exceptTileTypes");
        let cost = if f.truth("checkTileMoveCost")? {
            Some((
                compare_type(f, "moveCostCompareType")?,
                f.whole("moveCostThreshold")?,
            ))
        } else {
            f.ignore(
                Unused::Native,
                &["moveCostCompareType", "moveCostThreshold"],
            );
            None
        };
        let extra = f.truth("checkExtraBuildableCheckers")?;
        if f.truth("checkTileHidden")? {
            return Err(f.reject("checkTileHidden", Levels("require a visible-tile selector")));
        }
        let mode = if f.truth("checkTileMode")? {
            Some(f.whole("modeIndex")?)
        } else {
            f.ignore(Unused::Native, &["modeIndex"]);
            None
        };
        let allowed = f
            .word("allowedTileBlackboardKey")?
            .filter(|k| !k.is_empty());
        let excluded = f
            .word("excludeTileBlackboardKey")?
            .filter(|k| !k.is_empty());
        let (conditions, except) = (conditions?, except?);
        let (height, kinds) = (height?, (kinds?, except_kinds?));
        Ok(Self {
            mode,
            allowed,
            excluded,
            cost,
            extra,
            buildable: (buildable.0?, buildable.1?),
            passable: (passable.0?, passable.1?),
            either: either?,
            conditions: (!all?).then_some((conditions, except)),
            height: asks_height?.then_some(height),
            kinds: asks_kinds?.then_some(kinds),
        })
    }

    pub(in crate::parts) fn accepts(&self, b: &BattleController, at: GridPosition) -> bool {
        let tile = b.tile(at);
        self.mode
            .is_none_or(|v| b.tile_mode(at) == Some(v as usize))
            && self.allowed.as_ref().is_none_or(|k| tile.board.has(k))
            && self.excluded.as_ref().is_none_or(|k| !tile.board.has(k))
            && self.verify(tile)
            && (!self.extra || b.extra_buildable(at, None))
    }
    /// Verify 2B2D1E4.
    pub(in crate::parts) fn verify(&self, tile: &Tile) -> bool {
        let shares = |own: i32, mask: i32| mask & own == mask || mask & own > 0;
        let admits = |own: i32, (mask, none): (i32, bool)| none && own == 0 || shares(own, mask);
        let (buildable, passable) = (
            admits(tile.buildable, self.buildable),
            admits(tile.passable.into(), self.passable),
        );
        let place = match self.either {
            true => buildable || passable,
            false => buildable && passable,
        };
        let condition = |(mask, except): (i32, bool)| shares(tile.conditions, mask) != except;
        let kind = |(mask, except): (i32, bool)| (mask & tile.kinds > 0) != except;
        let cost = if tile.key.as_ref() == "tile_hole" {
            1_000_000
        } else {
            1
        };
        place
            && self
                .cost
                .is_none_or(|(op, value)| compare(Fp::from(cost), op, Fp::from(value)))
            && self.conditions.is_none_or(condition)
            && self
                .height
                .is_none_or(|height| height == i32::from(tile.highland))
            && self.kinds.is_none_or(kind)
    }
}

/// TileSelector.
#[derive(Debug)]
struct Tiles {
    queue: Option<necromancer::Config>,
    stones: Option<stone::Config>,
    cover: Option<(i32, f32)>,
    options: Options,
    /// `_maxNum`, if `_limitTargetNum`, or 256.
    most: i32,
    filter: &'static TileFilter,
    targets: Arc<OptionsData>,
    check_hit: bool,
    characters: Option<Arc<CharacterFilter>>,
    equipment: Option<Equipment>,
    enemy_buff: Option<EnemyBuff>,
    fixed: Option<FixedDistance>,
    respawn: Option<OwnRespawn>,
    /// 2B3B498 branches past the removal loop when `_ignoreBlackList` is false.
    blacklist: bool,
    excludes_own: bool,
    excludes_own_last: bool,
    nearest_first: bool,
    /// `_alwaysRandomInTheEnd`.
    shuffles: bool,
    ignores_hit_range: bool,
}

pub(crate) fn compare_type(f: &mut (impl Fields + ?Sized), name: &'static str) -> Result<i32> {
    f.member(
        name,
        &[("LT", 0), ("LE", 1), ("GT", 2), ("GE", 3), ("EQUALS", 4)],
        Scope("require a comparison"),
    )
}
pub(crate) fn compare(x: Fp, op: i32, y: Fp) -> bool {
    match op {
        0 => x.below(y),
        1 => !x.above(y),
        2 => x.above(y),
        3 => !x.below(y),
        _ => x.near(y),
    }
}
pub(in crate::parts) fn coverage(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let distance = f.real("_distToOwner")?;
    let op = compare_type(f, "_distToOwnerCompareType")?;
    Ok(Arc::new(read_tiles(f, Some((op, distance)), None)?))
}
#[derive(Debug)]
struct Root;

pub(in crate::parts) fn root(_: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Root))
}
impl SelectorClass for Root {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: 1,
            options: None,
            ratios: (None, None),
        }
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    // 2EFB438: the point supplied by the projectile, not its owner's tile.
    fn tiles(
        &self,
        b: &mut BattleController,
        _: &SelectorRef,
        at: crate::math::Vec2,
    ) -> Vec<GridPosition> {
        let tile = GridPosition::from_vector_position(at.0, at.1);
        b.on_map(tile).then_some(tile).into_iter().collect()
    }
    fn contains(&self, _: &BattleController, _: &Selector, _: crate::math::Vec2, _: bool) -> bool {
        true
    }
    fn contains_target(
        &self,
        _: &BattleController,
        _: &Selector,
        _: crate::engine::InstanceId,
    ) -> bool {
        true
    }
}

pub(in crate::parts) fn tiles(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(read_tiles(f, None, None)?))
}
fn read_tiles(
    f: &mut dyn Fields,
    cover: Option<(i32, f32)>,
    queue: Option<necromancer::Config>,
) -> Result<Tiles> {
    let mut options = None;
    f.below("_options", &mut |f| {
        options = Some(Options::read(f)?);
        Ok(())
    })?;
    let (limited, most) = (f.truth("_limitTargetNum"), f.whole("_maxNum"));
    // 2B2C9F0 overrides _DoFilter and ignores its filter argument.
    let filter = if queue.is_some() {
        f.ignore(Unused::Native, &["_filterType"]);
        Ok(tile_filters(0).expect("ALL"))
    } else {
        f.whole("_filterType").and_then(|number| {
            tile_filters(number).ok_or_else(|| f.reject("_filterType", Abilities("not registered")))
        })
    };
    let blacklist = f.truth("_ignoreBlackList");
    let excludes_own = f.truth("_excludeOwnerRootTile");
    let shuffles = f.truth("_alwaysRandomInTheEnd");
    let ignores_hit_range = f.truth("_ignoreHitRange");
    let always_sort = f.truth("_alwaysSort")?;
    // _DoFilter 2B2F2F8 is _ExcludeOwnerRootTile once more, after the filter.
    let more = f.numbers("_extraFilterTypeList")?;
    if more.iter().any(|&kind| kind != 34) {
        let rule = Scope("require only EXCLUDE_OWNER_ROOT_TILE (34): the other kinds come with P6");
        return Err(f.reject("_extraFilterTypeList", rule));
    }
    let most = most?;
    let filter = filter?;
    let (keys, random, all) = if matches!(filter.number, 8 | 42) {
        let all = if filter.number == 8 {
            f.truth("_excludeAllCharacter")?
        } else {
            f.ignore(Unused::Native, &["_excludeAllCharacter"]);
            false
        };
        (
            f.words("_tileOrTokenIdListPreferred")?,
            f.truth("_randomBeforeShrink")?,
            all,
        )
    } else {
        f.ignore(
            Unused::Native,
            &[
                "_tileOrTokenIdListPreferred",
                "_excludeAllCharacter",
                "_randomBeforeShrink",
            ],
        );
        (Vec::new(), false, filter.number == 27)
    };
    let by_distance = match filter.number {
        8 if !random => {
            if f.whole("_tileSortType")? != 0 {
                return Err(f.reject("_tileSortType", Scope("require unsorted tile preferences")));
            }
            false
        }
        _ if always_sort || filter.number == 27 => match f.whole("_tileSortType")? {
            0 => false,
            2 => true,
            _ => return Err(f.reject("_tileSortType", Scope("require 0 or stable nearest first"))),
        },
        _ => {
            f.ignore(Unused::Native, &["_tileSortType"]);
            false
        }
    };
    let exclude_camouflaged = if matches!(filter.number, 1 | 2 | 8 | 9 | 14 | 15 | 26 | 43) {
        f.truth("_excludeCamouflagCharacter")?
    } else {
        f.ignore(Unused::Native, &["_excludeCamouflagCharacter"]);
        false
    };
    let characters =
        matches!(filter.number, 1 | 2 | 8 | 9 | 14 | 15 | 26 | 27 | 42 | 43).then(|| {
            Arc::new(CharacterFilter {
                all,
                keys,
                random,
                by_distance,
                exclude_camouflaged,
            })
        });
    let fixed = if filter.number == 18 {
        let distance = f.whole("_fixedDistance")?;
        if !(0..i32::MAX).contains(&distance) {
            return Err(f.reject(
                "_fixedDistance",
                Scope("require a nonnegative distance plus one within Int32"),
            ));
        }
        Some(FixedDistance(distance as usize))
    } else {
        f.ignore(Unused::Native, &["_fixedDistance"]);
        None
    };
    let equipment = if filter.number == 32 {
        Some(Equipment {
            count: f.word("_blackboardKey")?.unwrap_or_default(),
            mark: f.word("_chrBuffKey")?.unwrap_or_default(),
        })
    } else {
        f.ignore(Unused::Native, &["_blackboardKey", "_chrBuffKey"]);
        None
    };
    let enemy_buff = if filter.number == 33 {
        Some(EnemyBuff(f.word("_enemyBuffKey")?.unwrap_or_default()))
    } else {
        f.ignore(Unused::Native, &["_enemyBuffKey"]);
        None
    };
    f.ignore(
        Unused::Native,
        &[
            "_distValue",
            "_distCompareType",
            "_enemyKeys",
            "_filterBlackboardKey",
            "_blackboardKeys",
        ],
    );
    let respawn = if filter.number == 47 {
        let mut ignore_type = false;
        f.below("_ownerRespawnSelfBuildCheckParams", &mut |f| {
            ignore_type = f.truth("ignoreBuildableType")?;
            Ok(())
        })?;
        Some(OwnRespawn {
            ignore_type,
            ignore_advanced: f.truth("_ownerRespawnSelfIgnoreAdvancedBuildableMask")?,
        })
    } else {
        f.ignore(
            Unused::Native,
            &[
                "_ownerRespawnSelfBuildCheckParams",
                "_ownerRespawnSelfIgnoreAdvancedBuildableMask",
            ],
        );
        None
    };
    // 2B154BC: Reset binds the unit query even when the tile filter needs no units.
    if f.truth("_needProfessionMask")? {
        return Err(f.reject(
            "_needProfessionMask",
            Scope("require a selector with no external profession mask"),
        ));
    }
    let check = f.truth("_checkUnitType")?;
    let targets = Arc::new(OptionsData {
        side: f.mask("_targetSide", SIDES)? as u8,
        any_side: false,
        motion: motion(f, "_targetMotion")?,
        category: f.mask("_targetCategory", CATEGORIES)?,
        advanced: true,
        excluded_buffs: vec![],
        unit_types: check.then_some(f.mask("_unitTypeMask", UNIT_TYPES)?),
        ignore_target_free: false,
        only_some: false,
        spared: crate::entity::Spared::NONE,
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: 0,
    });
    Ok(Tiles {
        queue,
        stones: None,
        targets,
        check_hit: f.truth("_checkTileHitRange")?,
        cover,
        options: options.expect("it has been read"),
        most: if limited? { most } else { MOST },
        filter,
        characters,
        equipment,
        enemy_buff,
        fixed,
        respawn,
        blacklist: blacklist?,
        excludes_own: excludes_own?,
        excludes_own_last: !more.is_empty(),
        nearest_first: always_sort && by_distance,
        shuffles: shuffles? && !always_sort,
        ignores_hit_range: ignores_hit_range?,
    })
}

#[derive(Debug)]
struct TargetRelated {
    base: Tiles,
    tiles: bool,
    validate: bool,
    projection: Projection,
}

#[derive(Debug)]
enum Projection {
    Root { outside: bool, duplicates: bool },
    Bobb,
}

pub(in crate::parts) fn target_root(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let projection = Projection::Root {
        outside: f.truth("_allowOutRangeTile")?,
        duplicates: f.truth("_allowDuplicatedRootTile")?,
    };
    related(f, projection)
}

pub(in crate::parts) fn bobb(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    related(f, Projection::Bobb)
}

fn related(f: &mut dyn Fields, projection: Projection) -> Result<Arc<dyn SelectorClass>> {
    let mut base = read_tiles(f, None, None)?;
    // 2B3A344 shrinks inside _DoFilter, before OnPostFilter can shuffle.
    base.shuffles = false;
    Ok(Arc::new(TargetRelated {
        base,
        tiles: f.truth("_selectorIsTile")?,
        validate: f.truth("_useValidate")?,
        projection,
    }))
}
impl SelectorClass for TargetRelated {
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.read_board(board)
    }
    fn set_data(&self, state: &mut crate::entity::States, board: &Blackboard) -> Given {
        self.base.set_data(state, board)
    }
    fn reset_parent(&self) -> (bool, bool) {
        (true, false)
    }
    fn bound(&self, b: &mut BattleController, s: &SelectorRef) {
        self.base.bound(b, s);
    }
    fn checks_tile_hit_range(&self) -> bool {
        self.base.check_hit
    }
    fn finds_units(&self) -> bool {
        self.base.finds_units()
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        self.base.post_filter(b, s, found);
    }
    fn validates_tile(&self, b: &BattleController, s: &Selector, at: GridPosition) -> bool {
        self.base.validates_tile(b, s, at)
    }
    fn post_filter_tiles(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        found: &mut Vec<GridPosition>,
    ) {
        self.base.post_filter_tiles(b, s, found);
    }
    /// 2B39F2C, 2B3A448: only the child searches at the supplied point.
    fn tiles(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: crate::math::Vec2,
    ) -> Vec<GridPosition> {
        let child = b.selector(s).children[0].clone();
        let targets = |b: &mut BattleController| {
            let input = b
                .selector(s)
                .ability
                .as_ref()
                .and_then(|a| b.input_target(a));
            b.find_targets_at(&child, at, input).unwrap_or_default()
        };
        let mut found = if self.tiles {
            b.find_tiles_at(&child, at)
        } else if let Projection::Root {
            outside,
            duplicates,
        } = self.projection
        {
            let targets = targets(b);
            let Some(center) = b.selector_position(s) else {
                return Vec::new();
            };
            let candidates = b.find_tiles_in_range(b.selector(s).range.as_ref().unwrap(), center);
            let mut roots: Vec<_> = targets
                .into_iter()
                .filter(|&id| b.instance_uid(id) != 0)
                .filter_map(|id| b.root_tile(id))
                .filter(|t| outside || candidates.contains(t))
                .collect();
            if !duplicates {
                // 673073C: fill a duplicate from the tail, then advance past the replacement.
                let mut i = 0;
                while i < roots.len() {
                    let mut j = i + 1;
                    while j < roots.len() {
                        if roots[i] == roots[j] {
                            roots.swap_remove(j);
                        }
                        j += 1;
                    }
                    i += 1;
                }
            }
            roots
        } else {
            // BobbTileSelector._GetRelatedTile 2B26420 projects only the first target.
            let first = targets(b).first().copied();
            let owner = b.selector_owner(b.selector(s)).and_then(|r| r.id);
            let Some((id, owner)) = first.zip(owner) else {
                return Vec::new();
            };
            let mut tile = b.grid(owner);
            match b.unit(owner).direction {
                0 | 2 => tile.row = b.grid(id).row,
                1 | 3 => tile.col = b.grid(id).col,
                _ => return Vec::new(),
            }
            vec![tile]
        };
        if self.validate {
            found.retain(|&tile| self.validates_tile(b, b.selector(s), tile));
        }
        self.post_filter_tiles(b, s, &mut found);
        found
    }
}

// SetData (2B39D8C/2B39C7C) retains the current limit; Reset (2B2C834) starts from _maxNum.
#[derive(Clone)]
struct TileLimit {
    current: usize,
    reset: usize,
}

impl SelectorClass for Tiles {
    fn checks_tile_hit_range(&self) -> bool {
        self.check_hit
    }
    fn finds_units(&self) -> bool {
        true
    }
    // 2B3B3A0: SelectorTrigger uses the entity overload, not the tile filter or its limit.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        if let Some(owner) = b.selector_owner(b.selector(s)) {
            b.rank(found, crate::parts::sorts(4).unwrap(), &owner, 128);
        } else {
            found.clear();
        }
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        let most = board.int("max_cnt").unwrap_or(self.most);
        Given {
            most: most.max(0) as usize,
            options: Some(self.targets.clone()),
            ratios: (
                self.cover
                    .map(|(_, d)| Fp::from_float(board.number("dist").unwrap_or(d))),
                None,
            ),
        }
    }
    fn set_data(&self, state: &mut crate::entity::States, board: &Blackboard) -> Given {
        let mut given = self.read_board(board);
        if let Some(own) = &self.stones {
            own.set_data(state, board);
        }
        if let Some(limit) = state.find_mut::<TileLimit>() {
            limit.reset = given.most;
            if board.int("max_cnt").is_none() {
                given.most = limit.current;
            }
            limit.current = given.most;
        } else if given.most != self.most.max(0) as usize {
            state.add(TileLimit {
                current: given.most,
                reset: given.most,
            });
        }
        given
    }
    fn bound(&self, b: &mut BattleController, s: &SelectorRef) {
        // 2EBC190 / 2B2C834: Reset reads the ability even after SetData read a projectile payload.
        let ability = b.selector(s).ability.as_ref();
        let reset = ability.map(|a| self.read_board(b.board(Some(&b.ability(a).board))).most);
        let selector = b.selector_mut(s);
        if let Some(limit) = selector.own.find_mut::<TileLimit>() {
            limit.current = reset.unwrap_or(limit.reset);
            selector.given.most = limit.current;
        } else if let Some(most) = reset.filter(|&n| n != selector.given.most) {
            selector.given.most = most;
            selector.own.add(TileLimit {
                current: most,
                reset: most,
            });
        }
        if let Some(config) = &self.queue {
            config.reset(&mut selector.own);
        }
        if let Some(fixed) = self
            .fixed
            .filter(|_| selector.own.find::<FixedDistance>().is_none())
        {
            selector.own.add(fixed);
        }
        if let Some(how) = self
            .respawn
            .filter(|_| selector.own.find::<OwnRespawn>().is_none())
        {
            selector.own.add(how);
        }
        if let Some(key) = &self.enemy_buff {
            if selector.own.find::<EnemyBuff>().is_none() {
                selector.own.add(key.clone());
            }
        }
        if let Some(keys) = &self.equipment {
            if selector.own.find::<Equipment>().is_none() {
                selector.own.add(keys.clone());
            }
        }
        if let Some(filter) = &self.characters {
            let state = &mut b.selector_mut(s).own;
            if state.find::<Arc<CharacterFilter>>().is_none() {
                state.add(filter.clone());
            }
        }
        if self.cover.is_none() || b.selector(s).listening {
            return;
        }
        let Some(id) = b.selector(s).owner.lock(b) else {
            return;
        };
        b.selector_mut(s).listening = true;
        let me = s.clone();
        let dirty: Listener = Arc::new(move |b, _| b.selector_mut(&me).coverage = None);
        let events = [
            BattleEvent::UnitBorn,
            BattleEvent::UnitFinish,
            BattleEvent::RangeChanged,
        ];
        for event in events {
            b.events.listen(event, false, &dirty);
        }
        let me = s.clone();
        let finish: Listener = Arc::new(move |b, _| {
            for event in events {
                b.events.forget(event, &dirty);
            }
            b.selector_mut(&me).listening = false;
            b.selector_mut(&me).coverage = None;
        });
        b.unit_mut(id)
            .events
            .listen(UnitEvent::Finish, true, &finish);
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    fn tiles(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: crate::math::Vec2,
    ) -> Vec<GridPosition> {
        let center = match &self.stones {
            Some(own) => own.center(b, s, at),
            None => Some(at),
        };
        let range = b.selector(s).range.clone().zip(center);
        let Some((range, center)) = range else {
            return Vec::new();
        };
        let mut found = b.find_tiles_in_range(&range, center);
        found.retain(|&tile| self.validates_tile(b, b.selector(s), tile));
        self.post_filter_tiles(b, s, &mut found);
        found
    }
    /// ValidateTile 2B3BA80, which asks what limits the hits on its own unit whether that lets it choose the tile.
    fn validates_tile(&self, battle: &BattleController, own: &Selector, at: GridPosition) -> bool {
        let owner = own.owner.lock(battle);
        let near = |owner| self.ignores_hit_range || battle.chooses_tile(owner, at);
        owner.is_none_or(near) && self.options.accepts(battle, at)
    }
    /// OnPostFilter 2B3B3A4. It shuffles only if there are too many.
    fn post_filter_tiles(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<GridPosition>,
    ) {
        if self.blacklist {
            found.retain(|&at| !BLACKLIST.contains(&&*battle.tile(at).key));
        }
        let selector = battle.selector(own);
        let (most, owner) = (selector.given.most, selector.owner.lock(battle));
        if let Some(owner) = owner.filter(|_| self.excludes_own) {
            let own = battle.root_tile(owner);
            found.retain(|&at| Some(at) != own);
        }
        if let Some((op, _)) = self.cover {
            if let Some((id, dist)) = owner
                .zip(battle.selector(own).given.ratios.0)
                .filter(|(_, d)| d.above(Fp::from(0)))
            {
                let (x, y) = battle.ability_position(id);
                found.retain(|tile| {
                    let (u, v) = tile.center();
                    compare(
                        Fp::from_float(((x - u) * (x - u) + (y - v) * (y - v)).sqrt()),
                        op,
                        dist,
                    )
                });
            }
            if battle.selector(own).coverage.is_none() {
                let mut covered = Vec::new();
                for id in battle.aura_units() {
                    if !battle.is_enemy(id)
                        && battle.alive(id)
                        && battle.profession(id) & (127 | 512) != 0
                    {
                        covered.extend_from_slice(&battle.attack_range_tiles(id, false));
                    }
                }
                battle.selector_mut(own).coverage = Some(covered);
            }
            let covered = battle
                .selector(own)
                .coverage
                .as_ref()
                .expect("generated cover");
            let count = |tile: &GridPosition| covered.iter().filter(|v| *v == tile).count();
            if let Some(min) = found.iter().map(count).min() {
                found.retain(|t| count(t) == min);
            }
        } else if let Some(config) = &self.queue {
            config.filter(self, battle, own, found);
        } else {
            (self.filter.shorten)(battle, own, found);
            if let Some(stones) = &self.stones {
                stones.filter(battle, own, found);
            }
        }
        if let Some(owner) = owner.filter(|_| self.excludes_own_last) {
            let own = battle.root_tile(owner);
            found.retain(|&at| Some(at) != own);
        }
        // 2B3B630/65C: sort before checking the cap; alwaysSort disables the final shuffle.
        if let Some(owner) = owner.filter(|_| self.nearest_first) {
            nearest_first(found, battle.ability_position(owner));
        }
        if found.len() > most {
            if self.shuffles {
                let count = found.len();
                battle.random_imp().shuffle(found, count);
            }
            found.truncate(most);
        }
    }
}
