use super::*;
use crate::engine::{Reason, SpawnResult};
use crate::parts::ability::stone::is_building;
use crate::parts::node::event_tests::token_projectile::deploy;

const fn at(row: i32, col: i32) -> Grid {
    Grid { row, col }
}
fn advance(b: &mut B, frames: u32) {
    for _ in 0..frames {
        b.on_tick(|_, _| {});
    }
}
/// 望 with one of its skills, the ability that lets stones come after a token, and the one that marks their cells.
fn wang(skill: usize) -> (B, Id, AbilityRef, AbilityRef) {
    let (mut b, id, _) = deploy("char_2027_wang", skill as i32);
    advance(&mut b, 45);
    let name = ["SpawnToken", "SpawnToken", "SpawnTokenS3InSkill"][skill];
    let ctrl = b.named_ability(id, name).expect(name);
    let mark = b.ability(&ctrl).children[0].0.clone();
    (b, id, ctrl, mark)
}
/// How a cell stands: whether a token holds it, whether it goes off, and its counts.
fn stands(b: &B, kind: usize, cell: Grid) -> Option<(bool, bool, (i32, i32, i32))> {
    let stone = b.stones().unwrap().kinds[kind].stones.get(&cell)?;
    let counts = (stone.stack, stone.row, stone.col);
    Some((stone.token.is_some(), stone.triggered, counts))
}
fn put(b: &mut B, mark: &AbilityRef, cells: &[Grid]) {
    let effects = b.ability_effects(mark);
    for &cell in cells {
        b.cast_on_tile(mark, cell, &effects);
    }
}
fn enemy(b: &mut B) -> Id {
    loop {
        if let Some((id, _)) = b.enemies().next() {
            return id;
        }
        assert!(b.fixed_frame_cnt() < 1500);
        advance(b, 1);
    }
}

/// 28FB53C with the directions of the second skill: a row of two, then a column of three that crosses it.
#[test]
fn stones_in_a_line_count_each_other_and_a_gap_parts_them() {
    let (mut b, _, _, mark) = wang(1);
    put(&mut b, &mark, &[at(3, 1), at(3, 3)]);
    for cell in [at(3, 1), at(3, 3)] {
        assert_eq!(stands(&b, 1, cell), Some((false, false, (0, 0, 0))));
    }
    put(&mut b, &mark, &[at(3, 2)]);
    for cell in [at(3, 1), at(3, 2), at(3, 3)] {
        assert_eq!(stands(&b, 1, cell), Some((false, true, (3, 3, 0))));
    }
    put(&mut b, &mark, &[at(1, 5), at(2, 5), at(3, 5), at(3, 6)]);
    assert_eq!(stands(&b, 1, at(1, 5)), Some((false, true, (3, 0, 3))));
    assert_eq!(stands(&b, 1, at(3, 5)), Some((false, true, (3, 2, 3))));
    assert_eq!(stands(&b, 1, at(3, 6)), Some((false, true, (2, 2, 0))));
    // Another skill has another map without directions, but a cell is taken in all of them.
    assert!(!b.stone_markable(at(3, 5)) && b.stone_markable(at(3, 7)));
    let ability = mark.clone();
    assert!(!b.mark_stone(0, at(3, 5), &ability) && !b.mark_stone(0, at(9, 5), &ability));
}

/// 28FA8D8 and 2ECD5D8: marks go off after 30 frames and then hit whoever comes to their cell.
#[test]
fn a_stone_that_has_gone_off_hits_who_comes_to_it_and_a_lone_one_does_not() {
    let (mut b, _, _, mark) = wang(1);
    let enemy = enemy(&mut b);
    put(&mut b, &mark, &[at(3, 1), at(3, 2), at(3, 6)]);
    let bursts = |b: &B| b.stones().unwrap().kinds[1].bursts.len();
    advance(&mut b, 29);
    assert_eq!(bursts(&b), 2);
    advance(&mut b, 1);
    assert_eq!(bursts(&b), 0);
    let full = b.unit(enemy).hp;
    let come = |b: &mut B, cell: Grid| {
        for _ in 0..12 {
            b.force_position(enemy, (cell.col as f32, cell.row as f32));
            advance(b, 1);
        }
    };
    let mut lone = b.clone();
    come(&mut lone, at(3, 6));
    assert_eq!(lone.unit(enemy).hp, full);
    assert!(!lone.stone_markable(at(3, 6)));
    come(&mut b, at(3, 1));
    assert!(b.unit(enemy).hp < full);
    assert!(b.stone_markable(at(3, 1)));
}

/// OnTrigger 28F9AB4 with the names of the shipped projectiles.
#[test]
fn a_stone_asks_for_its_line_under_the_name_of_its_skill() {
    let (mut b, id, _, mark) = wang(1);
    put(&mut b, &mark, &[at(3, 1), at(3, 2)]);
    let mut asked = |name: &str, row: i32| {
        let mut values = crate::engine::Blackboard::default();
        values.put("row", BlackboardValue::Number(row as f32));
        values.put("col", BlackboardValue::Number(1.));
        let board = b.boards.insert(values);
        b.trigger_unit_env(STONES, Some(name), id, Some(&board));
        let values = b.board(Some(&board));
        ["cnt", "is_row", "is_col"].map(|key| values.int(key))
    };
    assert_eq!(asked("skill_2_explode", 3), [Some(2), Some(2), Some(0)]);
    assert_eq!(asked("skill_2_explode", 2), [Some(-1), Some(0), Some(0)]);
    assert_eq!(asked("skill_1_explode", 3), [Some(-1), None, None]);
    assert_eq!(asked("skill_4_explode", 3), [None; 3]);
    assert_eq!(asked("skill_2_explode", 9), [None; 3]);
}

/// 28FAEB4: a token lets a stone come beside it (310D0F0, 310D968), takes the cell of a mark, and leaves it free.
#[test]
fn a_token_brings_a_stone_and_takes_the_cell_of_a_mark() {
    let (mut b, id, how) = deploy("char_2027_wang", 1);
    advance(&mut b, 45);
    let ctrl = b.named_ability(id, "SpawnToken").unwrap();
    let mark = b.ability(&ctrl).children[0].0.clone();
    put(&mut b, &mark, &[at(3, 5)]);
    let [(shot, _)] = tracked_shots(&b, &mark)[..] else {
        panic!("one mark has one stone");
    };
    let card = b.token_card(id).unwrap();
    let SpawnResult::Succeeded(Some(token)) = b.spawn_card(card, at(3, 5), 1, how) else {
        panic!("the token did not deploy");
    };
    let mut frames = 0;
    while !is_building(&b, &ctrl) {
        frames += 1;
        assert!(frames < 60, "nothing is built");
        advance(&mut b, 1);
    }
    assert!(stands(&b, 1, at(3, 5)).unwrap().0);
    assert!(b.shot(shot).stopped);
    advance(&mut b, 20);
    assert!(!is_building(&b, &ctrl));
    let cells: Vec<_> = b.stones().unwrap().kinds[1]
        .stones
        .iter()
        .map(|(at, _)| *at)
        .collect();
    let [_, other] = cells[..] else {
        panic!("{cells:?}");
    };
    // Every cell but the road is a wall for ranged operators.
    assert!(!b.tile(other).highland && other != at(3, 5));
    assert!(!stands(&b, 1, other).unwrap().0);
    b.common_finish_me(token, Reason::Withdraw);
    advance(&mut b, 1);
    assert!(b.stone_markable(at(3, 5)) && !b.stone_markable(other));
    // 310E16C: her abilities take their marks with them.
    b.detach_ability(&mark);
    assert!(b.stone_markable(other));
}
fn tracked_shots(b: &B, mark: &AbilityRef) -> Vec<(Id, Grid)> {
    let shots = b.shots().into_iter().filter_map(|shot| shot.lock(b));
    shots
        .filter(|&id| !b.shot(id).stopped && StoneHit::has(b, id))
        .filter(|&id| b.shot(id).ability.as_ref().and_then(|a| a.lock(b)) == Some(mark))
        .map(|id| {
            let [x, y, _] = b.shot(id).position;
            (id, Grid::from_vector_position(x, y))
        })
        .collect()
}

/// 310D0F0: a cell off the map lets nothing come, and neither does a board without one.
#[test]
fn a_cell_off_the_map_lets_no_stone_come() {
    let (b, _, ctrl, _) = wang(1);
    for (row, begun) in [(3, true), (9, false)] {
        let mut b = b.clone();
        let board = b.ability(&ctrl).board.clone();
        for (key, value) in [("row", row), ("col", 5)] {
            b.write(Some(&board), key, BlackboardValue::Number(value as f32));
        }
        assert_eq!(b.cast_direct(&ctrl, None, true), begun);
        assert_eq!(is_building(&b, &ctrl), begun);
        let requests = b.stones().unwrap().kinds[1].requests.len();
        assert_eq!(requests, usize::from(begun));
    }
}
