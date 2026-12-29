use super::*;
use crate::engine::{Buff, ability::Channel};
use crate::entity::AbilityRef;

const AIM: &str = "lemuen_s2_aim_attack";

fn attack_buff(b: &mut Battle, id: InstanceId, s: &mut Snapshot) -> AbilityRef {
    let a = b.channel(id, Channel::Attack).unwrap();
    let parent = Buff {
        key: "aim".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.give_ability_buff(&a, id, &std::sync::Arc::new(parent.into()));
    a
}

#[test]
fn lemuen_overwrites_the_buff_attack_but_swire_merges_with_the_original_scale() {
    let reset = node(AIM, "ResetAbilityAtkScale", "_overwriteAtkScale");
    let named = node("swire2_skill_3", "ResetAbilityAtkScale", "_abilityName");
    let (mut b, id, mut s) = values::with_skill();
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&reset, Some(&h), BUFF, &mut s));
    let a = attack_buff(&mut b, id, &mut s);
    let hit = b.damage_node(&a).unwrap();
    let original = b.hit_state(&hit).scale;
    assert!(b.run_actions(&reset, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, Fp::from(0));
    b.write(Some(&h), "curr_atk_scale", V::Number(3.));
    assert!(b.run_actions(&reset, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, Fp::from(3));
    assert!(!b.run_actions(&named, Some(&h), BUFF, &mut s));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "named".into();
    b.write(Some(&h), "ability_name", V::String("named".into()));
    b.write(Some(&h), "atk_scale", V::Number(2.));
    assert!(b.run_actions(&named, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, original * Fp::from(2));
}
