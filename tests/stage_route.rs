use arknights_sim::stage::{GameData, GridPosition, PrefabTable, RouteMap, RouteNode, Stage};
use std::fmt::Write;
use std::path::Path;
use std::sync::LazyLock;

static DATA: LazyLock<GameData> = LazyLock::new(|| {
    GameData::open(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))).unwrap()
});
static TABLE: LazyLock<PrefabTable> = LazyLock::new(|| {
    PrefabTable::parse(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/evidence/stage/prefab_table.txt"
    )))
    .unwrap()
});

fn pos(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}

#[test]
fn route_two_preserves_fifo_ties_and_in_place_smoothing() {
    let stage = Stage::load(&DATA, "main_00-01", &TABLE).unwrap();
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
    let stage = Stage::load(&DATA, "main_00-01", &TABLE).unwrap();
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

// Local E0 route maps reach route 29 and checkpoint 7; null routes and WAIT slots leave gaps.
const ROUTES: usize = 30;
fn maps() -> impl Iterator<Item = RouteMap> {
    std::iter::once(RouteMap::Target).chain((0..8).map(RouteMap::Checkpoint))
}

fn render(stage: &Stage, width: i32, height: i32) -> (String, usize, usize) {
    let mut text = String::new();
    let mut blocks = 0;
    let mut nodes = 0;
    for route in 0..ROUTES {
        for map in maps() {
            // Even an impassable cell has a node; None means the entire map is absent.
            if stage.route_node(route, map, pos(0, 0)).is_none() {
                continue;
            }
            blocks += 1;
            match map {
                RouteMap::Target => writeln!(text, "map {route} target"),
                RouteMap::Checkpoint(i) => writeln!(text, "map {route} checkpoint {i}"),
            }
            .unwrap();
            for row in 0..height {
                for col in 0..width {
                    let node = stage
                        .route_node(route, map, pos(row, col))
                        .unwrap_or_else(|| {
                            panic!("{} {route} {map:?} ({row},{col})", stage.stage_id())
                        });
                    match node.next {
                        Some(p) => write!(text, "{},{}", p.row, p.col).unwrap(),
                        None => text.push('-'),
                    }
                    writeln!(text, " {}", node.distance).unwrap();
                    nodes += 1;
                }
            }
        }
    }
    (text, blocks, nodes)
}

#[test]
fn native_route_text_matches_all_fourteen_recordings() {
    let mut total = (0, 0);
    for (id, w, h, maps, count, pin) in [
        ("main_00-01", 9, 6, 36, 1944, 0x56b0e99aeb370931),
        ("main_00-02", 10, 6, 30, 1800, 0x0586b944e2f0e66b),
        ("main_00-04", 10, 7, 49, 3430, 0x2b87de2401b0dcea),
        ("main_00-05", 10, 7, 33, 2310, 0x8751b7bff637ad96),
        ("main_04-02", 10, 7, 148, 10360, 0x434a3c8e21ee77eb),
        ("wk_melee_1", 9, 4, 22, 792, 0x4e813d5735206fc2),
        ("main_01-01", 9, 7, 19, 1197, 0x32cca995876afe5b),
        ("main_00-09", 8, 7, 66, 3696, 0xa0076f3e21eb642e),
        ("main_00-10", 13, 9, 81, 9477, 0x9e330f5610dbafcc),
        ("wk_armor_1", 8, 7, 45, 2520, 0x92558a546a60ca22),
        // Addendum:369; local E0 digests and route inventory (width, height, maps).
        ("main_01-09", 10, 8, 111, 8880, 0x7bd1e69a85d5911d),
        ("main_02-01", 11, 7, 101, 7777, 0x3e66c4c42177d6a6),
        ("main_06-01", 11, 7, 51, 3927, 0x117229af7664e19b),
        ("wk_armor_2", 9, 8, 58, 4176, 0xdc9a5f6596127efb),
    ] {
        let stage = Stage::load(&DATA, id, &TABLE).unwrap_or_else(|e| panic!("{id}: {e}"));
        let (text, blocks, nodes) = render(&stage, w, h);
        assert_eq!((blocks, nodes), (maps, count), "{id}");
        let hash = text.bytes().fold(0xcbf29ce484222325_u64, |state, b| {
            (state ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        assert_eq!(hash, pin, "{id}: {hash:016x} != {pin:016x}");
        total.0 += blocks;
        total.1 += nodes;
    }
    assert_eq!(total, (850, 62286));
}
