use super::*;
use crate::stage::GridPosition as Grid;

#[test]
fn ltrock_tests_enemy_body_direction_with_optional_board_override() {
    let mut raw =
        template("ltrock_effect_large")["eventToActions"]["ON_BUFF_FINISH"][0]["_conditionNode"]
            .clone();
    let up = checked_node(raw.clone(), "_direction");
    raw["_useBB"] = json!(true);
    let board_dir = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let board = b.boards.insert(Blackboard::default());
    let board = Some(&board);
    b.unit_mut(enemy).direction = 0;
    assert!(b.run_actions(&up, board, BUFF, &mut s));
    assert!(b.run_actions(&board_dir, board, BUFF, &mut s));
    b.unit_mut(enemy).direction = 1;
    assert!(!b.run_actions(&up, board, BUFF, &mut s));
    b.write(board, "direction", V::Number(1.));
    assert!(b.run_actions(&board_dir, board, BUFF, &mut s));
    assert!(!b.run_actions(&up, board, BUFF, &mut s));
}

#[test]
fn ltrock_requires_exact_live_mask_and_a_snapshot_tile() {
    let mut raw = row("ltrock_hit[tile]", "CheckTileOptions");
    let check = checked_node(raw.clone(), "_advancedBuildableMask");
    let repair = checked_node(
        token_projectile::prefab_node(
            crate::stage::AssetKind::Token,
            "trap_119_rdrepair",
            "CheckTileOptions",
        ),
        "_advancedBuildableMask",
    );
    raw["_ignoreAdvancedBuildableMask"] = json!(true);
    let ignore = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let at = b.grid(id);
    s.tile = Some(at);
    b.tile_mut(at).conditions = 1;
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    b.tile_mut(at).conditions |= 32;
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    assert!(!b.run_actions(&repair, None, BUFF, &mut s));
    b.tile_mut(at).conditions = 32;
    assert!(b.run_actions(&repair, None, BUFF, &mut s));
    assert!(b.run_actions(&ignore, None, BUFF, &mut s));
    s.tile = None;
    assert!(!b.run_actions(&ignore, None, BUFF, &mut s));
}

#[test]
fn durcar_checks_overlap_on_both_diagonal_axes_and_ltrock_exempts_only_exact_holes() {
    let name = "EnemyDurcarCheckOverlapWithHighland";
    let car = node("enemy_durcar_suicide", name, "_ignoreHole");
    let rock = node("ltrock_boom_trigger", name, "_ignoredAdvancedBuildMask");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    for row in 2..=3 {
        let tile = b.tile_mut(Grid { row, col: 3 });
        tile.passable = 3;
        tile.cost = 1;
    }
    let side = Grid { row: 2, col: 4 };
    let corner = Grid { row: 3, col: 4 };
    b.tile_mut(side).passable = 3;
    b.tile_mut(side).cost = 1;
    b.tile_mut(corner).passable = 0;
    b.tile_mut(corner).conditions = 32;
    b.set_position(enemy, (3.36, 2.34));
    assert!(!b.run_actions(&car, None, BUFF, &mut s));
    b.set_position(enemy, (3.36, 2.36));
    assert!(b.run_actions(&car, None, BUFF, &mut s));
    assert!(!b.run_actions(&rock, None, BUFF, &mut s));
    b.tile_mut(corner).conditions |= 1;
    assert!(b.run_actions(&rock, None, BUFF, &mut s));
    b.set_position(enemy, (3.36, 2.));
    assert!(!b.run_actions(&car, None, BUFF, &mut s));
    b.tile_mut(side).passable = 0;
    assert!(b.run_actions(&car, None, BUFF, &mut s));
}
