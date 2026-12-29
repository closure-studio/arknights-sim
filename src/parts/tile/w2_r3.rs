use crate::engine::{Blackboard, edited_neighbours};
use crate::read::{Field, Log};
use crate::stage::{GridPosition, prefab::shipped::LEVEL_INPUTS};
use std::{path::Path, sync::Arc};

#[test]
fn yinyang_roads_and_walls_start_with_the_level_color() {
    use crate::stage::{GameData, Stage};
    let data = GameData::open(Path::new("data")).unwrap();
    let mut map = Stage::load(&data, "act16d5_02", &LEVEL_INPUTS).unwrap().map;
    for (row, col) in [(4, 3), (2, 3), (3, 7), (1, 1), (1, 2)] {
        let at = GridPosition { row, col };
        let tile = map.tile(at);
        assert_eq!(
            &*tile.key,
            if col == 3 {
                "tile_yinyang_road"
            } else {
                "tile_yinyang_wall"
            }
        );
        assert_eq!(tile.board.int("dynamic"), Some(1));
        let terrain = tile.terrain.as_ref().unwrap();
        let mode = tile.class.initial_mode(tile, terrain.mode);
        assert_eq!(mode, 1, "{at:?}");
        assert!(
            terrain.groups[mode + 1]
                .iter()
                .any(|d| d.key == "buff_yang")
        );
    }
    let missing = map.tile_mut(GridPosition { row: 2, col: 1 });
    missing.board.remove("dynamic");
    assert_eq!(missing.class.initial_mode(missing, 1), 0);
}

#[test]
fn w2_r3_toxic_road_initial_mode_comes_from_14_04_not_the_prefab() {
    let file = Path::new("data/levels/obt/main/level_main_14-04.json");
    let board = Log::load(|log| {
        let level = log.json(file)?;
        let tile = level["mapData"]["tiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["tileKey"] == "tile_toxicroad" && t["blackboard"][0]["key"] == "dynamic")
            .unwrap();
        Blackboard::read(&Field::root(log, file, &tile["blackboard"]))
    })
    .unwrap();
    let def = LEVEL_INPUTS
        .tile(&Log::default(), "tile_toxicroad")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    let grants = def.grants.as_ref().unwrap();
    let at = GridPosition { row: 3, col: 5 };
    let (mut b, _, _) = edited_neighbours(|r| {
        let t = r.stage.map.tile_mut(at);
        t.class = def.class.clone();
        t.board = board;
        t.terrain = Some(Arc::new(crate::stage::effects::Terrain {
            side: grants.side,
            options: grants.options.clone(),
            clear: grants.clear,
            enemy_switch: grants.enemy_switch,
            mode: grants.mode,
            groups: vec![vec![]; grants.groups.len()],
        }));
    });
    assert_eq!(b.tile_mode(at), Some(1));
    assert!(!b.switch_tile(at, 1));
    assert!(b.switch_tile(at, 0));
    b.tile_mut(at).board = Blackboard::default();
    assert_eq!(def.class.initial_mode(b.tile(at), 1), 0);
}
