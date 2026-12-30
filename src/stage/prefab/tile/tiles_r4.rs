use super::*;
use crate::engine::{Blackboard, BlackboardValue::Number, Buff, edited_neighbours};
use crate::stage::{
    GameData, GridPosition as Grid,
    effects::Effects,
    map::MotionMode,
    prefab::shipped::{LEVEL_INPUTS, Shipped},
};
use serde_json::json;

fn sample(key: &str, changes: &[(&str, Value)]) -> Judged<Definition> {
    Shipped::sample(&format!("tile/{key}"), changes, |_, _, h| read(key, h))
}

#[test]
fn extra_options_are_part_of_the_restore_point_and_trench_profile() {
    let (b, id, _) = edited_neighbours(|_| {});
    let at = b.grid(id);
    let prepare = |key, changes: &[(&str, Value)]| {
        Shipped::sample(&format!("tile/{key}"), changes, |_, _, h| {
            let base = h
                .components
                .values()
                .find(|c| matches!(c.kind, Kind::Tile { .. }))
                .unwrap();
            let Kind::Tile { class, .. } = base.kind else {
                unreachable!()
            };
            let mut tile = b.tile(at).clone();
            Faults::read(|f| {
                grants(f, base)?;
                class(&mut Raw(f, &base.data))?.preprocess(&mut tile);
                Ok(tile)
            })
        })
    };
    let sea = prepare("tile_deepsea", &[]).unwrap();
    assert_eq!((sea.conditions, sea.move_cost(0)), (2, 1));
    let trench = prepare("tile_trench", &[]).unwrap();
    assert_eq!(
        (trench.conditions, trench.move_cost(0), trench.move_cost(1)),
        (1, 1000, 1)
    );
    let plain = prepare("tile_trench", &[("_pathCostCategory", json!(0))]).unwrap();
    assert_eq!(plain.move_cost(1), 1000);
    assert!(prepare("tile_trench", &[("_pathCostCategory", json!(2))]).is_err());
}

#[test]
fn stairs_add_the_height_offset_only_once() {
    let at = Grid { row: 3, col: 5 };
    for (edits, offset) in [
        (vec![], 0.2),
        (vec![("_heightOffset", json!("00000000"))], 0.),
    ] {
        let def = sample("tile_stairs", &edits).unwrap();
        let (b, _, _) = edited_neighbours(|run| {
            run.stage.map.tile_mut(at).behaviours = def.behaviours;
        });
        assert_eq!(b.tile(at).height, offset);
        assert_eq!(b.tile_point(at)[2], -offset);
    }
}

#[test]
fn woodrd_only_drops_matching_motion_and_only_initialization_sets_options() {
    let g = Grid { row: 0, col: 0 };
    let key = "tile_woodrd";
    let def = sample(key, &[]).unwrap();
    let data = GameData::open(Path::new("data")).unwrap();
    let terrain = Log::load(|log| {
        Effects::default().terrain(
            &data,
            &LEVEL_INPUTS,
            crate::parts::node::User {
                log,
                file: Path::new("prefab_data/tile/tile_woodrd.json"),
                path: key,
            },
            def.grants.as_ref().unwrap(),
            &Blackboard::default(),
        )
    })
    .unwrap();
    let (mut b, _, _) = edited_neighbours(|run| {
        let tile = run.stage.map.tile_mut(g);
        tile.class = def.class;
        tile.terrain = Some(terrain);
        tile.board.put("dynamic", Number(0.));
    });
    assert_eq!((b.tile(g).conditions, b.tile(g).cost), (32, 1000));
    let id = b.enemies().find(|(id, _)| b.alive(*id)).unwrap().0;
    b.set_position(id, g.center());
    let mut closed = b.clone();
    assert!(closed.switch_tile(g, 8));
    assert_eq!(closed.tile(g).conditions, 32);
    closed.update_current_tile(id, true);
    assert!(closed.alive(id));
    assert!(!closed.trigger_tile(g));
    assert!(closed.switch_tile(g, 0));
    assert!(closed.trigger_tile(g));
    assert!(!closed.alive(id));
    let mut walker = b.clone();
    walker.update_current_tile(id, true);
    assert!(!walker.alive(id));
    b.set_motion(id, MotionMode::Fly);
    b.update_current_tile(id, true);
    assert!(b.alive(id));
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: "lpeopl_fly_a[mark]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap();
    b.update_current_tile(id, true);
    assert!(!b.alive(id));
}
