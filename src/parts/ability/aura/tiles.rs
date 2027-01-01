//! Auras whose colliders lie on tiles that are found in the battle.
use super::*;
use crate::engine::{RangeOptions, Shape};
use crate::parts::projectile::extra;
use crate::stage::GridPosition;

/// CharacterSharedTileAuraAbility: it lies on the lines that the card of its character found, and on the area of
/// the extra projectile of that card.
#[derive(Debug)]
pub(crate) struct Shared {
    pub aura: Aura,
    /// Whether an attachment shows its effect (307AB28) on the tiles, in an order drawn at random.
    pub shows: bool,
}
#[derive(Clone)]
struct Shows(bool);

/// RefreshExtraArea 3079608, of an ability of this class: the boxes of the area follow those of the lines.
pub(crate) fn refresh(b: &mut BattleController, a: &AbilityRef, owner: InstanceId) {
    let Some(&Shows(shows)) = b.ability(a).own.find::<Shows>() else {
        return;
    };
    let range = b.ability(a).collider.clone().expect("an aura has a range");
    b.destroy_pending(&range, true);
    let Some(data) = extra::Tiles::of(b, owner).filter(|_| b.ability(a).attached) else {
        return;
    };
    let data = extra::Tiles::get(b, &data);
    let (area, boxes) = (data.area.clone(), data.boxes.clone());
    let shows = shows && data.center.is_some();
    // It lies on the root of its owner, wherever that is by now.
    let at = b.root_position(owner);
    let own = &mut b.range_mut(&range).shapes;
    own.extend(boxes.iter().map(|shape| match *shape {
        Shape::Box { center, size } => Shape::Box {
            center: (center.0 - at[0], center.1 - at[1]),
            size,
        },
        Shape::Circle { center, radius } => Shape::Circle {
            center: (center.0 - at[0], center.1 - at[1]),
            radius,
        },
    }));
    if shows {
        walk(b, area);
    }
}

/// _RefreshExtraTileEffects 3079D00: each next tile lies beside the last one that still has any beside it.
fn walk(b: &mut BattleController, mut left: Vec<GridPosition>) {
    let mut stack: Vec<GridPosition> = Vec::new();
    while !left.is_empty() {
        let beside = stack.last().map(|top| {
            let near = |at: &GridPosition| (at.row - top.row).abs() + (at.col - top.col).abs() == 1;
            let indices = (0..left.len()).filter(|&i| near(&left[i]));
            indices.collect::<Vec<_>>()
        });
        let next = match beside {
            None => b.random_trivial().range_int(0, left.len() as i32) as usize,
            Some(beside) if beside.is_empty() => {
                stack.pop();
                continue;
            }
            Some(beside) => beside[b.random_trivial().range_int(0, beside.len() as i32) as usize],
        };
        stack.push(left.swap_remove(next));
    }
}

/// The runs of `line` from (column, row) with their (width, height), of which those beside each other with the same
/// ends are one (_SetTilesCollider 2A7FCDC).
fn runs(line: &[GridPosition], rows: bool) -> Vec<[(i32, i32); 2]> {
    let swap = |(a, b)| if rows { (a, b) } else { (b, a) };
    // (along, across, length, thickness)
    let mut runs: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut last = None;
    for tile in line {
        let (along, across) = swap((tile.col, tile.row));
        match runs
            .last_mut()
            .filter(|_| last == Some((along - 1, across)))
        {
            Some(run) => run.2 += 1,
            None => runs.push((along, across, 1, 1)),
        }
        last = Some((along, across));
    }
    let mut order: Vec<_> = (0..runs.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(runs[i].1));
    for i in order {
        let (along, across, length, thickness) = runs[i];
        let next = |run: &(i32, i32, i32, i32)| *run == (along, across - 1, length, run.3);
        if let Some(next) = runs.iter().position(next) {
            runs[next].3 += thickness;
            runs[i].3 = 0;
        }
    }
    let kept = runs.into_iter().filter(|run| run.3 > 0);
    kept.map(|(along, across, length, thickness)| {
        [swap((along, across)), swap((length, thickness))]
    })
    .collect()
}

/// The boxes of the rows, then those of the columns that reach any tile outside the rows (2A80994, 2A7F098).
fn boxes([rows, cols]: &[Vec<GridPosition>; 2]) -> Vec<[(i32, i32); 2]> {
    let covered = |&[(x, y), (width, height)]: &[(i32, i32); 2]| {
        (x..x + width)
            .all(|col| (y..y + height).all(|row| rows.contains(&GridPosition { row, col })))
    };
    let mut found = runs(rows, true);
    found.extend(runs(cols, false).into_iter().filter(|own| !covered(own)));
    found
}

impl AbilityClass for Shared {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.aura)
    }
    fn init_state(&self, state: &mut States) {
        self.aura.init_state(state);
        state.add(Shows(self.shows));
    }
    /// 307957C.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        self.aura.attach(b, a, owner, dummy);
        refresh(b, a, owner);
    }
    /// 3079AB0.
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        b.destroy_pending(&range, true);
        self.aura.detached(b, a);
    }
    /// 3078864: the boxes are there before the base collects what it switches. They lie relative to the root tile
    /// (307925C).
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        let tiles = b
            .is_character(owner)
            .then(|| b.shared(owner).extra.as_ref());
        let tiles = tiles.flatten().and_then(|key| {
            let data = b.extra_data.get(key).as_ref();
            Some(boxes(&data.read().downcast_ref::<extra::Tiles>()?.lines))
        });
        let (x, y) = b.root_tile(owner).map_or((0., 0.), GridPosition::center);
        let shapes: Vec<_> = tiles
            .unwrap_or_default()
            .into_iter()
            .map(|[(col, row), (width, height)]| {
                let middle = |from: i32, size: i32| from as f32 + (size - 1) as f32 * 0.5;
                Shape::Box {
                    center: (middle(col, width) - x, middle(row, height) - y),
                    size: (width as f32, height as f32),
                }
            })
            .collect();
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        let own = b.range_mut(&range);
        own.loaded = Some(shapes.len().to_string().into());
        own.origin = Some(shapes.clone());
        own.shapes = shapes;
        self.aura.set_data(b, a, owner, data);
    }
}

/// FoamSpreadAuraAbility: its range spreads anew before each attachment.
#[derive(Debug)]
pub(crate) struct Foam(pub Aura, pub bool);

impl AbilityClass for Foam {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    // 307C544, 307C628: recheck the live root tile, not the spread footprint.
    fn aura_tile_eligible(&self, b: &BattleController, a: &AbilityRef, target: InstanceId) -> bool {
        !self.1
            || b.root_tile(target).is_some_and(|at| {
                Some(at) == b.root_tile(b.ability_owner(a)) || b.tile(at).buildable != 0
            })
    }
    /// 307B984: UpdateRangeByOptions, then it takes the colliders that are there now.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        let options = RangeOptions {
            id: None,
            radius: -1.,
        };
        let board = b.targeting(a).board.clone();
        b.reset_range(&range, &options, &board);
        b.aura_colliders(owner, &range, false, true);
        self.0.attach(b, a, owner, dummy);
    }
}
