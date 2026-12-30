use super::*;

#[test]
fn ayer_checks_the_snapshot_against_the_next_attack_skill_instance() {
    let list = node(
        "ayer_e_002_tr",
        "CheckCharacterNextAttackOrCombatSkill",
        "_targetType",
    );
    for (skill, expected) in [(0, true), (1, false)] {
        let (mut b, id, mut s) = w3_r3::deployed("char_294_ayer", skill, 3);
        s.ability = Some(b.main_skill(id));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), expected);
        s.ability = Some(
            b.raw_channel(id, crate::engine::ability::Channel::Attack)
                .unwrap(),
        );
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        s.ability = None;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
}
