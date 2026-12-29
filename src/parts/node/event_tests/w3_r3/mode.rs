use super::*;

#[test]
fn kjera_counts_current_low_tiles_before_comparing_with_cnt() {
    let list = node(
        "kjera_t_1",
        "CheckTileTypeCntInAttackRange",
        "_targetTileType",
    );
    let (mut b, id, mut s) = deployed("char_4013_kjera", 0, 4);
    let bb = b.boards.insert(talent("char_4013_kjera", 0, 3));
    let sel = b.mode_selector(id).unwrap();
    let tiles = b.find_tiles(&sel);
    assert!(tiles.len() >= 3);
    for (i, &at) in tiles.iter().enumerate() {
        b.tile_mut(at).highland = i >= 3;
    }
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    b.tile_mut(tiles[0]).highland = true;
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn clemnt_includes_side_hits_but_not_those_from_behind() {
    let list = node(
        "clemnt_t2[resistance]",
        "CheckIfTargetGridPosInFrontOfSourceDeployDirection",
        "_includeSameLine",
    );
    let (mut b, id, other, mut s) = owner();
    b.set_direction(id, 1);
    s.modifier = Modifier::heal(
        Fp::from(1),
        Some(ObjectPtr::new(&b, other)),
        ObjectPtr::new(&b, id),
    );
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    b.character_mut(other).tile.col -= 1;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    b.character_mut(other).tile.col += 2;
    assert!(b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn tmoris_installs_reachable_fear_tiles_away_from_the_buff_source() {
    use crate::stage::GridPosition;
    let add = node("fear_buff", "AddFearTargetTiles", "_maxDegree");
    let remove = node("fear_buff", "RemoveFearTargetTiles", "_targetType");
    let (mut b, source, _, mut s) = owner();
    assert!(!b.run_actions(&add, None, BUFF, &mut s));
    let id = moving_enemy(&mut b);
    let tile = |col| GridPosition { row: 3, col };
    b.enemy_mut(id).place(tile(3).center());
    let own = attach(&mut b, id, source);
    s.buff = Some(own);
    for (col, wanted) in [(2, true), (4, false)] {
        b.character_mut(source).tile = tile(col);
        assert!(b.run_actions(&add, None, BUFF, &mut s));
        let (by, tiles) = b.enemy(id).fears.last().unwrap();
        assert_eq!(*by, own);
        assert_eq!(tiles.contains(&tile(4)), wanted);
        assert!(!tiles.contains(&tile(3)) && !tiles.contains(&tile(8)));
        assert!(b.run_actions(&remove, None, BUFF, &mut s));
        assert!(b.enemy(id).fears.is_empty());
    }
}

#[test]
fn hadiya_extends_the_period_without_losing_elapsed_time() {
    let list = node(
        "hadiya_s_2[extand_time]",
        "ExtendAbilityCooldown",
        "_keepPassedTime",
    );
    let (mut b, id, mut s) = deployed("char_394_hadiya", 1, 3);
    let a = b.named_ability(id, "S2Ability").unwrap();
    b.change_cooldown(&a, Fp::from(20), true, false);
    b.ability_mut(&a).cooldown.update(Fp::from(2));
    let bb = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.period, Fp::from(20));
    let extra = b.skill(id).board.number("extra.duration").unwrap();
    b.write(Some(&bb), "duration", V::Number(extra));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    let timer = &b.ability(&a).cooldown;
    assert_eq!(
        (timer.period, timer.remaining),
        (Fp::from(35), Fp::from(33))
    );
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
}
