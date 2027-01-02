use super::*;
use crate::stage::GridPosition as Grid;

fn says(b: &mut Battle, list: &ActionList, s: &mut Snapshot, board: &[(&str, V)]) -> bool {
    let mut own = Blackboard::default();
    for (key, value) in board {
        own.put(key, value.clone());
    }
    let own = b.boards.insert(own);
    b.run_node(list, 0, true, Some(&own), BUFF, s).unwrap()
}

/// 32ECC0C with the circle of enemy_1509 and the box of rogue_5.
#[test]
fn tile_in_range_measures_from_the_position_or_takes_the_box() {
    let (mut b, id, _, mut s) = owner();
    s.target = Some(id);
    let at = b.grid(id);
    let hole = |b: &mut Battle, row, col| {
        let near = Grid {
            row: at.row + row,
            col: at.col + col,
        };
        b.tile_mut(near).key = "tile_hole".into();
    };
    let circle = node(
        "ymgung_m0_t[ymghol_jump_hole]",
        "CheckTileInRange",
        "_tileKeys",
    );
    // A corner is 1.41 away, more than the radius of 1.
    hole(&mut b, -1, 1);
    assert!(!says(&mut b, &circle, &mut s, &[]));
    let wide = [("range_radius", V::Number(1.5))];
    assert!(says(&mut b, &circle, &mut s, &wide));
    let mut near = b.clone();
    hole(&mut near, 0, 1);
    assert!(says(&mut near, &circle, &mut s, &[]));
    // 32ECD54: neither a board nor a range.
    assert_eq!(
        near.run_node(&circle, 0, true, None, BUFF, &mut s),
        Some(false)
    );

    let mut raw = row("rogue_5_finalDefense[end_tile]", "CheckTileInRange");
    let end = load(json!([raw.clone()])).unwrap();
    assert!(!says(&mut near, &end, &mut s, &[]));
    raw["_tileKeys"] = json!(["tile_hole"]);
    let end = load(json!([raw])).unwrap();
    assert!(says(&mut b, &end, &mut s, &[]));
    let own = [("range_id", V::String("0-1".into()))];
    assert!(!says(&mut b, &end, &mut s, &own));
}

/// 32F78FC.
#[test]
fn the_end_of_the_route_is_a_tile_that_an_enemy_can_stand_on() {
    let name = "CheckCurrentTileEnemyRouteSpecificPoint";
    let list = node("enemy_ymgpck_passive", name, "_isCheckEndPoint");
    let mut raw = row("enemy_ymgpck_passive", name);
    raw["_isCheckEndPoint"] = json!(false);
    let never = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.target = Some(enemy);
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(!says(&mut b, &list, &mut s, &[]));
    let route = b.cursor(b.main_cursor(enemy)).route.clone();
    let end = b.stage().routes.get(&route).data.end;
    b.set_position(enemy, end.center());
    assert!(says(&mut b, &list, &mut s, &[]));
    assert!(!says(&mut b, &never, &mut s, &[]));
    s.target = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    assert!(!says(&mut b, &list, &mut s, &[]));
}

/// 3198FC0 with the card that a boss of act4d0 counts.
#[test]
fn remaining_cards_are_those_in_the_hand() {
    use crate::entity::card::CardState;
    let name = "AssignCardRemainingCntToBlackboard";
    node("ymgscm_c[sync_attack_time]", name, "_cardKey");
    let (mut b, id, other, mut s) = owner();
    let (own, second) = (b.card_of(id).unwrap(), b.card_of(other).unwrap());
    let mut raw = row("ymgscm_c[sync_attack_time]", name);
    raw["_cardKey"] = json!(b.card_data(own).member.character);
    let list = load(json!([raw.clone()])).unwrap();
    let mut count = |b: &mut Battle, list: &ActionList| {
        let board = b.boards.insert(Blackboard::default());
        let done = b.run_node(list, 0, true, Some(&board), BUFF, &mut s);
        (done, b.board(Some(&board)).number("times"))
    };
    for card in [own, second] {
        let card = b.card_mut(card);
        (card.state, card.stock) = (CardState::Ready, 3);
        card.reasons.clear();
    }
    let same = b.card_data(own).member.character == b.card_data(second).member.character;
    let all = if same { 6. } else { 3. };
    assert_eq!(count(&mut b, &list), (Some(true), Some(all)));
    b.card_mut(own).state = CardState::Using;
    assert_eq!(count(&mut b, &list), (Some(true), Some(all - 3.)));
    raw["_cardKey"] = json!("");
    let list = load(json!([raw])).unwrap();
    assert_eq!(count(&mut b, &list), (Some(false), None));
}

/// 32C0CB4 and 25BFD58: all reeds burn, and one that burns already gives its character the whole time once more.
#[test]
fn igniting_all_reeds_restarts_the_time_of_a_character() {
    use crate::stage::{GameData, Input, Member, Operation, Run};
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let at = Grid { row: 3, col: 2 };
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_284_spot".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: 0,
            op: 0,
            card: 1,
            tile: at,
            direction: 1,
        }],
    };
    let mut run = Run::load(&data, "act22side_06", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let ticks = |b: &mut Battle, n| (0..n).for_each(|_| b.on_tick(|_, _| {}));
    ticks(&mut b, 30);
    let reeds: Vec<_> = b.all_tiles().collect();
    let reeds = reeds
        .into_iter()
        .filter(|&g| b.tile(g).key.starts_with("tile_reed"));
    let reeds: Vec<_> = reeds.collect();
    assert!(reeds.len() > 1 && reeds.contains(&at));
    let still = reeds.iter().filter(|&&g| b.tile_mode(g) == Some(0)).count();
    assert!(b.tile_mode(at) == Some(0) && still > 1);
    b.tile_mut(at).board.put("extinct_duration", V::Number(1.));
    let raw = json!([{"$type": "Torappu.Battle.Action.Nodes+IgniteAllReedTile, Assembly-CSharp"}]);
    let list = load(raw).unwrap();
    let mut s = b.snapshot();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(reeds.iter().all(|&g| b.tile_mode(g) == Some(1)));
    ticks(&mut b, 20);
    let mut once = b.clone();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    ticks(&mut once, 15);
    ticks(&mut b, 15);
    assert_eq!((once.tile_mode(at), b.tile_mode(at)), (Some(2), Some(1)));
    ticks(&mut b, 17);
    assert_eq!(b.tile_mode(at), Some(2));
}
