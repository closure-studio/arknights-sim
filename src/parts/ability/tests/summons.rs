//! SummonEnemyToTargetAbility in act46side_ex08, where enemy_1574_xdagt throws the balls of enemy_1577_iceball.
use super::checks::changed;
use super::*;
use crate::engine::Reason;
use crate::entity::Effects;
use crate::stage::GridPosition as Grid;
use crate::stage::prefab::shipped::LEVEL_INPUTS;

const FROM: (AssetKind, &str, &str) = (Enemy, "enemy_1574_xdagt", "SummonEnemyToTargetAbility");
const STARTS: [Grid; 2] = [Grid { row: 1, col: 3 }, Grid { row: 4, col: 2 }];

fn field() -> (BattleController, InstanceId) {
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act46side_ex08", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    while b.enemies().next().is_none() {
        assert!(b.fixed_frame_cnt() < 900);
        b.on_tick(|_, _| {});
    }
    let id = b.enemies().next().unwrap().0;
    b.set_position(id, (4., 3.));
    b.update_current_tile(id, true);
    (b, id)
}
/// Casts it on its owner, and gives the starts, the end and the unit of each that has come.
fn cast(
    b: &mut BattleController,
    own: &Shipped,
    id: InstanceId,
    board: &[(&str, &str)],
    counts: &[(&str, f32)],
) -> Vec<(Grid, Grid, InstanceId)> {
    let a = attach_of(own, b, id, FROM, counts);
    let at = b.ability(&a).board.clone();
    for &(key, tile) in board {
        b.write(Some(&at), key, BlackboardValue::String(tile.into()));
    }
    let before = b.tables().of_type(true).len();
    let class = b.ability(&a).class.clone();
    let effects = Effects {
        buffs: Arc::new([]),
        attachments: Default::default(),
        actions: None,
    };
    class.cast_on_target(b, &a, Some(id), &effects);
    let new = b.tables().of_type(true)[before..].to_vec();
    let each = new.into_iter().map(|id| {
        let route = &b.cursor(b.main_cursor(id)).data;
        (route.start, route.end, id)
    });
    each.collect()
}

/// 30581CC: from each of the tiles on the board, as many as it says, to the tile of the target.
#[test]
fn xdagt_throws_from_the_tiles_on_its_board() {
    let (b, id) = field();
    let end = b.root_tile(id).unwrap();
    let both = [("startPos1", "(1,3)"), ("startPos2", "(4,2)")];
    let count = |tiles, each| [("source_cnt", tiles), ("summon_cnt", each)];
    let come = |board: &[_], counts: &[_]| {
        let mut b = b.clone();
        let drawn = b.random_imp().drawn;
        let new = cast(&mut b, &SHIPPED, id, board, counts);
        assert!(new.iter().all(|&(_, to, new)| {
            to == end
                && b.enemy(new).prefab_key() == "enemy_1577_iceball"
                && b.enemy(new).host_uid == b.instance_uid(id)
                && b.enemy(new).unharmful
        }));
        let starts: Vec<_> = new.iter().map(|own| own.0).collect();
        (starts, b.random_imp().drawn - drawn)
    };
    let (mut starts, _) = come(&both, &count(2., 2.));
    // Two in a row are from the same tile.
    assert!(starts[0] == starts[1] && starts[2] == starts[3]);
    starts.dedup();
    starts.sort_by_key(|at| at.row);
    assert_eq!(starts, STARTS);
    let (one, _) = come(&both, &count(1., 1.));
    assert!(one.len() == 1 && STARTS.contains(&one[0]));
    // A tile that the board does not name is left out, and fewer than it asks for are none.
    assert_eq!(come(&both[..1], &count(1., 1.)).0, STARTS[..1]);
    assert_eq!(come(&both[..1], &count(2., 1.)), (vec![], 0));
}

/// 3057C08 and 3057DB8: only `_finishSummonedWhenOwnerFinish` takes them away with their owner.
#[test]
fn what_it_has_summoned_can_go_with_its_owner() {
    let both = [("startPos1", "(1,3)")];
    let class = FROM.2;
    let ends = changed(FROM, class, &[("_finishSummonedWhenOwnerFinish", json!(1))]);
    let (b, id) = field();
    for (own, stays) in [(&*SHIPPED, true), (&ends, false)] {
        let mut b = b.clone();
        let new = cast(&mut b, own, id, &both, &[("summon_cnt", 1.)]);
        assert_eq!(new.len(), 1);
        b.finish_me(id, Reason::Other);
        assert_eq!(b.alive(new[0].2), stays);
    }
}
