use super::*;
use crate::engine::{
    Arg,
    battle::{
        ability_tests,
        side_tests::{DATA, start},
    },
    scheduler::MAIN,
};
use crate::stage::{
    BattleInput, Run, StoryState,
    prefab::shipped::{LEVEL_INPUTS, late_opera},
    schedule::{Action, Fragment},
};
use serde_json::json;
const KEY: &str = "env_016_common_summon_branch";
fn level() -> Run {
    let mut player = ability_tests::input(&[("char_284_spot", 300, (2, 2), 1)]);
    player.operations.clear();
    let story = StoryState::cleared("main_00-01");
    let runes = [
        json!({"key":"env_system_new","blackboard":[{"key":"key","valueStr":KEY},{"key":"branchId","valueStr":"pop"}]}),
    ];
    Run::load_with(
        &DATA.0,
        "main_00-01",
        &LEVEL_INPUTS,
        BattleInput {
            runes: &runes,
            ..BattleInput::replay(&player, &story)
        },
    )
    .unwrap()
}
#[test]
fn wiring_shipped_environment_reuse_invalidates_the_old_handle() {
    let mut r = level();
    let fx = Arc::make_mut(&mut r.stage.effects);
    let def = fx.env.remove(0);
    fx.on_demand.insert(KEY.into(), def);
    let mut b = start(r);
    assert!(b.env(KEY).is_none());
    b.ensure_environment(KEY);
    let uid = b.env(KEY).unwrap().uid;
    assert_eq!(b.board(b.env_board(KEY)).text("branchId"), Some("pop"));
    let c = b.clone();
    b.remove_env(KEY);
    b.ensure_environment(KEY);
    assert!(b.environment(uid).is_none());
    assert!(c.environment(uid).is_some());
    assert_ne!(uid, b.env(KEY).unwrap().uid);
}
#[test]
fn wiring_shipped_environment_runs_global_actions_on_the_system_board() {
    let mut r = level();
    let key = "env_019_sandbox_1_xbaarm";
    let file = std::path::Path::new("tests/level_inputs/envsystems/env_019_sandbox_1_xbaarm.json");
    let effects = Arc::make_mut(&mut r.stage.effects);
    let mut bb = Blackboard::default();
    bb.put("multiplier", crate::engine::BlackboardValue::Number(3.));
    let env = crate::read::Log::load(|log| {
        let v = log.json(file)?;
        Env::read(
            (&DATA.0, &LEVEL_INPUTS, effects),
            crate::read::Field::root(log, file, &v),
            key,
            bb,
        )
    })
    .unwrap();
    effects.env.push(Arc::new(env));
    let mut b = start(r);
    let channel = b.global_board(2);
    assert_eq!(b.board(Some(&channel)).int("multiplier"), Some(3));
    b.remove_env(key);
    b.emit(BattleEvent::Playing, None, Arg::Nothing);
    assert_eq!(b.board(Some(&channel)).int("multiplier"), Some(3));
}
#[test]
fn wiring_shipped_environment_dispatches_the_registered_branch() {
    let mut r = level();
    r.stage.branches.insert(
        "pop".into(),
        vec![Fragment {
            pre_delay: 0.,
            actions: vec![],
        }],
    );
    let mut b = start(r);
    b.emit(BattleEvent::Playing, None, Arg::Nothing);
    assert!(!b.scheduler(MAIN).branch_ready("pop", false));
}
#[test]
fn wiring_opera_unlocks_before_the_delayed_node_reads_current_parameters() {
    let mut r = level();
    r.stage.operas = late_opera();
    let mut b = start(r);
    let mut action = |key: &str| {
        b.new_action(Action {
            key: Some(key.into()),
            action_type: 7,
            ..Default::default()
        })
    };
    let a = action("A");
    let unknown = action("B");
    b.scheduler_mut(MAIN).allow_summon = true;
    b.play_opera(&a);
    b.play_opera(&unknown);
    assert!(b.scheduler(MAIN).allow_summon);
    for n in 1..=4 {
        b.on_tick(|_, _| {});
        assert_eq!(b.scheduler(MAIN).allow_summon, n >= 3);
    }
    b.play_opera(&a);
    b.on_tick(|_, _| {});
    assert!(!b.scheduler(MAIN).allow_summon);
}
