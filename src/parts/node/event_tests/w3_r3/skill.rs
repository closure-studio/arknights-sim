use super::*;
use std::sync::Arc;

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
    Arc::make_mut(&mut b.skill_mut(id).board).put("duration", V::Number(15.));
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
    let (mut b, id, mut s) = values::with_skill();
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
