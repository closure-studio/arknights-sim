use super::*;
use crate::entity::Character;

#[test]
fn tmslot_plays_idle_only_in_the_idle_state() {
    let key = "tmslot_s_2[hook]";
    let idle = node(key, "CheckCharacterInIdleState", "_ownerType");
    let play = node(key, "PlayUnitAnimation", "_animation");
    let (mut b, id, mut s) = values::with_skill();
    b.request_state(id, Character::IDLE);
    assert!(b.run_actions(&idle, None, BUFF, &mut s));
    assert!(b.play_animation(id, "Idle", true));
    let idle_clip = b.unit(id).playback.as_ref().unwrap().face.name.clone();
    assert!(b.play_animation(id, "Attack", true));
    assert_ne!(b.unit(id).playback.as_ref().unwrap().face.name, idle_clip);
    assert!(b.run_actions(&play, None, BUFF, &mut s));
    assert_eq!(b.unit(id).playback.as_ref().unwrap().face.name, idle_clip);
    b.request_state(id, Character::STUN);
    assert!(!b.run_actions(&idle, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&play, None, BUFF, &mut s));
}

#[test]
fn malist_queries_live_skill_availability_without_spending_sp() {
    let list = node(
        "malist_s_2[eff_cond]",
        "CheckCharSkillAvailable",
        "_targetType",
    );
    let (mut b, id, mut s) = values::with_skill();
    let max = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(max);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.unit(id).sp.value(), max);
    b.unit_mut(id).sp.set(Fp::from(0));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}
