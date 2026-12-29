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
fn hadiya_extends_the_period_without_losing_elapsed_time() {
    let list = node(
        "hadiya_s_2[extand_time]",
        "ExtendAbilityCooldown",
        "_keepPassedTime",
    );
    let (mut b, id, _, mut s) = owner();
    let a = b.unit(id).attached[0].clone();
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "S2Ability".into();
    b.change_cooldown(&a, Fp::from(20), true, false);
    b.ability_mut(&a).cooldown.update(Fp::from(2));
    let bb = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.period, Fp::from(20));
    b.write(Some(&bb), "duration", V::Number(15.));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    let timer = &b.ability(&a).cooldown;
    assert_eq!(
        (timer.period, timer.remaining),
        (Fp::from(35), Fp::from(33))
    );
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
}
