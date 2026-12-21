mod common;

use arknights_sim::stage::{GridPosition, RouteMap, RouteNode, Stage};
use common::{ID, MIRROR, PREFABS};

fn pos(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}

#[test]
fn route_two_preserves_fifo_ties_and_in_place_smoothing() {
    let stage = Stage::load(&MIRROR, ID, &PREFABS).unwrap();
    for (at, next, distance) in [
        (pos(2, 8), Some(pos(2, 7)), 11),
        (pos(2, 7), Some(pos(3, 5)), 10),
        (pos(2, 6), Some(pos(3, 5)), 9),
        (pos(2, 5), Some(pos(3, 5)), 8),
        (pos(3, 7), Some(pos(3, 3)), 9),
        (pos(3, 4), Some(pos(3, 3)), 6),
        (pos(3, 3), Some(pos(2, 3)), 5),
        (pos(2, 3), Some(pos(2, 1)), 4),
        (pos(2, 1), Some(pos(3, 1)), 2),
        (pos(3, 1), Some(pos(3, 0)), 1),
        (pos(3, 0), None, 0),
        (pos(3, 2), None, -1),
        (pos(0, 0), None, -1),
    ] {
        assert_eq!(
            stage.route_node(2, RouteMap::Target, at),
            Some(RouteNode { next, distance }),
            "{at:?}"
        );
    }
    assert_eq!(
        stage.route_node(2, RouteMap::Checkpoint(0), pos(2, 3)),
        Some(RouteNode {
            next: Some(pos(3, 3)),
            distance: 1
        })
    );
}

#[test]
fn placeholder_routes_have_no_maps() {
    let stage = Stage::load(&MIRROR, ID, &PREFABS).unwrap();
    for route in [0, 1, 8] {
        for map in maps() {
            for row in 0..6 {
                for col in 0..9 {
                    assert_eq!(
                        stage.route_node(route, map, pos(row, col)),
                        None,
                        "{route} {map:?} ({row},{col})"
                    );
                }
            }
        }
    }
}

// The reference stages reach route 29 and checkpoint 7; null routes and WAIT slots leave gaps.
const ROUTES: usize = 30;
fn maps() -> impl Iterator<Item = RouteMap> {
    std::iter::once(RouteMap::Target).chain((0..8).map(RouteMap::Checkpoint))
}

/// Counts present maps; a present map has a node in every cell.
fn count(stage: &Stage, width: i32, height: i32) -> usize {
    let mut blocks = 0;
    for route in 0..ROUTES {
        for map in maps() {
            // Even an impassable cell has a node; None means the entire map is absent.
            if stage.route_node(route, map, pos(0, 0)).is_none() {
                continue;
            }
            blocks += 1;
            for row in 0..height {
                for col in 0..width {
                    if stage.route_node(route, map, pos(row, col)).is_none() {
                        panic!("{} {route} {map:?} ({row},{col})", stage.stage_id());
                    }
                }
            }
        }
    }
    blocks
}

#[test]
fn route_maps_cover_every_cell_of_the_reference_stages() {
    let mut total = 0;
    // (stage, width, height, present maps)
    for (id, w, h, maps) in [
        ("main_00-01", 9, 6, 36),
        ("main_00-02", 10, 6, 30),
        ("main_00-04", 10, 7, 49),
        ("main_00-05", 10, 7, 33),
        ("main_04-02", 10, 7, 148),
        ("wk_melee_1", 9, 4, 22),
        ("main_01-01", 9, 7, 19),
        ("main_00-09", 8, 7, 66),
        ("main_00-10", 13, 9, 81),
        ("wk_armor_1", 8, 7, 45),
        ("main_01-09", 10, 8, 111),
        ("main_02-01", 11, 7, 101),
        ("main_06-01", 11, 7, 51),
        ("wk_armor_2", 9, 8, 58),
    ] {
        let stage = Stage::load(&MIRROR, id, &PREFABS).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(count(&stage, w, h), maps, "{id}");
        total += maps;
    }
    assert_eq!(total, 850);
}
