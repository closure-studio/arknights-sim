//! What a buff has left, and a text that needs an enemy.
use super::*;
use crate::engine::Buff;

#[test]
fn the_time_that_another_buff_has_left_goes_to_the_board() {
    let raw = row("trap_xdmac2_s", "AssignBuffRemainingTimeIntoBlackboard");
    let nodes = checked_node(raw, "_targetType");
    let (mut b, id, other, mut s) = owner();
    let time = |seconds: f32| Buff {
        key: "trap_xdmac2_s".into(),
        lifetime: Some(Fp::from_float(seconds)),
        modifiers: vec![],
        flags: vec![],
    };
    // The first one of the key counts, not the last.
    b.add_buff(id, Some(id), time(2.5)).unwrap();
    s.buff = Some(attach(&mut b, id, id));
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&nodes, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("remain"), Some(2.5));
    let empty = b.boards.insert(Blackboard::default());
    s.buff = Some(attach(&mut b, other, id));
    assert!(!b.run_actions(&nodes, Some(&empty), BUFF, &mut s));
    assert_eq!(b.board(Some(&empty)).number("remain"), None);
}

/// 3375F10–3375FB4: whose name it would show, only if it shows any.
#[test]
fn a_toast_with_the_name_of_its_target_needs_an_enemy() {
    let raw = row("enemy_spbell_s[toast]", "ShowToast");
    let named = checked_node(raw.clone(), "_useTargetName");
    let mut plain = raw;
    for field in ["_useTargetId", "_useTargetName"] {
        plain[field] = json!(false);
    }
    let plain = load(json!([plain])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = b.enemies().next().unwrap().0;
    for (who, shown) in [(enemy, true), (id, false)] {
        s.buff = Some(attach(&mut b, who, who));
        assert_eq!(b.run_actions(&named, None, BUFF, &mut s), shown);
        assert!(b.run_actions(&plain, None, BUFF, &mut s));
    }
}
