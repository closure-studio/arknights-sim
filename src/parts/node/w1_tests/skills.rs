use super::*;
use crate::engine::{Buff, ability::Channel, scheduler::MAIN};
use crate::entity::{Character, Family, StateMachine};
use crate::stage::{GameData, Run};
use std::sync::Arc;

#[test]
fn family_uses_the_snapshot_slot_and_the_combined_mask_includes_combat() {
    let (mut b, id, mut s) = owner();
    let attack = gate("ayer_s_2", "FilterAbilityFamily", "_familyGroupMask");
    let either = gate(
        "ep_break_anger_char",
        "FilterAbilityFamily",
        "_familyGroupMask",
    );
    s.ability = None;
    passes(&mut b, &mut s, &attack, false);
    let a = b.channel(id, Channel::Attack).unwrap();
    s.ability = Some(a.clone());
    for (family, ok) in [(Family::Combat, true), (Family::Skill, false)] {
        b.ability_mut(&a).family = family;
        passes(&mut b, &mut s, &attack, ok);
        passes(&mut b, &mut s, &either, true);
    }
}

#[test]
fn index_and_group_use_character_data_not_the_tag_override() {
    let (mut b, id, mut s) = owner();
    let skill = gate("heidi_t_1", "CheckSkillIndex", "_ownerType");
    let group = gate("skadi2_t_2", "CheckCharacterGroupTag", "_targetType");
    let index = b.character(id).data;
    for i in [0, 1, -1] {
        Arc::make_mut(&mut b.running_game().run).squad[index]
            .member
            .skill = i;
        passes(&mut b, &mut s, &skill, i == 0);
    }
    let board = buff_board(&b, &s);
    let h = Some(&board);
    b.write(h, "tag", V::String("rhine".into()));
    for tag in ["abyssal", "rhine"] {
        Arc::make_mut(&mut b.running_game().run).squad[index].tags = vec![tag.into()];
        b.remove_board_key(&board, "one");
        let expected = tag == "abyssal";
        assert_eq!(b.run_actions(&group, h, BUFF, &mut s), expected);
        assert_eq!(b.board(h).int("one"), expected.then_some(1));
    }
}

#[test]
fn sp_and_attack_state_are_separate_buff_gates() {
    let (mut b, id, mut s) = owner();
    let sp = gate("enemy_spmode_check", "CheckHasSp", "_condType");
    let outside = gate(
        "enemy_melee_and_ranged_spmode_check",
        "CheckUnitInAttackState",
        "_ownerType",
    );
    b.unit_mut(id).sp.max = 2;
    b.unit_mut(id).sp.set(Fp::from(1));
    passes(&mut b, &mut s, &sp, true);
    b.unit_mut(id).sp.set(Fp::from(0));
    passes(&mut b, &mut s, &sp, false);
    for state in [
        StateMachine::DEFAULT,
        Character::ATTACK,
        StateMachine::DEFAULT,
    ] {
        b.unit_mut(id).machine.enter(state);
        passes(&mut b, &mut s, &outside, state != Character::ATTACK);
    }
    assert!(!b.run_actions(&outside, None, crate::engine::action::FROM_ABILITY, &mut s));
}

#[test]
fn poison_skips_crossed_steps_but_does_not_repeat_at_the_same_health() {
    let (mut b, id, mut s) = owner();
    let poison = gate("smephi_t[poison]", "HpRatioTrigger", "_condType");
    let board = buff_board(&b, &s);
    let h = Some(&board);
    b.write(h, "hp_ratio", V::Number(0.2));
    b.write(h, "times", V::Number(1.));
    let full = b.unit(id).max_hp();
    for (hp, pass, times) in [
        (0.8, false, 1),
        (0.55, true, 3),
        (0.55, false, 3),
        (0., false, 3),
    ] {
        b.unit_mut(id).hp = full * Fp::from_float(hp);
        assert_eq!(b.run_actions(&poison, h, BUFF, &mut s), pass);
        assert_eq!(b.board(h).int("times"), Some(times));
    }
    let floor = gate("slent2_t_1", "HpRatioTrigger", "_condType");
    b.write(h, "min_hp_ratio", V::Number(0.5));
    b.write(h, "times", V::Number(0.));
    assert!(b.run_actions(&floor, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("times"), Some(3));
}

#[test]
fn enemy_id_and_inactive_slot_affecting_are_checked_on_the_live_unit() {
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "wk_melee_6", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[17].clone().unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1045_hammer", route, &Default::default())
        .unwrap();
    for _ in 0..2 {
        b.on_tick(|_, _| {});
    }
    let mut s = b.snapshot();
    s.target = Some(id);
    s.buff = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "gems".into(),
                lifetime: None,
                flags: vec![],
                modifiers: vec![],
            },
        )
        .unwrap();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let key = gate("check_is_enemy", "CheckEnemyId", "_targetType");
    let actual = b.unit_key(id).to_owned();
    b.write(h, "enemy_key", V::String(actual));
    assert!(b.run_actions(&key, h, BUFF, &mut s));
    b.write(h, "enemy_key", V::String("other".into()));
    assert!(!b.run_actions(&key, h, BUFF, &mut s));
    let skill = gate(
        "enemy_sgcat[gems]",
        "CheckEnemySkillAffecting",
        "_targetType",
    );
    let a = b.enemy(id).skills[0].ability.clone();
    b.enemy_mut(id).skills[0].on = false;
    for active in [false, true, false] {
        b.ability_mut(&a).cast.active = active;
        passes(&mut b, &mut s, &skill, active);
    }
}
