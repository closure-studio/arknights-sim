use super::*;
use crate::entity::Element;

#[test]
fn coldshot_trait_blackboard_assign_calculate_and_check() {
    let assign = checked_node(
        row("coldst_attack[set_reload_1]", "AssignValueToTraitBB"),
        "_targetType",
    );
    let calc_trait = checked_node(
        row("coldst_tr_add", "CalculateTraitAbilityBlackboard"),
        "_targetType",
    );
    let calc_node = checked_node(
        row("coldst_s_2[reload]", "CalculateTraitAbilityBlackboard"),
        "_targetType",
    );
    let check = checked_node(
        row("coldst_attack[flag_reset]", "CheckTraitAbilityBlackboard"),
        "_targetType",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_445_wscoot", 0, 3);
    let a = b.own_trait_ability(id).unwrap();
    let trait_bb = b.ability(&a).board.clone();
    // AssignValueToTraitBB writes RELOAD_FLAG = 1.0 onto the trait ability board.
    assert!(b.run_actions(&assign, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&trait_bb)).number("RELOAD_FLAG"), Some(1.));
    // Counterexample: non-character target fails without modifying the trait board.
    let enemy = moving_enemy(&mut b);
    let mut enemy_snap = s.clone();
    enemy_snap.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&assign, None, BUFF, &mut enemy_snap));
    // CalculateTraitAbilityBlackboard: trait + trait (cnt + extra_add) and CheckTraitAbilityBlackboard (cnt <= max_cnt).
    b.write(Some(&trait_bb), "cnt", V::Number(2.));
    b.write(Some(&trait_bb), "max_cnt", V::Number(3.));
    b.write(Some(&trait_bb), "extra_add", V::Number(2.));
    let node_bb = b.boards.insert(Blackboard::default());
    b.write(Some(&node_bb), "reload_interval", V::Number(-0.5));
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    assert!(b.run_actions(&calc_trait, Some(&node_bb), BUFF, &mut s));
    assert_eq!(b.board(Some(&trait_bb)).number("cnt"), Some(4.));
    // Counterexample: cnt (4) > max_cnt (3) fails the LE check.
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    // Node-board subtraction (ON_BUFF_FINISH has _isSub: true: 1.0 - (-0.5) = 1.5).
    b.write(Some(&trait_bb), "reload_interval", V::Number(1.0));
    assert!(b.run_actions(&calc_node, Some(&node_bb), BUFF, &mut s));
    assert_eq!(
        b.board(Some(&trait_bb)).number("reload_interval"),
        Some(1.5)
    );
}

#[test]
fn botany_check_target_ep_is_full_specific_and_any() {
    let mut raw = row("botany_s1_extra", "CheckTargetEpIsFull");
    let specific = checked_node(raw.clone(), "_elementType");
    raw["_elementType"] = json!("NONE");
    let any = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let max = b.max_ep(enemy);
    // All elements start full -> both specific and NONE pass.
    assert!(b.run_actions(&specific, None, BUFF, &mut s));
    assert!(b.run_actions(&any, None, BUFF, &mut s));
    // Counterexample: depleting Water by 1 fails both Water and NONE.
    b.unit_mut(enemy).ep.set(Element::Water, max - Fp::from(1));
    assert!(!b.run_actions(&specific, None, BUFF, &mut s));
    assert!(!b.run_actions(&any, None, BUFF, &mut s));
    // Restoring Water while depleting Fire: specific Water passes, NONE still fails.
    b.unit_mut(enemy).ep.set(Element::Water, max);
    b.unit_mut(enemy).ep.set(Element::Fire, max - Fp::from(1));
    assert!(b.run_actions(&specific, None, BUFF, &mut s));
    assert!(!b.run_actions(&any, None, BUFF, &mut s));
}
