use super::*;
use std::sync::Arc;

#[test]
fn r4_b4_tuye_extra_ability_grants_by_pre_spend_count() {
    use crate::{entity::AbilityEvent, parts::behaviour::counter::Count};
    let (mut b, id, _) = deployed("char_402_tuye", 1, 4);
    let cost = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(cost);
    assert!(b.cast_skill(id, false));
    // ActiveBuffAbility adds the markers in spell_start, after the cast coroutine resumes.
    for _ in 0..3 {
        b.on_tick(|_, _| {});
    }
    let a = b.unit(id).parts[b.skill(id).extra[0].0].clone();
    let i = b.behaviour_index::<Count>(&a).unwrap();
    // The finish actions are instantaneous; observe the effects they remove.
    let effects = |b: &Battle| {
        [
            "tuye_s_2[effect_3]",
            "tuye_s_2[effect_2]",
            "tuye_s_2[effect_1]",
        ]
        .map(|key| b.enabled_buffs(id, key, By::Anyone).next().is_some())
    };
    assert_eq!(effects(&b), [true; 3]);
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(effects(&b), [false, true, true]);
    assert_eq!(
        b.skill(id).class.progress(&b, id),
        Some(Fp::from(2) / Fp::from(3))
    );
    b.ability_event(&a, AbilityEvent::AttackFinish);
    assert_eq!(effects(&b), [false, true, true]);
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(effects(&b), [false, false, true]);
    assert_eq!(b.behaviour::<Count>(&a, i).used, 1);
    b.behaviour_mut::<Count>(&a, i).used = 8;
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(effects(&b), [false; 3]);
    b.ability_event(&a, AbilityEvent::CastEnd);
    b.skill(id).class.clone().tick(&mut b, id, Fp::default());
    assert_eq!(b.behaviour::<Count>(&a, i).used, 0);
}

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
fn inside_latches_the_ammo_bonus_only_for_the_next_cast() {
    use crate::parts::behaviour::counter::Count;
    let (mut b, id, mut s) = deployed("char_498_inside", 1, 4);
    // Isolate the S2 counter from the unrelated _mixSettings refusal on the mode's clips.
    let attack = b
        .unit(id)
        .parts
        .iter()
        .find(|a| b.ability(a).path == 1359496165993941856)
        .unwrap()
        .clone();
    b.unit_mut(id).modes[2].attack = Some(attack);
    let data = b.unit(id).combat.modes[2].data.clone();
    b.assign_mode(id, 2, &data, [None, None]);
    let advance = |b: &mut Battle, frames| {
        for _ in 0..frames {
            b.on_tick(|_, _| {});
        }
    };
    let limit = |b: &Battle| {
        assert!(b.skill_affecting(id));
        assert_eq!(b.unit(id).mode, 2, "frame {}", b.fixed_frame_cnt());
        let a = b.unit(id).modes[2].attack.as_ref().unwrap();
        let count = b.behaviour::<Count>(a, b.behaviour_index::<Count>(a).unwrap());
        count.maximum + count.addition
    };
    let activate = |b: &mut Battle| {
        assert!(b.op_trig_skill(id, false, false));
        advance(b, 60);
        b.unit_mut(id).mode = 2;
        b.tick_skill(id, crate::engine::FIXED_DELTA_TIME_FP);
    };
    advance(&mut b, 315);
    activate(&mut b);
    assert_eq!(limit(&b), 14);
    assert_eq!(b.enabled_buffs(id, "inside_t_1", By::Anyone).count(), 1);
    advance(&mut b, 210);
    assert_eq!(b.enabled_buffs(id, "inside_t_1", By::Anyone).count(), 0);
    assert_eq!(limit(&b), 14);
    let spare = node("spareShot", "CharSkillNotCountTimes", "_targetType");
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&spare, Some(&board), BUFF, &mut s));
    assert_eq!(limit(&b), 14);
    assert!(b.op_trig_skill(id, false, false));
    advance(&mut b, 60);
    assert!(!b.skill_affecting(id));
    let sp = &mut b.unit_mut(id).sp;
    sp.set(Fp::from(sp.max));
    activate(&mut b);
    assert_eq!(limit(&b), 17);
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
    let data = crate::stage::GameData::open(Path::new("data/gamedata")).unwrap();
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
    let skills = Table::new("data/gamedata/excel/skill_table.json".into());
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
fn mortis_casts_beside_a_fever_and_refuses_to_join_one() {
    let key = "env_033_fever";
    let refused = |b: &Battle| match b.game().unwrap().checked_result() {
        Err(error) => error.to_string().contains("FeverCommonBehaviour"),
        Ok(_) => false,
    };
    let (mut b, id, _) = deployed("char_4183_mortis", 1, 3);
    let max = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(max);
    assert!(b.change_fever(key, id, Some(Fp::from(449))));
    let mut full = b.clone();
    assert!(full.change_fever(key, id, Some(Fp::from(1))));
    assert!(b.cast_skill(id, false) && full.cast_skill(id, false));
    assert!(!refused(&b) && refused(&full));

    // 2A5C578: the end puts back the period and leaves nothing to wait for.
    let a = b.main_skill(id);
    for _ in 0..60 {
        b.on_tick(|_, _| {});
    }
    b.update_cooldown(&a, Fp::from(100), true, false);
    assert!(b.skill_affecting(id));
    let board = Arc::make_mut(&mut b.skill_mut(id).board);
    let duration = Fp::from_float(board.number("duration").unwrap());
    board.put("duration", V::Number(7.)); // 2A5C50C reads the row of the skill, not this.
    b.stop_affect(&a);
    b.on_tick(|_, _| {});
    let cooldown = &b.ability(&a).cooldown;
    assert!(cooldown.period == duration && cooldown.ready());

    // Someone else may start it, too.
    assert!(b.change_fever(key, id, Some(Fp::from(450))));
    assert!(b.change_fever(key, id, None));
    assert!(!refused(&b));
    b.on_tick(|_, _| {});
    assert!(refused(&b));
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
