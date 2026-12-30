use super::*;
use crate::engine::ability::Channel;
use std::sync::Arc;

#[test]
fn outset_checks_last_search_name_not_the_board_override() {
    let list = node(
        "trap_outset_blord2[trigger]",
        "CheckEnemyAbilityName",
        "_abilityName",
    );
    let (mut b, op, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, op));
    let a = b.channel(enemy, Channel::Combat).unwrap();
    let slot = usize::from(b.in_combat(enemy));
    b.enemy_mut(enemy).last_abilities[slot] = None;
    let board = b.global_board(0);
    let mut check = |b: &mut Battle| list.node(0).execute(b, Some(&board), BUFF, &mut s);
    assert!(!check(&mut b));
    b.enemy_mut(enemy).last_abilities[slot] = Some(a.clone());
    assert!(!check(&mut b));
    Arc::make_mut(&mut b.ability_mut(&a).meta).name = "BloodFountain2".into();
    assert!(check(&mut b));
    b.write(Some(&board), "ability_name", V::String("other".into()));
    assert!(check(&mut b));
    b.write(Some(&board), "ability_name", V::String(String::new()));
    assert!(!check(&mut b));
}
