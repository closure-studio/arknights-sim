use crate::engine::{BattleController, BlackboardValue, Buff, Fp, action::BUFF, scheduler::MAIN};
use crate::stage::prefab::shipped::scheduler_nodes;
use crate::stage::{GameData, PrefabData, Run};
use std::path::Path;

#[test]
fn direction_prefers_horizontal_ties_then_the_first_open_neighbour() {
    use super::{GridPosition as G, MotionMode::Fly, next_tile};
    let mut map = crate::stage::map::TileMap::open(3, 3);
    let at = G { row: 1, col: 1 };
    let right = G { row: 1, col: 2 };
    assert_eq!(next_tile(&map, at, (1.25, 1.25), Fly), Some(right));
    map.tile_mut(right).passable = 0;
    assert_eq!(
        next_tile(&map, at, (1.25, 1.25), Fly),
        Some(G { row: 2, col: 1 })
    );
    assert_eq!(
        next_tile(&map, at, at.center(), Fly),
        Some(G { row: 1, col: 0 })
    );
}

#[test]
fn a_null_skill_name_is_supplied_by_the_executing_board() {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let mut run = Run::load(&data, "wk_melee_6", &prefabs, &Default::default()).unwrap();
    let actions = scheduler_nodes(
        &[("TriggerEnemySkill", "trigger_enemy_skill_when_buff_finish")],
        &mut run,
    );
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[17].clone().unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1045_hammer", route, &Default::default())
        .unwrap();
    for _ in 0..2 {
        b.on_tick(|_, _| {});
    }
    // 27AA5F8: runtime lookup uses the prefab object's spelling, not the database row's.
    let name = b.enemy(id).skills[0].spec.key.to_string();
    let skill = b.find_enemy_skill(id, &name, true).unwrap();
    let cost = b.enemy(id).skills[skill].spec.cost;
    assert!(b.change_own_sp(id, Fp::from(cost), false));
    let board = b.ability(&b.enemy(id).skills[skill].ability).board.clone();
    let mut snapshot = b.snapshot();
    snapshot.buff = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "trigger_enemy_skill_when_buff_finish".into(),
                lifetime: None,
                flags: vec![],
                modifiers: vec![],
            },
        )
        .unwrap();
    let node = actions[0].node(0);
    assert!(!node.execute(&mut b, Some(&board), BUFF, &mut snapshot));
    assert_eq!(b.enemy(id).skills[skill].used, 0);
    b.write(Some(&board), "skill_name", BlackboardValue::String(name));
    assert!(node.execute(&mut b, Some(&board), BUFF, &mut snapshot));
    assert_eq!(b.enemy(id).skills[skill].used, 1);
}

#[test]
fn a_shipped_blink_moves_the_source_and_rejects_an_invalid_destination() {
    let mut actions = Vec::new();
    let (mut b, op, _) = crate::engine::edited_neighbours(|run| {
        actions = scheduler_nodes(
            &[
                ("BlinkNode", "enemy_wltele_s_blink"),
                ("BlinkNode", "enemy_misery_s_retreat"),
                ("BlinkNode", "enemy_tjgly_dive"),
                ("BlinkNode", "enemy_cliff_blink"),
            ],
            run,
        );
    });
    let route = b.stage().routes.level[1].clone().unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1000_gopro_2", route, &Default::default())
        .unwrap();
    let start = b.enemy(id).map_position();
    let destination = b
        .all_tiles()
        .find(|&tile| tile != b.grid(id) && b.map().passable(tile, b.enemy(id).path))
        .unwrap();
    let board = b.global_board(0);
    let mut snapshot = b.snapshot();
    snapshot.source = Some(id);
    snapshot.target = Some(op);
    let mut blink = |b: &mut BattleController, index: usize| {
        actions[index]
            .node(0)
            .execute(b, Some(&board), BUFF, &mut snapshot)
    };
    assert!(!blink(&mut b, 3));
    b.write(
        Some(&board),
        "row",
        BlackboardValue::Number(destination.row as f32),
    );
    b.write(Some(&board), "col", BlackboardValue::Number(-1.));
    assert!(!blink(&mut b, 0));
    assert_eq!(b.enemy(id).map_position(), start);
    b.write(Some(&board), "dist", BlackboardValue::Number(1.5));
    assert!(blink(&mut b, 3));
    assert_eq!(b.enemy(id).map_position(), (start.0 + 1.5, start.1));
    b.write(
        Some(&board),
        "col",
        BlackboardValue::Number(destination.col as f32),
    );
    assert!(blink(&mut b, 0));
    assert_eq!(b.enemy(id).map_position(), destination.center());
    assert!(!blink(&mut b, 1));
    let location = format!("{},{}", destination.row, destination.col);
    b.write(
        Some(&board),
        "location",
        BlackboardValue::String(location.clone()),
    );
    assert!(!blink(&mut b, 2));
    b.write(
        Some(&board),
        "location",
        BlackboardValue::String(format!("({location})")),
    );
    assert!(blink(&mut b, 2));
}
