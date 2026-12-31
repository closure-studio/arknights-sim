//! Auras whose colliders lie on tiles that are found in the battle.
use super::*;
use crate::engine::{RangeOptions, Shape};
use crate::parts::projectile::extra;
use crate::stage::GridPosition;

/// CharacterSharedTileAuraAbility: it lies on the lines that the card of its character found.
#[derive(Debug)]
pub(crate) struct Shared(pub Aura);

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
        Some(&self.0)
    }
    /// 3078864: the boxes are there before the base collects what it switches. They lie relative to the root tile
    /// (307925C). Those of RefreshExtraArea (3079608) come only from a Thorn2ExtraProjectile, which does not load.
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
        self.0.set_data(b, a, owner, data);
    }
}

/// FoamSpreadAuraAbility: its range spreads anew before each attachment.
#[derive(Debug)]
pub(crate) struct Foam(pub Aura);

impl AbilityClass for Foam {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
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
