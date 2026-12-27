//! Witnesses for the inputs before the first frame and the effects after it.
#[test]
fn wiring_playback_requires_a_final_ordered_end() {
    let player = Input::default();
    for (events, why) in [
        (vec![], "observed completion frame"),
        (vec![(2, "end"), (3, "end")], "ordered commands"),
        (vec![(3, "battle.lockvase"), (2, "end")], "ordered commands"),
    ] {
        let mut state = StoryState::cleared(STAGE);
        state.playback.insert(
            KEY.into(),
            events
                .into_iter()
                .map(|(f, n)| (f, n.into(), Blackboard::default()))
                .collect(),
        );
        let error = open(BattleInput::replay(&player, &state)).err().unwrap();
        assert!(error.to_string().contains(why), "{error}");
    }
}
use super::{side_tests::DATA, *};
use crate::stage::{BattleInput, Blackboard, BlackboardValue as Value, Input, StoryState};
const STAGE: &str = "main_00-01";
const KEY: &str = "obt/tutorial/level/main_00-01";
fn open(input: BattleInput<'_>) -> Result<Run, crate::stage::LoadError> {
    Run::load_with(&DATA.0, STAGE, &DATA.1, input)
}

#[test]
fn opening_difficulty_selects_shipped_runes_before_templates() {
    let input = Input::default();
    let state = StoryState::cleared(STAGE);
    let plan = |difficulty, diff_group| BattleInput {
        difficulty,
        diff_group,
        ..BattleInput::replay(&input, &state)
    };
    let normal = open(plan(1, 0)).unwrap();
    let hard = open(plan(1, 4)).unwrap();
    assert_eq!(hard.period, Fp::from(99999));
    assert_eq!(normal.period, Fp::from(1));
    assert_eq!(hard.stage.rules.difficulty, 2);
    assert!(
        hard.enemies[0].panel.get(crate::entity::Attribute::MaxHp)
            > normal.enemies[0].panel.get(crate::entity::Attribute::MaxHp)
    );
    for (run, life) in [(hard, 1), (normal, 20)] {
        let mut b = BattleController::new(0);
        b.start_game(Arc::new(run));
        b.on_tick(|_, _| {});
        assert_eq!(b.game().unwrap().life_point(), life);
        assert!(!b.stage().routes.batching);
    }
    let bad = open(BattleInput {
        mode: 4,
        ..plan(1, 0)
    })
    .err()
    .unwrap();
    assert!(bad.to_string().contains("input.mode 4"), "{bad}");
    assert_eq!(
        open(BattleInput {
            mode: 255,
            ..plan(2, 1)
        })
        .unwrap()
        .stage
        .rules
        .difficulty,
        2
    );
}
#[test]
fn opening_shipped_pack_changes_initial_cost_without_changing_the_replay() {
    // External rows have already been selected. Their original difficulty mask is not applied twice.
    let input = Input::default();
    let state = StoryState::cleared(STAGE);
    let file = std::path::Path::new("data/levels/obt/main/level_main_00-06.json");
    let data = crate::read::Log::load(|log| log.json(file)).unwrap();
    let plan = BattleInput {
        crisis_v2: data["runes"].as_array().unwrap(),
        ..BattleInput::replay(&input, &state)
    };
    let run = open(plan).unwrap();
    assert_eq!(run.period, Fp::from(2));
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    b.on_tick(|_, _| {});
    assert_eq!(
        (b.game().unwrap().cost(), b.game().unwrap().life_point()),
        (13, 1)
    );
    assert_eq!(
        open(BattleInput::replay(&input, &state)).unwrap().initial,
        10
    );
}

#[test]
fn opening_shipped_max_cost_is_distinct_from_the_card_ceiling() {
    let input = Input::default();
    let state = StoryState::cleared(STAGE);
    let file = std::path::Path::new("data/levels/activities/act1multi/level_act1multi_02.json");
    let data = crate::read::Log::load(|log| log.json(file)).unwrap();
    let rows = data["runes"].as_array().unwrap();
    let cap = rows.iter().find(|r| r["key"] == "cbuff_max_cost").unwrap();
    let run = open(BattleInput {
        runes: std::slice::from_ref(cap),
        ..BattleInput::replay(&input, &state)
    })
    .unwrap();
    assert_eq!((run.cap, run.cost_ceil), (30, 99));
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    b.on_tick(|_, _| {});
    assert_eq!(b.game().unwrap().player(PlayerSide::Default).max_cost, 30);
    let error = open(BattleInput {
        runes: rows,
        ..BattleInput::replay(&input, &state)
    })
    .err()
    .unwrap()
    .to_string();
    assert!(
        error.contains("envsystems/env_005_mainline12_sightsystem.json"),
        "{error}"
    );
    assert!(
        error.contains("globalbuffs/cooperate_enemy_side_shared.json"),
        "{error}"
    );
}

#[test]
fn opening_shipped_dynamic_ability_needs_its_own_asset() {
    let input = Input::default();
    let state = StoryState::cleared(STAGE);
    let file = std::path::Path::new("data/levels/activities/act10mini/level_act10mini_05.json");
    let data = crate::read::Log::load(|log| log.json(file)).unwrap();
    let error = open(BattleInput {
        runes: data["runes"].as_array().unwrap(),
        ..BattleInput::replay(&input, &state)
    })
    .err()
    .unwrap()
    .to_string();
    assert!(
        error.contains("enemy_dynamic_ability_new:invisible"),
        "{error}"
    );
}

#[test]
fn opening_story_requires_an_observed_end_only_when_it_plays() {
    let input = Input::default();
    let mut state = StoryState::cleared(STAGE);
    state.stages.insert(STAGE.into(), 1);
    let error = open(BattleInput::replay(&input, &state)).err().unwrap();
    assert!(
        error.to_string().contains(&format!("playback.{KEY}")),
        "{error}"
    );
    let mut args = Blackboard::default();
    args.put("cost", Value::Number(57.));
    state.playback.insert(
        KEY.into(),
        vec![
            (1, "battle.ensuremincost".into(), args),
            (2, "end".into(), Blackboard::default()),
        ],
    );
    let run = open(BattleInput::replay(&input, &state)).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    assert_eq!(b.game().unwrap().cost(), 10);
    for _ in 0..30 {
        b.on_tick(|_, _| {});
        if b.game().unwrap().cost() == 57 {
            break;
        }
    }
    assert_eq!(b.game().unwrap().cost(), 57);
}
#[test]
fn opening_projectile_trigger_calls_actions_then_the_delegate_snapshot() {
    use super::{
        modifier_tests::Log,
        projectile_rule_tests::{field, fire_at, says},
        projectile_tests::arrow,
    };
    use crate::entity::{Aim, ProjectileEvent};
    let shot = arrow("test", 1., 3.);
    let (mut b, a, [enemy, ..]) = field(shot.clone());
    let target = Aim::Unit(crate::engine::ObjectPtr::new(&b, enemy));
    let id = fire_at(&mut b, &a, &shot, target);
    let log = Log::default();
    let out = log.clone();
    b.register_actions(
        id,
        ProjectileEvent::Trigger,
        &says(&log, "action"),
        false,
        false,
    );
    let callback: super::projectile::ShotCallback = Arc::new(move |b, id| {
        out.say("callback".into());
        let tail = out.clone();
        b.register_shot_callback(
            id,
            ProjectileEvent::Trigger,
            Arc::new(move |_, _| tail.say("later".into())),
        );
    });
    for _ in 0..2 {
        b.register_shot_callback(id, ProjectileEvent::Trigger, callback.clone());
    }
    b.trigger_shot(id);
    assert_eq!(log.take(), "action callback callback");
    b.trigger_shot(id);
    assert_eq!(log.take(), "action callback callback later later");
}

#[test]
fn opening_global_factory_charges_by_key_and_withdraws_by_alias() {
    use crate::{
        read::{Field, Log},
        stage::effects,
    };
    use serde_json::json;
    let file = std::path::Path::new("globalbuffs/test.json");
    let mut def = json!({"$type":"Torappu.Battle.GlobalBuff","_options":super::node_tests::options(),"_sourceType":0,"_deckBuffs":[],"_buffs":[{"loadFromDB":true,"buffKey":"sluggish[inf]","blackboard":[]}]});
    let read = |def: &serde_json::Value| {
        Log::load(|log| {
            let mut effects = effects::Effects::default();
            let mut board = Blackboard::default();
            board.put("alias", Value::String("mud".into()));
            board.put("add_times", Value::Number(1.));
            let input = effects::Input {
                key: "test".into(),
                board: Some(board),
                profession: None,
                players: 0,
                selector: None,
            };
            effects.component(
                &DATA.0,
                &DATA.1,
                input,
                Field::root(log, file, def).object()?,
            )?;
            Ok(effects)
        })
    };
    let mut effects = read(&def).unwrap();
    let data = effects.globals.remove(0);
    let (mut b, spot) = super::buff_tests::crowd();
    Arc::make_mut(&mut b.running_game().run)
        .templates
        .extend(effects.templates);
    let targets = b.unit(spot).block.list.to_vec();
    let count = |b: &BattleController| {
        targets
            .iter()
            .filter(|entry| super::buff_tests::keys(b, entry.enemy).contains(&"sluggish"))
            .count()
    };
    assert_eq!(count(&b), 0);
    b.add_global(data, true);
    assert_eq!(count(&b), 1);
    use super::node_tests::{act, run};
    assert!(run(
        &mut b,
        spot,
        0,
        &[act("RemoveGlobalBuffByAlias", json!({})).says("alias", "mud")]
    ));
    assert_eq!(count(&b), 0);
    def["$type"] = json!("StrifeModeGlobalBuff");
    let g = read(&def).unwrap().globals.remove(0);
    let uid = b.add_global(g, true);
    assert_eq!(count(&b), targets.len());
    b.remove_global(uid);
    def["$type"] = json!("DynamicGlobalBuff");
    def["_initBlackboard"] = json!([]);
    def["_keysScaleWithTime"] = json!([]);
    def["_untickInWavePostDelay"] = json!(false);
    let g = read(&def).unwrap().globals.remove(0);
    let uid = b.add_global(g, true);
    b.on_tick(|_, _| {});
    assert_eq!(count(&b), targets.len());
    b.remove_global(uid);
    def["$type"] = json!("Unknown");
    assert!(read(&def).is_err());
}

#[test]
fn opening_env_manager_tracks_only_the_current_chain_projectile() {
    use super::{
        projectile_rule_tests::{field, fire_at},
        projectile_tests::arrow,
    };
    use crate::{
        entity::Aim,
        read::{Field, Log},
        stage::effects::{Effects, Env},
    };
    use serde_json::json;
    let def = json!({"_blackboard":[],"components":[{"$type":"Act56SideBattleManagerIter2","_chainLinkProjectileKey":"chain"}]});
    let env = Log::load(|log| {
        Env::read(
            (&DATA.0, &DATA.1, &mut Effects::default()),
            Field::root(log, std::path::Path::new("envsystems/chain.json"), &def),
            "chain",
            Blackboard::default(),
        )
    })
    .unwrap();
    let shot = arrow("chain", 1., 3.);
    let (mut b, a, [enemy, ..]) = field(shot.clone());
    b.load_environment(&Effects {
        env: vec![Arc::new(env)],
        ..Effects::default()
    });
    let target = Aim::Unit(crate::engine::ObjectPtr::new(&b, enemy));
    let old = fire_at(&mut b, &a, &shot, target);
    let new = fire_at(&mut b, &a, &shot, target);
    assert!(b.shot(old).stopped);
    assert!(!b.shot(new).stopped);
    b.stop_shot(new);
    assert!(b.shot(new).stopped);
    b.remove_env("chain");
    assert!(b.env_board("chain").is_none());
}

#[test]
fn opening_circuit_coalesces_entries_for_each_object_until_fixed_resume() {
    use super::{
        buff_tests::crowd,
        modifier_tests::{Log, does},
    };
    use crate::engine::BuffEvent::{EnterMagiccircuit, LeaveMagiccircuit};
    let (mut b, spot) = crowd();
    let enemy = b.unit(spot).block.list[0].enemy;
    let log = Log::default();
    for (id, event, label) in [
        (spot, EnterMagiccircuit, "+"),
        (spot, LeaveMagiccircuit, "-"),
        (enemy, LeaveMagiccircuit, "enemy-"),
    ] {
        let out = log.clone();
        does(&mut b, id, event, move |_, _| out.say(label.into()));
    }
    use super::node_tests::{act, run};
    let register = || {
        act(
            "RegisterMagicCircuitRoute",
            serde_json::json!({"_targetType":"TARGET"}),
        )
    };
    let unregister = || {
        act(
            "UnregisterMagicCircuitRoute",
            serde_json::json!({"_targetType":"TARGET"}),
        )
    };
    assert!(run(&mut b, spot, 0, &[register(), unregister()]));
    b.magic_edge(enemy, false);
    b.magic_edge(enemy, false);
    assert_eq!(log.take(), "");
    b.on_tick(|_, _| {});
    assert_eq!(log.take(), "enemy-");
    assert!(run(
        &mut b,
        spot,
        0,
        &[
            register(),
            register(),
            act("RefreshMagicCircuitRoute", serde_json::json!({}))
        ]
    ));
    b.on_tick(|_, _| {});
    assert_eq!(log.take(), "+");
    assert!(run(&mut b, spot, 0, &[unregister()]));
    b.on_tick(|_, _| {});
    assert!(log.take().contains('-'));
}

#[test]
fn opening_dialog_frames_ignore_user_time_until_the_observed_end() {
    let input = Input::default();
    let mut state = StoryState::cleared(STAGE);
    state
        .playback
        .insert(KEY.into(), vec![(2, "end".into(), Blackboard::default())]);
    let run = open(BattleInput {
        auto_replay: false,
        ..BattleInput::replay(&input, &state)
    })
    .unwrap();
    use super::node_tests::act;
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    let mut snapshot = b.snapshot();
    let signal = act(
        "RaiseDialogue",
        serde_json::json!({"_isAppearDialog":false,"_doNotCheckSource":true}),
    )
    .says("dialogue_config_signal_key", KEY);
    assert!(super::node_tests::run_as(
        &mut b,
        &[signal],
        crate::engine::action::BUFF,
        &mut snapshot
    ));
    b.on_tick(|_, _| {});
    assert!(b.dialog_playing());
    let start = b.user_fixed_play_time().0;
    for _ in 0..2 {
        b.on_tick(|_, _| {});
        assert_eq!(b.user_fixed_play_time().0, start);
    }
    assert!(!b.dialog_playing());
    b.on_tick(|_, _| {});
    assert!(b.user_fixed_play_time().0 > start);
}

#[test]
fn opening_deadline_needs_a_manager_and_its_own_clock_gate() {
    use crate::{
        read::{Field, Log},
        stage::effects::{Effects, Env},
    };
    use serde_json::json;
    let input = Input::default();
    let state = StoryState::cleared(STAGE);
    let mut run = open(BattleInput::replay(&input, &state)).unwrap();
    run.stage.rules.max_time = 0.01;
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    b.on_tick(|_, _| {});
    assert!(b.game().unwrap().result().is_none());
    let read = |ty: &str| {
        Log::load(|log| {
            let def = json!({"_blackboard":[],"components":[{"$type":ty}]});
            Env::read(
                (&DATA.0, &DATA.1, &mut Effects::default()),
                Field::root(
                    log,
                    std::path::Path::new("envsystems/env_v066_mainline16_ctrl.json"),
                    &def,
                ),
                "clock",
                Blackboard::default(),
            )
        })
    };
    assert!(read("Unregistered").is_err());
    let def = read("Mainline16Manager").unwrap();
    b.load_environment(&Effects {
        env: vec![Arc::new(def)],
        ..Effects::default()
    });
    b.on_tick(|_, _| {});
    assert!(b.game().unwrap().result().is_none());
    let board = b.env_board("clock").unwrap().clone();
    b.write(Some(&board), "is_record_time", Value::Number(1.));
    b.on_tick(|_, _| {});
    assert!(!b.is_playing());
}

#[test]
fn opening_shipped_reed_reads_three_timers_and_three_grant_lists() {
    let tile = DATA.1.tile("tile_reed").unwrap().as_ref().unwrap();
    let grants = tile.grants.as_ref().unwrap();
    assert_eq!(
        grants.reed.as_ref().unwrap().each_ref().map(String::as_str),
        ["ignite_duration", "extinct_duration", "cooldown_duration"]
    );
    assert_eq!(
        grants.groups.iter().map(Vec::len).collect::<Vec<_>>(),
        [0, 1, 1, 1]
    );
}

#[test]
fn opening_vase_keeps_omitted_flags_until_the_real_end() {
    use crate::{
        read::{Field, Log},
        stage::effects::Env,
    };
    let input = Input::default();
    let mut state = StoryState::cleared(STAGE);
    state.stages.insert(STAGE.into(), 0);
    let flag = |name| {
        let mut b = Blackboard::default();
        b.put(name, Value::Number(1.));
        b
    };
    state.playback.insert(
        KEY.into(),
        vec![
            (0, "Battle.LockVase".into(), flag("lockVaseClick")),
            (1, "BATTLE.LOCKVASE".into(), flag("lockCountDown")),
            (2, "end".into(), Blackboard::default()),
        ],
    );
    let mut run = open(BattleInput::replay(&input, &state)).unwrap();
    let env = Log::load(|log| {
        let def = serde_json::json!({"_blackboard":[],"components":[{"$type":"Act1VaseManager"}]});
        Env::read(
            (
                &DATA.0,
                &DATA.1,
                &mut crate::stage::effects::Effects::default(),
            ),
            Field::root(
                log,
                std::path::Path::new("envsystems/env_042_act1vase.json"),
                &def,
            ),
            "vase",
            Blackboard::default(),
        )
    })
    .unwrap();
    Arc::get_mut(&mut run.stage.effects)
        .unwrap()
        .env
        .push(Arc::new(env));
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    let flags = |b: &BattleController| {
        ["lockVaseClick", "lockCountDown"].map(|key| b.board(b.env_board("vase")).truth(key))
    };
    super::side_tests::advance_until(&mut b, |b| flags(b)[0] == Some(true));
    assert_eq!(flags(&b), [Some(true), None]);
    b.on_tick(|_, _| {});
    assert_eq!(flags(&b), [Some(true); 2]);
    b.on_tick(|_, _| {});
    assert_eq!(flags(&b), [Some(false); 2]);
}

#[test]
fn opening_dialog_npc_uses_the_alias_and_releases_the_target_at_end() {
    let input = Input::default();
    let mut state = StoryState::cleared(STAGE);
    let mut board = Blackboard::default();
    board.put("enemyId", Value::String("enemy_1007_slime".into()));
    board.put("enemyAliasId", Value::String("guest".into()));
    for (k, v) in [("x", 8.), ("y", 2.), ("endRow", 3.), ("endCol", 0.)] {
        board.put(k, Value::Number(v));
    }
    state.playback.insert(
        KEY.into(),
        vec![
            (0, "summonenemy".into(), board),
            (2, "end".into(), Blackboard::default()),
        ],
    );
    let run = open(BattleInput {
        auto_replay: false,
        ..BattleInput::replay(&input, &state)
    })
    .unwrap();
    let mut b = BattleController::new(0);
    b.start_game(Arc::new(run));
    assert!(b.start_dialog(KEY.into()));
    let (id, enemy) = b.enemies().find(|(_, e)| &*e.level_key == "guest").unwrap();
    assert!(enemy.dialog && enemy.unharmful);
    assert_eq!(enemy.prefab_key(), "enemy_1007_slime");
    for _ in 0..2 {
        b.on_tick(|_, _| {});
    }
    assert!(!b.enemy(id).dialog);
}

#[test]
fn opening_fire_rain_creates_on_start_and_promotes_the_next_valid_skill() {
    use super::{
        deploy::Direct,
        node_tests::{act, run},
    };
    use crate::{
        entity::SkillEvent,
        parts::{SKILL_BEHAVIOURS, skill::BehaviourReader},
        read::{Field, Log},
        stage::{
            GridPosition,
            effects::{Env, FIRE_RAIN},
        },
    };
    use serde_json::json;
    let (mut b, first) = super::skill_component_tests::charged();
    let second = b
        .create_runtime_instance(
            b.character(first).data,
            GridPosition { row: 2, col: 3 },
            1,
            PlayerSide::Default,
            Direct {
                force: true,
                ..Default::default()
            },
        )
        .unwrap();
    let manager = Log::load(|log| {
        let def = json!({"_blackboard":[],"components":[{"$type":"OxiFireRainSlotManager"}]});
        Env::read(
            (
                &DATA.0,
                &DATA.1,
                &mut crate::stage::effects::Effects::default(),
            ),
            Field::root(
                log,
                std::path::Path::new("envsystems/env_051_oxi_fire_rain_slot.json"),
                &def,
            ),
            FIRE_RAIN,
            Blackboard::default(),
        )
    })
    .unwrap();
    Arc::make_mut(&mut b.running_game().stage.effects)
        .on_demand
        .insert(FIRE_RAIN.into(), Arc::new(manager));
    let BehaviourReader::Plain(read) =
        crate::parts::find(SKILL_BEHAVIOURS, "OxiFireRainSlotBehaviour").unwrap()
    else {
        panic!()
    };
    let part = super::search_tests::part(&json!({}), read);
    let check =
        |b: &mut BattleController, id| run(b, id, 0, &[act("CheckOxiFireRainSlot", json!({}))]);
    assert!(!check(&mut b, first));
    assert!(b.env_board(FIRE_RAIN).is_none());
    for id in [first, second] {
        b.skill_mut(id)
            .behaviours
            .push((part.clone(), Default::default()));
        b.skill_mut(id).state.locked_progress = Some(Fp::from(1));
        b.skill_event(id, SkillEvent::Start);
    }
    assert!(check(&mut b, first));
    assert!(!check(&mut b, second));
    b.skill_event(first, SkillEvent::Failed);
    assert!(check(&mut b, first));
    b.skill_mut(first).state.locked_progress = Some(Fp::from(0));
    b.on_tick(|_, _| {});
    assert!(check(&mut b, second));
    b.skill_event(second, SkillEvent::End);
    assert!(!check(&mut b, second));
}

#[test]
fn opening_fever_validator_never_creates_the_manager_even_when_inverted() {
    use super::{
        node_tests::{act, options, run},
        search_tests::part,
    };
    use crate::{
        read::{Field, Log},
        stage::effects::Env,
    };
    use serde_json::json;
    let (mut b, id) = super::skill_component_tests::charged();
    let key = "env_033_fever";
    let class = crate::parts::find(crate::parts::VALIDATORS, "FeverValidator").unwrap();
    let test = |invert: bool| {
        part(
            &json!({"_targetOptions":options(),"_feverKey":key,"_invertResult":invert}),
            class,
        )
        .class
    };
    let (yes, no) = (test(false), test(true));
    let manager=Log::load(|log|{
        let def=json!({"_blackboard":[],"components":[{"$type":"FeverSystemManager","_feverSteps":[],"_feverCharacterJoinEvent":"join","_feverCharacterLeaveEvent":"leave","_feverStartEvent":"start"}]});
        Env::read((&DATA.0,&DATA.1,&mut crate::stage::effects::Effects::default()),Field::root(log,std::path::Path::new("envsystems/env_033_fever.json"),&def),key,Blackboard::default())
    }).unwrap();
    Arc::make_mut(&mut b.running_game().stage.effects)
        .on_demand
        .insert(key.into(), Arc::new(manager));
    assert!(!yes.validates(&b, id) && !no.validates(&b, id));
    assert!(b.env_board(key).is_none());
    let ask = |kind| act(kind, json!({"_feverKey":key}));
    assert!(!run(&mut b, id, 0, &[ask("IsFeverFull")]));
    assert!(no.validates(&b, id));
    assert!(run(
        &mut b,
        id,
        0,
        &[
            ask("AddFeverBySourceIfNotFull").with("cnt", 450.),
            ask("IsFeverFull")
        ]
    ));
    assert!(yes.validates(&b, id));
    assert!(run(
        &mut b,
        id,
        0,
        &[
            act(
                "TryActiveFeverIfFull",
                json!({"_feverKey":key,"_sourceType":"TARGET"}),
            ),
            ask("IsInFever")
        ]
    ));
    assert_eq!(b.fever(key), Some((false, true)));
    assert!(yes.validates(&b, id));
    b.tick_environment(Fp::from(20));
    assert!(yes.validates(&b, id));
    b.tick_environment(Fp::from(1));
    assert!(no.validates(&b, id));
}

#[test]
fn opening_nodes_share_only_the_selected_global_channel() {
    use super::node_tests::{act, refused, run};
    use serde_json::json;
    let (mut b, id) = super::buff_tests::crowd();
    let set = act(
        "AddGlobalBlackboard",
        json!({"_channel":"LEVEL","_blackboardKey":"sum","_bbKeyFormBb":"","_addString":false,"_value":2.,"_valueStr":"","_valueBlackboardKey":"","_overwrite":false}),
    );
    assert_eq!(
        refused(set.clone().but("_channel", json!("NONE"))).0,
        "_channel"
    );
    let copy = act(
        "AssignGlobalBlackboardToBlackboard",
        json!({"_channel":"LEVEL","_globalblackboardKey":"sum","_globalBbKeyFormBb":"","_blackboardKey":"local","_assignString":false}),
    );
    let equal = act(
        "FilterByGlobalBlackboard",
        json!({"_channel":"LEVEL","_blackboardKey":"sum","_bbKeyFormBb":"","_condType":"EQUALS","_valueToCompare":-1.,"_valueKey":"local"}),
    );
    assert!(run(&mut b, id, 0, &[set.clone(), set, copy, equal]));
    let global = b.global_board(2);
    assert_eq!(b.board(Some(&global)).int("sum"), Some(4));
    let remove = act(
        "RemoveGlobalBlackboard",
        json!({"_channel":"LEVEL","_blackboardKey":"sum"}),
    );
    let tag = act("SetRuntimeMapTag", json!({"_tag":"delta","_isSet":true}));
    let find = act(
        "CheckConatinsMapTags",
        json!({"_mapTags":["absent","delta"]}),
    );
    let mode = act("FilterGameMode", json!({"_gameModeType":"DEFAULT"}));
    assert!(run(&mut b, id, 0, &[remove, mode, tag, find]));
    assert_eq!(b.board(Some(&global)).int("sum"), None);
    for key in [
        "HalfIdleLhportCheckAbleToSummonShip",
        "HalfIdlePortTrySummonShip",
    ] {
        let check = act(
            key,
            json!({"_sourceType":"TARGET","_envSystemKey":"absent"}),
        );
        assert!(!run(&mut b, id, 0, &[check]));
    }
}

#[test]
fn opening_tag_checkers_distinguish_mode_metadata_from_live_tags() {
    use super::search_tests::part;
    use crate::parts::ability::read::{game_tag, map_tags};
    use serde_json::json;
    let (mut b, id) = super::skill_component_tests::charged();
    let a = b.main_skill(id);
    let map = part(&json!({"_oneOfTags":["new"]}), |o| map_tags(o));
    let game = part(&json!({"_checkRoguelikeMode":true}), |o| game_tag(o));
    assert!(!map.initial(&b, &a) && !game.initial(&b, &a));
    b.set_map_tag("new", true);
    b.running_game().stage.rules.game_tag = Some("roguelike".into());
    assert_eq!(map.tick(&mut b, &a, Fp::from(1)), Some(true));
    assert!(game.initial(&b, &a));
    assert_eq!(game.tick(&mut b, &a, Fp::from(1)), None);
}

#[test]
fn opening_projectile_mark_is_removed_only_by_the_shot_that_acquired_it() {
    use super::{
        projectile_rule_tests::{field, fire_at},
        projectile_tests::arrow,
        search_tests::part,
    };
    use crate::{entity::Aim, stage::GridPosition};
    let mark = part(&serde_json::json!({"_mask":2}), |r| {
        crate::parts::projectile::read::tile_mark(r)
    });
    let mut shot = arrow("mark", 1., 3.);
    Arc::get_mut(&mut shot).unwrap().parts.push(mark);
    let (mut b, a, _) = field(shot.clone());
    let g = GridPosition { row: 2, col: 3 };
    let first = fire_at(&mut b, &a, &shot, Aim::Tile(g));
    let second = fire_at(&mut b, &a, &shot, Aim::Tile(g));
    assert!(b.tile_marked(g, 2));
    b.stop_shot(second);
    assert!(b.tile_marked(g, 2));
    b.stop_shot(first);
    assert!(!b.tile_marked(g, 2));
}

#[test]
fn opening_runtime_board_is_local_even_after_cloning() {
    let mut b = BattleController::new(0);
    let key = "spot";
    b.set_map_tag(key, true);
    let mut second = b.clone();
    second.set_map_tag(key, false);
    assert!(b.contains_map_tag(&[key.into()]));
    assert!(!second.contains_map_tag(&[key.into()]));
    for i in [0, 1, 3, 4, 5, 6] {
        let board = b.global_board(i);
        assert_eq!(b.board(Some(&board)).int(key), None);
    }
}
