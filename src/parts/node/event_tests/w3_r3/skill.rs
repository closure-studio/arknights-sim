use super::*;
use std::sync::Arc;

#[test]
fn noirc2_replaces_all_def_terms_with_a_bounded_multiplier() {
    let list = node(
        "limit_bonus[def]",
        "HpRatioToAttributeMul",
        "_attributeType",
    );
    let (mut b, id, _, mut s) = owner();
    let buff = s.buff.unwrap();
    let board = b.boards.insert(talent("char_1030_noirc2", 0, 2));
    b.update_terms(buff, Attribute::Def, |t| t.addition = Fp::from(1));
    for (ratio, want) in [(1., 0.), (0.2, 0.5)] {
        b.unit_mut(id).hp = b.unit(id).max_hp() * Fp::from_float(ratio);
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(
            b.unit(id).buffs.terms(buff.uid, Attribute::Def),
            Some(&crate::entity::Terms {
                multiplier: Fp::from_float(want),
                ..Default::default()
            })
        );
    }
}

#[test]
fn chen2_spares_the_current_shot_and_lemuen_reads_the_counter() {
    use crate::{entity::AbilityEvent, parts::behaviour::counter::Count};
    let spare = node("spareShot", "CharSkillNotCountTimes", "_targetType");
    let read = node(
        "lemuen_attack_end_audio_s",
        "AssignAmmoSkillRemainingCountToBB",
        "_blackboardKey",
    );
    let (mut b, id, mut s) = deployed("char_1013_chen2", 1, 4);
    b.switch_mode(id, 2).unwrap();
    let group = b.unit(id).modes[2].attack.clone().unwrap();
    let (a, i) = b
        .ability(&group)
        .children
        .iter()
        .find_map(|(a, _)| b.behaviour_index::<Count>(a).map(|i| (a.clone(), i)))
        .unwrap();
    b.ability_mut(&a).cast.active = true;
    let count = b.behaviour_mut::<Count>(&a, i);
    count.maximum = 5;
    count.used = 2;
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    for (prob, want) in [(1., 3), (0., 2)] {
        let mut b = b.clone();
        b.write(h, "prob", V::Number(prob));
        let before = b.random_imp().drawn;
        assert!(b.run_actions(&spare, h, BUFF, &mut s));
        assert_eq!(
            b.random_imp().drawn - before,
            if prob == 1. { 1 } else { 0 }
        );
        b.ability_event(&a, AbilityEvent::SpellOn);
        assert!(b.run_actions(&read, h, BUFF, &mut s));
        assert_eq!(b.board(h).int("cur_cnt"), Some(want));
    }
    let (mut b, id, mut s) = deployed("char_4193_lemuen", 0, 4);
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    assert!(b.run_actions(&read, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("cur_cnt"), Some(0));
    b.switch_mode(id, 1).unwrap();
    b.on_tick(|_, _| {});
    let a = b.unit(id).modes[1].attack.clone().unwrap();
    let i = b.behaviour_index::<Count>(&a).unwrap();
    let counter = b.behaviour_mut::<Count>(&a, i);
    counter.maximum = 5;
    counter.used = 2;
    assert!(b.run_actions(&read, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("cur_cnt"), Some(3));

    let (mut b, _, mut s) = values::with_skill();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "cur_cnt", V::Number(7.));
    let before = b.random_imp().drawn;
    assert!(b.run_actions(&spare, h, BUFF, &mut s));
    assert_eq!(b.random_imp().drawn, before);
    assert!(!b.run_actions(&read, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("cur_cnt"), Some(7));
}

#[test]
fn mortis_publishes_the_same_remaining_time_during_fever() {
    let list = node(
        "fever_skill_cast_progress_buff",
        "CalculateFeverSpShowBuffRemainingProgress",
        "_feverKey",
    );
    let (mut b, id, mut s) = values::with_skill();
    let key = "env_033_fever";
    let data = crate::stage::GameData::open(Path::new("data")).unwrap();
    let manager = Log::load(|log| {
        crate::parts::env::Env::read(
            (&data, &LEVEL_INPUTS, &mut Default::default()),
            log,
            key,
            Blackboard::default(),
        )
    })
    .unwrap();
    b.create_env(Arc::new(manager), None);
    let skills = Table::new("data/excel/skill_table.json".into());
    let mortis = Log::load(|log| skills.get(log, "skchr_mortis_1"))
        .unwrap()
        .unwrap();
    let duration = mortis["levels"][6]["duration"].as_f64().unwrap() as f32;
    Arc::make_mut(&mut b.skill_mut(id).board).put("duration", V::Number(duration));
    b.unit_mut(id)
        .buffs
        .restart_timer(s.buff.unwrap().uid, Fp::from(1));
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    for (time, want) in [(3., 0.8), (2., 13. / 15.)] {
        b.write(h, "pass_time", V::Number(2.));
        assert!(b.run_actions(&list, h, BUFF, &mut s));
        assert_eq!(b.board(h).number("pass_time"), Some(time));
        assert_eq!(b.board(h).number("remaining_time_delta"), Some(want));
        assert!(b.change_fever(key, id, Some(Fp::from(450))));
        assert!(b.change_fever(key, id, None));
    }
}

#[test]
fn noirc2_recharges_and_restarts_the_cast() {
    let list = node("noirc2_s_1[restart]", "RestartCastSkill", "forceRechargeSP");
    let (mut b, id, mut s) = deployed("char_1030_noirc2", 0, 3);
    let max = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(max);
    assert!(b.cast_skill(id, false));
    assert!(b.skill_affecting(id));
    assert_eq!(b.skill(id).state.count, 1);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.skill(id).state.count, 2);
    assert!(b.skill_affecting(id));
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    Arc::make_mut(&mut b.skill_mut(id).fields).cast = false;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.skill(id).state.count, 2);
}
