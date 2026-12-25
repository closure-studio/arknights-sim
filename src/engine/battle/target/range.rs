//! The ranges of a battle (chapter 20 of P5_BATTLE_FRAMEWORK.md): who and which tiles are within one.
use super::super::BattleController;
use super::TargetOptions;
use crate::engine::InstanceId;
use crate::math::{Vec2, within};
use crate::stage::GridPosition;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A collider around the point of a query, as it lies for a unit that faces up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shape {
    Box { center: Vec2, size: Vec2 },
    Circle { center: Vec2, radius: f32 },
}

impl Shape {
    /// Whether it overlaps a circle of this `radius` around `at`.
    pub(crate) fn touches(&self, at: Vec2, radius: f32) -> bool {
        match *self {
            Self::Circle {
                center,
                radius: own,
            } => within(center, at, own + radius),
            Self::Box { center, size } => {
                // Box2D polygon skin expands each box by twice linearSlop.
                let r = radius + 0.01;
                let a = ((center.0 - at.0).abs() - size.0 / 2.).max(0.);
                let b = ((center.1 - at.1).abs() - size.1 / 2.).max(0.);
                a * a + b * b <= r * r
            }
        }
    }
}

/// `(x, y)` as one that faces `direction` sees it, which lies up of a unit that faces up.
pub(crate) fn turned_up((x, y): Vec2, direction: u8) -> Vec2 {
    match direction {
        0 => (x, y),
        1 => (-y, x),
        2 => (-x, -y),
        3 => (y, -x),
        _ => unreachable!(),
    }
}

/// A row of range_table.json, as it lies for a unit that faces up.
#[derive(Clone, Debug, Default)]
pub(crate) struct RangeRow {
    pub tiles: Vec<GridPosition>,
    /// ConstructBoundingBoxes 44392F0 of the tiles.
    pub boxes: Arc<[Shape]>,
}

impl RangeRow {
    pub fn new(mut tiles: Vec<GridPosition>) -> Self {
        tiles.sort_by_key(|tile| (tile.row, tile.col));
        let has = |row, col| tiles.contains(&GridPosition { row, col });
        let mut left = tiles.clone();
        let mut boxes = Vec::new();
        // _TryFindBoundingBox 4439984: each tile that no box has yet grows to the right and then up, over
        // those of others too.
        for &GridPosition { row, col } in &tiles {
            if !left.contains(&GridPosition { row, col }) {
                continue;
            }
            let right = (col..).take_while(|&col| has(row, col)).last();
            let right = right.expect("it has the first");
            let full = |&row: &i32| (col..=right).all(|col| has(row, col));
            let top = (row..).take_while(full).last();
            let top = top.expect("it has the first");
            left.retain(|t| !((row..=top).contains(&t.row) && (col..=right).contains(&t.col)));
            let middle = |from: i32, to: i32| (from + to) as f32 / 2.;
            boxes.push(Shape::Box {
                center: (middle(col, right), middle(row, top)),
                size: ((right - col + 1) as f32, (top - row + 1) as f32),
            });
        }
        Self {
            tiles,
            boxes: boxes.into(),
        }
    }
}

/// range_table.json, by `rangeId`.
pub(crate) type RangeTable = BTreeMap<String, RangeRow>;

impl BattleController {
    /// LitePhysicsUtil.FindTargetsInBox_DISPOSE 2AAB6E4: whose tile is one of those of the range `id` around
    /// `at`, by side and then in the order of their tables. It asks neither whether they are alive nor for a
    /// limit, and an unknown range has no one. A giant boss (2AABCE0) comes with T12.
    pub(crate) fn find_on_tiles(
        &self,
        id: &str,
        at: GridPosition,
        direction: u8,
        options: &TargetOptions,
    ) -> Vec<InstanceId> {
        let run = &self.game().expect("units exist only in a game").run;
        let Some(range) = run.ranges.get(id) else {
            return Vec::new();
        };
        let within = |&id: &InstanceId| {
            let to = self.root_tile(id);
            let to = ((to.col - at.col) as f32, (to.row - at.row) as f32);
            let (col, row) = turned_up(to, direction);
            let (row, col) = (row as i32, col as i32);
            range.tiles.contains(&GridPosition { row, col }) && options.verify(self, id)
        };
        let units = options.sides().flat_map(|side| self.tables().of_side(side));
        units.copied().filter(within).collect()
    }
}

#[test]
fn the_tiles_of_a_range_make_boxes_that_can_overlap() {
    let tile = |(col, row)| GridPosition { row, col };
    let boxes = |tiles: &[(i32, i32)]| {
        let row = RangeRow::new(tiles.iter().copied().map(tile).collect());
        row.boxes.to_vec()
    };
    let rect = |center, size| Shape::Box { center, size };
    // A column, and a cross: the bar first grows from its left end, the rest of the column from its foot.
    assert_eq!(boxes(&[(0, 0), (0, 1), (0, 2)]), [rect((0., 1.), (1., 3.))]);
    let cross = [(0, 0), (-1, 1), (0, 1), (1, 1), (0, 2)];
    let own = [rect((0., 1.), (1., 3.)), rect((0., 1.), (3., 1.))];
    assert_eq!(boxes(&cross), own);
}
