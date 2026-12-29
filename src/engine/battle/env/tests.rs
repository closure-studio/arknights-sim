use super::*;
use crate::engine::{
    Arg,
    battle::{
        ability_tests,
        side_tests::{DATA, advance_until, start},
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
    let effects = Arc::make_mut(&mut r.stage.effects);
    let mut bb = Blackboard::default();
    bb.put("multiplier", crate::engine::BlackboardValue::Number(3.));
    let env =
        crate::read::Log::load(|log| Env::read((&DATA.0, &LEVEL_INPUTS, effects), log, key, bb))
            .unwrap();
    effects.env.push(Arc::new(env));
    let mut b = start(r);
    let channel = b.global_board(2);
    assert_eq!(b.board(Some(&channel)).int("multiplier"), Some(3));
    b.remove_env(key);
    b.emit(BattleEvent::Playing, None, Arg::Nothing);
    assert_eq!(b.board(Some(&channel)).int("multiplier"), Some(3));
}

fn tile_battle(mut r: Run, key: &str) -> (B, u32) {
    let p = crate::stage::prefab::shipped::tile_buff_only(key);
    let fx = Arc::make_mut(&mut r.stage.effects);
    let env =
        crate::read::Log::load(|log| Env::read((&DATA.0, &p, fx), log, key, Blackboard::default()))
            .unwrap();
    fx.env.push(Arc::new(env));
    r.templates.extend(fx.templates.clone());
    let b = start(r);
    let uid = b.env(key).unwrap().uid;
    (b, uid)
}

fn buff_tile() -> (B, Grid, u32) {
    let (mut b, uid) = tile_battle(ability_tests::load("main_00-01", &[]), "env_026_act41side");
    advance_until(&mut b, |b| b.enemies().count() >= 3);
    let g = Grid { row: 1, col: 2 };
    let change = Change {
        name: "in_sight",
        tile: Some(g),
        ..Default::default()
    };
    b.change_env(uid, change);
    (b, g, uid)
}

#[test]
fn a_character_receives_the_tile_buff_again_when_the_occupant_changes() {
    use crate::engine::battle::{
        skill_tests::{only, run_to},
        talent_tests::keyed,
    };
    use crate::trace::Event;
    let r = ability_tests::load("main_00-01", &[("char_284_spot", 300, (2, 2), 1)]);
    let (mut b, uid) = tile_battle(r, "env_048_act55side_trench");
    b.change_env(
        uid,
        Change {
            name: "connected_trench_buff_attach",
            tile: Some(Grid { row: 2, col: 2 }),
            ..Default::default()
        },
    );
    run_to(&mut b, 306);
    let id = only(&b);
    let target = b.instance_uid(id);
    let buffs: Vec<_> = b
        .trace()
        .unwrap()
        .iter()
        .filter_map(|row| match &row.event {
            Event::BuffNew { uid, buff, key, .. }
                if *uid == target && key == "act55side_trench_connected" =>
            {
                Some((row.frame, *buff))
            }
            _ => None,
        })
        .collect();
    assert_eq!(buffs.len(), 2);
    assert_eq!([buffs[0].0, buffs[1].0], [300, 300]);
    assert_ne!(buffs[0].1, buffs[1].1);
    assert_eq!(keyed(&b, id, "act55side_trench_connected"), [buffs[1].1]);
}

#[test]
fn a_departure_during_a_tile_recheck_invalidates_the_enumerator() {
    use crate::engine::UnitEvent;
    let (mut b, g, uid) = buff_tile();
    let id = b.enemies().next().unwrap().0;
    let side = b.unit(id).side;
    b.switch_side(id, crate::entity::BattleSide::Ally);
    b.set_position(id, g.center());
    b.update_current_tile(id, false);
    b.switch_side(id, side);
    let leave: Listener = Arc::new(move |b, _| {
        b.set_position(id, Grid { row: 1, col: 3 }.center());
        b.update_current_tile(id, false);
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::BuffStart, true, &leave);
    for _ in 0..3 {
        b.tick_environment(b.delta_play_time_fp());
    }
    b.assert_enumeration_error("TargetOnTileListener.OnTick", uid);
}

#[test]
fn wiring_tile_buff_rechecks_in_reused_slot_order() {
    use crate::entity::BattleSide;
    use crate::trace::Event;
    let (mut b, g, _) = buff_tile();
    let [one, two, three] = {
        let mut ids = b.enemies();
        std::array::from_fn(|_| ids.next().unwrap().0)
    };
    let mut cross = |id, tile: Grid| {
        b.set_position(id, tile.center());
        b.update_current_tile(id, false);
    };
    cross(one, g);
    cross(two, g);
    cross(one, Grid { row: 1, col: 3 });
    cross(three, g);
    let at = b.trace().unwrap().len();
    // The first pass leaves both eligible. Only the second should withdraw their buffs.
    for _ in 0..3 {
        b.tick_environment(b.delta_play_time_fp());
    }
    for id in [two, three] {
        b.switch_side(id, BattleSide::Ally);
    }
    for _ in 0..3 {
        b.tick_environment(b.delta_play_time_fp());
    }
    let off: Vec<_> = b.trace().unwrap()[at..]
        .iter()
        .filter_map(|r| match r.event {
            Event::BuffOff { uid, .. } => Some(uid),
            _ => None,
        })
        .collect();
    assert_eq!(off, [three, two].map(|id| b.instance_uid(id)));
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
