use super::*;
use crate::engine::battle::{
    ability_tests, buff_tests,
    side_tests::{DATA, advance_until, start},
};
use crate::engine::scheduler::MAIN;
use crate::stage::{
    BattleInput, Run, StoryState,
    prefab::shipped::{LEVEL_INPUTS, late_opera},
    schedule::{Action, Fragment},
};
use serde_json::json;
const KEY: &str = "bindings";
fn level() -> Run {
    let player = ability_tests::input(&[
        ("char_284_spot", 300, (2, 2), 1),
        ("char_500_noirc", 640, (2, 3), 1),
    ]);
    let story = StoryState::cleared("main_00-01");
    let runes = [
        json!({"key":"env_system_new","blackboard":[{"key":"key","valueStr":KEY},{"key":"initial","value":5}]}),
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
fn wiring_environment_switch_and_numeric_tile_edges() {
    let mut b = start(level());
    let grid = Grid { row: 2, col: 2 };
    let uid = b.env(KEY).unwrap().uid;
    let time = Fp::from_float(0.5);
    for _ in 0..2 {
        b.mark_environment_tile(KEY, grid, 1, time);
    }
    b.tick_environment(time);
    assert_eq!(b.env(KEY).unwrap().bindings.marks[&(2, 2)].previous, 2);
    assert!(!b.tile_marked(grid, 2));
    b.tick_environment(time);
    assert!(b.env(KEY).unwrap().bindings.marks.is_empty());
    b.set_rune_runtime_enabled(false, &|_| false);
    assert_eq!(b.env(KEY).unwrap().uid, uid);
    b.set_rune_runtime_enabled(false, &|bb| bb.text("key") == Some(KEY));
    assert!(b.env(KEY).is_none());
    b.set_rune_runtime_enabled(true, &|_| true);
    b.set_rune_runtime_enabled(true, &|_| true);
    assert_eq!(b.env(KEY).unwrap().uid, uid + 1);
    assert_eq!(b.board(b.env_board(KEY)).int("initial"), Some(5));
}
#[test]
fn wiring_trigger_node_loads_the_environment_and_reads_the_board_result() {
    use crate::engine::battle::node_tests::{act, run};
    let mut b = start(level());
    advance_until(&mut b, |b| b.operators().next().is_some());
    let id = b.operators().next().unwrap().0;
    for (n, result) in [(0., false), (1., true)] {
        let event=act("TriggerEnvSystem",json!({"_envKey":KEY,"_target":"TARGET","_tryRuntimeLoad":false,"_triggerWithEvent":true,"_eventName":"skill_2_explode","_triggerWithBlackboard":true,"_readResultFromBlackboard":true})).with("value",n);
        assert_eq!(run(&mut b, id, 0, &[event]), result);
    }
}
#[test]
fn wiring_stone_birth_counts_a_continuous_line_and_ship_uses_end_port() {
    let mut run = level();
    for d in &mut run.squad {
        d.tags.push("LHPORT".into());
        d.member.skill = 1;
        d.member.character = "char_284_spot".into();
    }
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let from = b.bottom(Grid { row: 2, col: 2 }).unwrap();
    let mut bb = Blackboard::default();
    for k in ["row", "col"] {
        bb.put(k, crate::engine::BlackboardValue::Number(2.));
    }
    let board = b.boards.insert(bb);
    b.trigger_unit_env(KEY, Some("skill_2_explode"), from, Some(&board));
    let bb = b.board(Some(&board));
    assert_eq!(
        (bb.int("is_row"), bb.int("is_col"), bb.int("cnt")),
        (Some(2), Some(0), Some(2))
    );
    assert!(b.port_ship(KEY, from, false));
    let count = b.enemies().count();
    assert!(b.port_ship(KEY, from, true));
    assert_eq!(b.enemies().count(), count + 1);
    assert!(
        b.enemies()
            .any(|(id, _)| buff_tests::keys(&b, id).contains(&"sluggish"))
    );
    b.withdraw(from, false, true, true);
    assert_eq!(b.env(KEY).unwrap().bindings.stones.len(), 1);
}
#[test]
fn wiring_opera_unlocks_before_the_delayed_node_reads_current_parameters() {
    let mut run = level();
    run.stage.operas = late_opera();
    run.stage.branches.insert(
        "pop".into(),
        vec![Fragment {
            pre_delay: 0.,
            actions: vec![],
        }],
    );
    let mut b = start(run);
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
    for n in 1..=9 {
        b.on_tick(|_, _| {});
        assert_eq!(b.scheduler(MAIN).allow_summon, n >= 3);
        if n == 4 {
            b.play_opera(&unknown);
        }
        assert_eq!(
            b.scheduler(MAIN).branch_ready("pop", false),
            n < 9,
            "frame {n}"
        );
    }
}
