use super::*;
use crate::engine::{Buff, CancelReason};
use crate::entity::{Element, SkillEvent};

fn mark(b: &mut Battle, id: InstanceId, key: &str) -> crate::engine::BuffId {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap()
}

#[test]
fn philae_and_agoat_consume_the_selected_shield_without_cancelling() {
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, id, other));
    let local = node("philae_s_1", "BlockElementDamage", "_shieldBlackboardKey");
    let external = node("agoat2_s_2", "BlockElementDamage", "_shieldSource");
    let h = b.unit(id).buffs.board(s.buff.unwrap().uid).unwrap().clone();
    s.modifier = Modifier::element_damage(Fp::from(7), Element::Fire, None, ObjectPtr::new(&b, id));
    assert!(!b.run_actions(&local, None, BUFF, &mut s));
    b.write(Some(&h), "shield_value", V::Number(5.));
    let mut cancelled = s.clone();
    cancelled.modifier.cancel(CancelReason::Miss);
    assert!(!b.run_actions(&local, None, BUFF, &mut cancelled));
    assert!(b.run_actions(&local, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("shield_value"), Some(0));
    assert_eq!(s.modifier.value(), Fp::from(2));
    assert!(!b.run_actions(&external, Some(&h), BUFF, &mut s));
    let shield = mark(&mut b, other, "agoat2_s_2[shield]");
    let remote = b.unit(other).buffs.board(shield.uid).unwrap().clone();
    b.write(Some(&remote), "value", V::Number(3.));
    assert!(b.run_actions(&external, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&remote)).int("value"), Some(1));
    assert_eq!(s.modifier.value(), Fp::from(0));
    assert!(s.modifier.is_element_damage());
    assert_eq!(s.modifier.cancel_reason(), CancelReason::None);
    assert!(!b.run_actions(&external, Some(&h), BUFF, &mut s));
}

#[test]
fn tmoris_validates_the_owner_on_success_before_starting_fever() {
    let (mut b, id, _) = w3_r3::deployed("char_4186_tmoris", 0, 3);
    let key = "env_033_fever";
    assert!(b.change_fever(key, id, Some(Fp::from(450))));
    let part = b.skill(id).behaviours[0].0.clone();
    let mut blocked = b.clone();
    mark(&mut blocked, id, "tmoris_s_1[self][no_auto_fever]");
    part.event(&mut blocked, id, 0, SkillEvent::Succeed);
    part.event(&mut b, id, 0, SkillEvent::Succeed);
    assert_eq!(blocked.fever(key), Some((true, false)));
    assert!(b.fever(key).unwrap().1);
    assert!(b.game().unwrap().checked_result().is_err());
}
