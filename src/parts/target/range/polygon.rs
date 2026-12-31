use super::*;
use crate::engine::RangeRef;
use crate::stage::prefab::colliders::Collider;

/// Thorn2PolygonRange: the outline around the tiles that a projectile gives it (InitPolygonCollidersIfNot 2AB4274).
/// `origin` keeps the box around it in map coordinates (m_boxCenter), which stays until there is another outline.
#[derive(Debug)]
struct Polygon {
    /// `_polygonColliderOffset`.
    offset: f32,
    own: Vec<Shape>,
}
/// MAX_POLYGON_POINT_COUNT 2AB5B60.
const CORNERS: usize = 5;
/// The axis of the comparison 2AB5C38 (9ED5998).
const AXIS: Vec2 = (-0.001, -1.);

pub(in crate::parts) fn polygon(f: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    use crate::read::{Rule, Unused};
    // get_extendable 2AB3920 is false, UpdateExtend 2AB3CCC does nothing, and nobody reads the width.
    f.ignore(Unused::Native, &["_extendable", "_polygonLineColliderWide"]);
    if !matches!(own.shapes[..], [Shape::Box { .. }]) {
        return Err(f.reject("Collider2D", Rule::Scope("require one box collider")));
    }
    Ok(Arc::new(Polygon {
        offset: f.real("_polygonColliderOffset")?,
        own: own.shapes,
    }))
}

/// Gives the tiles to `range` if it is of this class, for something on the tile `at`.
pub(in crate::parts) fn enclose(
    b: &mut BattleController,
    range: &RangeRef,
    tiles: &[GridPosition],
    at: GridPosition,
) {
    if tiles.is_empty() {
        return;
    }
    let old = std::mem::replace(&mut b.range_mut(range).grids, tiles.into());
    if !b.add_range_pattern(range, at, "") {
        b.range_mut(range).grids = old;
    }
}

fn less((x, y): Vec2, from: Vec2) -> Vec2 {
    (x - from.0, y - from.1)
}
fn length((x, y): Vec2) -> f32 {
    (x * x + y * y).sqrt()
}
/// Vector2.SignedAngle from the axis (2AB5CE8).
fn angle(d: Vec2) -> f32 {
    let size = ((d.0 * d.0 + d.1 * d.1) * (AXIS.0 * AXIS.0 + AXIS.1 * AXIS.1)).sqrt();
    let angle = if size < 1e-15 {
        0.
    } else {
        let cos = ((d.0 * AXIS.0 + d.1 * AXIS.1) / size).clamp(-1., 1.);
        f64::from(cos).acos() as f32 * 57.29578
    };
    let turn = d.0 * AXIS.1 - d.1 * AXIS.0;
    if turn >= 0. { angle } else { -angle }
}
/// _DoCalculateHull 2AB44F8. The tiles have whole coordinates, so its tolerance never matters.
fn hull(mut points: Vec<Vec2>) -> Vec<Vec2> {
    let mut first = 0;
    for (i, &(x, y)) in points.iter().enumerate() {
        let from = points[first];
        if x < from.0 || x == from.0 && y >= from.1 {
            first = i;
        }
    }
    let start = points.remove(first);
    crate::sort::legacy_sort(&mut points, |&l, &r| {
        let apart = (angle(less(r, start)) - angle(less(l, start))) * 1000.;
        (apart as i32).cmp(&0)
    });
    points.insert(0, start);
    if points.len() < 3 {
        return points;
    }
    let mut stack = points[..3].to_vec();
    for &point in &points[3..] {
        while let [.., a, b] = stack[..] {
            let (ab, ac) = (less(b, a), less(point, a));
            if stack.len() < 3 || ab.0 * ac.1 - ab.1 * ac.0 > 0. {
                break;
            }
            stack.pop();
        }
        stack.push(point);
    }
    stack
}
/// It pushed outwards edge by edge (_OptimizeLineCollider 2AB4C04), of a line with its middle left out.
fn outline(tiles: &[GridPosition], offset: f32) -> Vec<Vec2> {
    let tiles = &tiles[..tiles.len().min(CORNERS)];
    if tiles.is_empty() {
        return Vec::new();
    }
    let mut points = hull(tiles.iter().map(|tile| tile.center()).collect());
    if let [a, b, c] = points[..] {
        let [ab, bc, ac] = [less(a, b), less(b, c), less(a, c)].map(length);
        let equal = |l: f32, r: f32| (l - r).abs() <= EPS;
        if equal(ab + bc, ac) {
            points.remove(1);
        } else if equal(ac + bc, ab) {
            points.remove(2);
        } else if equal(ac + ab, bc) {
            points.remove(0);
        }
    }
    if points.len() < 2 {
        return points;
    }
    let next = points.iter().cycle().skip(1);
    let edges = points.iter().zip(next).flat_map(|(&from, &to)| {
        let (x, y) = less(to, from);
        let size = length((x, y));
        let (x, y) = if size > EPS {
            (y / size * offset, -x / size * offset)
        } else {
            (0., 0.)
        };
        [from, to].map(|at| (at.0 + x, at.1 + y))
    });
    edges.collect()
}

/// Each point of an outline with the next one.
fn edges(points: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> {
    let next = points.iter().cycle().skip(1);
    points.iter().copied().zip(next.copied())
}
/// PolygonPoint 2AB2B68.
fn holds(points: &[Vec2], (x, y): Vec2) -> bool {
    let crossed = edges(points).filter(|&(a, b)| {
        (a.1 >= y && b.1 < y || a.1 < y && b.1 >= y)
            && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1)
    });
    crossed.count() % 2 != 0
}
/// CirclePoint 2AB3068.
fn within(at: Vec2, center: Vec2, radius: f32) -> bool {
    Fp::from_float(length(less(at, center))) <= Fp::from_float(radius)
}
/// CircleLine 2AB29C0. LinePoint 2AB314C only asks for the bounds: the slope in it is always zero.
fn crosses_circle((a, b): (Vec2, Vec2), center: Vec2, radius: f32) -> bool {
    if within(a, center, radius) || within(b, center, radius) {
        return true;
    }
    let along = less(b, a);
    let size = length(along);
    let to = less(center, a);
    let part = (along.0 * to.0 + along.1 * to.1) / (size * size);
    let (x, y) = (a.0 + along.0 * part, a.1 + along.1 * part);
    a.0.min(b.0) <= x
        && x <= a.0.max(b.0)
        && a.1.min(b.1) <= y
        && y <= a.1.max(b.1)
        && crate::math::within((x, y), center, radius)
}
/// LineLine 2AB2FE8.
fn crosses((a, b): (Vec2, Vec2), (c, d): (Vec2, Vec2)) -> bool {
    let (own, other, from) = (less(b, a), less(d, c), less(a, c));
    let area = own.0 * other.1 - own.1 * other.0;
    if area == 0. {
        return false;
    }
    let on = |part: f32| (0. ..=1.).contains(&(part / area));
    on(own.0 * from.1 - own.1 * from.0) && on(from.1 * other.0 - from.0 * other.1)
}
/// PolygonRectangle 2AB2D80.
fn meets_box(points: &[Vec2], (x, y): Vec2, size: Vec2) -> bool {
    let (left, right) = (x - size.0 * 0.5, x + size.0 * 0.5);
    let (bottom, top) = (y - size.1 * 0.5, y + size.1 * 0.5);
    let inside = |&(x, y): &Vec2| x >= left && x <= right && y <= top && y >= bottom;
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
    points.iter().all(inside)
        || edges(points)
            .any(|edge| edges(&corners).any(|side| crosses(edge, side)) || holds(points, edge.0))
}
fn meets(b: &BattleController, id: InstanceId, points: &[Vec2]) -> bool {
    // m_hitColliers 2BD04EC: those of its root, with their offsets as they are.
    let tree = &b.unit(id).combat.tree;
    let [x, y, _] = b.root_position(id);
    let root = tree
        .nodes
        .first()
        .into_iter()
        .flat_map(|node| &node.colliders);
    root.filter(|own| own.1 != Collider::Capsule)
        .filter_map(|own| Some(tree.shapes.get(&own.0)?.1[0]))
        .any(|shape| match shape {
            Shape::Circle { center, radius } => {
                let at = (x + center.0, y + center.1);
                edges(points).any(|edge| crosses_circle(edge, at, radius)) || holds(points, at)
            }
            Shape::Box { center, size } => meets_box(points, (x + center.0, y + center.1), size),
        })
}

impl RangeClass for Polygon {
    /// 2AB3D5C leaves its box where it is.
    fn init(&self, range: &mut Range, _: &RangeOptions, _: &RangeTable) {
        range.origin.get_or_insert_with(|| {
            range.shapes.clone_from(&self.own);
            let nothing = (0., 0.);
            vec![Shape::Box {
                center: nothing,
                size: nothing,
            }]
        });
    }
    fn use_origin(&self) -> bool {
        false
    }
    /// _GetBoxColliderData 2AB522C, _SetBoxCollider 2AB56F8.
    fn add_pattern(
        &self,
        b: &mut BattleController,
        r: &RangeRef,
        at: GridPosition,
        _: &str,
    ) -> bool {
        let points = outline(&b.grid_range(r).grids, self.offset);
        let own = b.range_mut(r);
        if points.len() >= 3 {
            let bounds = |of: fn(&Vec2) -> f32| {
                let own = points.iter().map(|point| Fp::from_float(of(point)));
                let first = Fp::from_float(of(&points[0]));
                own.fold((first, first), |(low, high), own| {
                    (low.min(own), high.max(own))
                })
            };
            let (x, y) = (bounds(|p| p.0), bounds(|p| p.1));
            let middle = |(low, high): (Fp, Fp)| ((low + high) / Fp::from(2)).as_float();
            own.origin = Some(vec![Shape::Box {
                center: (middle(x), middle(y)),
                size: ((x.1 - x.0).as_float(), (y.1 - y.0).as_float()),
            }]);
        }
        let boxes = own.origin.iter().flatten().map(|shape| match *shape {
            Shape::Box { center, size } => Shape::Box {
                center: less(center, at.center()),
                size,
            },
            circle => circle,
        });
        own.shapes = boxes.collect();
        let options = RangeOptions {
            id: None,
            radius: -1.,
        };
        b.update_range_options(r, &options);
        true
    }
    /// 2AB3E58: of those in the box, whoever meets the outline.
    fn find_targets(
        &self,
        b: &mut BattleController,
        range: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let mut found = b.overlap(range, at, ask);
        let points = outline(&range.grids, self.offset);
        found.retain(|&id| meets(b, id, &points));
        Some(found)
    }
    /// 2AB3A84.
    fn holds(&self, _: &BattleController, _: &Range, _: Vec2, _: Vec2) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiles(at: &[(i32, i32)]) -> Vec<GridPosition> {
        at.iter()
            .map(|&(col, row)| GridPosition { row, col })
            .collect()
    }

    #[test]
    fn thorn2_outline_goes_around_the_tiles_and_leaves_out_those_inside() {
        // The one with the smallest column comes first, then the others against the clock.
        let square = [(2., 4.), (2., 2.), (4., 2.), (4., 4.)];
        assert_eq!(
            hull(
                tiles(&[(4, 4), (2, 2), (4, 2), (2, 4)])
                    .iter()
                    .map(|t| t.center())
                    .collect()
            ),
            square
        );
        let points = outline(&tiles(&[(4, 4), (2, 2), (3, 3), (4, 2), (2, 4)]), 0.5);
        let pushed = [
            (1.5, 4.),
            (1.5, 2.),
            (2., 1.5),
            (4., 1.5),
            (4.5, 2.),
            (4.5, 4.),
            (4., 4.5),
            (2., 4.5),
        ];
        assert_eq!(points, pushed);
        // The sixth does not count (2AB43C0).
        let six = tiles(&[(4, 4), (2, 2), (3, 3), (4, 2), (2, 4), (9, 9)]);
        assert_eq!(outline(&six, 0.5), pushed);
        // Three on a line leave the two ends, two alone are such a line too.
        let line = [(1., 3.5), (5., 3.5), (5., 2.5), (1., 2.5)];
        for found in [&[(1, 3), (3, 3), (5, 3)][..], &[(5, 3), (1, 3)]] {
            let mut points = outline(&tiles(found), 0.5);
            points.sort_by(|l, r| l.partial_cmp(r).unwrap());
            let mut line = line;
            line.sort_by(|l, r| l.partial_cmp(r).unwrap());
            assert_eq!(points, line);
        }
    }

    #[test]
    fn thorn2_outline_meets_circles_and_boxes_as_they_lie() {
        let square = [
            (1.5, 4.),
            (1.5, 2.),
            (2., 1.5),
            (4., 1.5),
            (4.5, 2.),
            (4.5, 4.),
            (4., 4.5),
            (2., 4.5),
        ];
        let circle = |at: Vec2| {
            edges(&square).any(|edge| crosses_circle(edge, at, 0.25)) || holds(&square, at)
        };
        assert!(circle((3., 3.)));
        // Beside the edge at 4.5, and beside the corner that is cut from (4.5, 4) to (4, 4.5).
        assert!(circle((4.7, 3.)));
        assert!(!circle((4.8, 3.)));
        assert!(circle((4.4, 4.4)));
        assert!(!circle((4.5, 4.5)));
        // One around all of it, one that an edge goes through, one inside.
        assert!(meets_box(&square, (3., 3.), (9., 9.)));
        assert!(meets_box(&square, (4.5, 3.), (1., 1.)));
        assert!(meets_box(&square, (3., 3.), (1., 1.)));
        // 2AB2EB0 asks for a corner of the outline, and (1.5, 4) counts as inside: so does each box beside it.
        assert!(meets_box(&square, (7., 3.), (1., 1.)));
        // A single point has no inside.
        assert!(meets_box(&[(3., 3.)], (3.2, 3.), (1., 1.)));
        assert!(!meets_box(&[(3., 3.)], (7., 3.), (1., 1.)));
    }
}
