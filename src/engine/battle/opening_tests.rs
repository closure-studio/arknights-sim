//! Witnesses for the inputs before the first frame and the effects after it.
#[test]
fn wiring_playback_requires_a_final_ordered_end() {
    let player = Input::default();
    for (events, why) in [
        (vec![], "observed completion frame"),
        (vec![(2, "end"), (3, "end")], "ordered commands"),
        (
            vec![(3, "battle.lockfunction"), (2, "end")],
            "ordered commands",
        ),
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
mod signals;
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
fn a_rune_creates_one_charge_for_an_enemy_without_sp_data() {
    use super::ability_tests::SLIME;
    use super::side_tests::{advance_until, find, start};
    let run = open(BattleInput {
        runes: &[serde_json::json!({
            "key": "enemy_skill_sp_max_init_add",
            "blackboard": [{"key":"max_sp","value":5}, {"key":"init_sp","value":2}]
        })],
        ..BattleInput::replay(&Input::default(), &StoryState::cleared(STAGE))
    })
    .unwrap();
    let mut b = start(run);
    advance_until(&mut b, |b| find(b, SLIME).is_some());
    let id = find(&b, SLIME).unwrap();
    let sp = &b.unit(id).sp;
    assert_eq!((sp.max, sp.value(), sp.kinds), (5, Fp::from(2), 0));
    assert_eq!(b.enemy(id).data.sp.as_ref().unwrap().increment, 1.);
}

#[test]
fn the_deck_offset_precedes_both_character_limit_bounds() {
    use serde_json::json;
    // The level starts at 8. The final case crosses i32::MAX with exact binary32 inputs.
    let cases = [
        (0, -1),
        (99, 1),
        (-1, 2),
        (100, -2),
        (8, 1),
        (128, 2_147_483_520),
    ];
    let actual = cases.map(|(base, offset)| {
        let rune =
            |key: &str, value| json!({"key":key,"blackboard":[{"key":"value","value":value}]});
        let run = open(BattleInput {
            runes: &[
                rune("global_placable_char_num_add", base - 8),
                rune("global_deck_placeable_char_num_add", offset),
            ],
            ..BattleInput::replay(&Input::default(), &StoryState::cleared(STAGE))
        })
        .unwrap();
        let b = side_tests::start(run);
        let side = PlayerSide::Default;
        (b.game().unwrap().player(side).limit, b.remaining(side))
    });
    assert_eq!(actual, [0, 99, 1, 98, 9, 0].map(|n| (n, n)));
}

#[test]
fn a_deck_talent_adds_to_the_unclamped_initial_cost() {
    let mut input = ability_tests::input(&[("char_102_texas", 1, (2, 6), 0)]);
    input.operations.clear();
    input.squad[0].phase = 2;
    let cost = |changes: &[i32]| {
        let runes: Vec<_> = changes
            .iter()
            .map(|n| {
                serde_json::json!({
                    "key":"global_initial_cost_add", "blackboard":[{"key":"cost","value":n}]
                })
            })
            .collect();
        let run = open(BattleInput {
            runes: &runes,
            ..BattleInput::replay(&input, &StoryState::cleared(STAGE))
        })
        .unwrap();
        (run.initial, side_tests::start(run).game().unwrap().cost())
    };
    // Texas adds two. Two exact binary32 deltas bring the last opening to i32::MAX.
    assert_eq!(
        [
            cost(&[-11]),
            cost(&[]),
            cost(&[88]),
            cost(&[2_147_483_520, 117]),
        ],
        [(-1, 1), (10, 12), (98, 99), (i32::MAX, 0)]
    );
}

#[test]
fn a_partial_post_cost_rune_keeps_the_other_field() {
    use serde_json::json;
    let mut input = ability_tests::input(&[(ability_tests::SPOT, 1, (2, 6), 0)]);
    input.operations.clear();
    let rune = |board: serde_json::Value| json!({"key":"global_deploy_cost_post_delta", "blackboard":board});
    let base = rune(json!([{"key":"value","value":-8}, {"key":"min_cost","value":6}]));
    let apply = |key: &str, value: i32| {
        let partial = rune(json!([{"key":key,"value":value}]));
        let run = open(BattleInput {
            // Equal priorities are inserted before their peers: the full row runs first.
            runes: &[partial, base.clone()],
            ..BattleInput::replay(&input, &StoryState::cleared(STAGE))
        })
        .unwrap();
        let mut b = side_tests::start(run);
        let card = b.find_card(PlayerSide::Default, 1).unwrap();
        b.post_delta(card, None, 0, true);
        let game = b.game().unwrap();
        (
            game.players.deploy_delta,
            game.players.deploy_min,
            game.cost(),
        )
    };
    assert_eq!(
        [
            apply("value", -5),
            apply("min_cost", 7),
            apply("value", 0),
            apply("min_cost", 0),
        ],
        [(-5, 6, 6), (-8, 7, 7), (0, 6, 10), (-8, 0, 2)]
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
    assert!(!error.contains("EnvTileInfoMaker"), "{error}");
    assert!(!error.contains("IsCharacterOrTokenOrTrap"), "{error}");
    assert!(
        error.ends_with("no part is registered for CoopAddEnemyKeyToSideSharedEnemy"),
        "{error}"
    );
}

#[test]
fn opening_shipped_dynamic_ability_binds_from_the_manifest() {
    let input = Input::default();
    let state = StoryState::cleared(STAGE);
    let file = std::path::Path::new("data/levels/activities/act10mini/level_act10mini_05.json");
    let data = crate::read::Log::load(|log| log.json(file)).unwrap();
    open(BattleInput {
        runes: data["runes"].as_array().unwrap(),
        ..BattleInput::replay(&input, &state)
    })
    .unwrap();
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
    let file = std::path::Path::new("GlobalBuff");
    let def = json!({"_options":super::node_tests::options(),"_sourceType":0,"_deckBuffs":[],"_buffs":[{"loadFromDB":true,"buffKey":"sluggish[inf]","blackboard":[]}]});
    let read = |class: &str| {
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
                class,
                Field::root(log, file, &def).object()?,
            )?;
            Ok(effects)
        })
    };
    let mut effects = read("GlobalBuff").unwrap();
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
    assert!(
        read("StrifeModeGlobalBuff")
            .err()
            .unwrap()
            .to_string()
            .contains("StrifeModeGlobalBuff")
    );
    assert!(read("Unknown").is_err());
}

fn shipped_env(key: &str) -> crate::parts::env::Env {
    crate::read::Log::load(|log| {
        crate::parts::env::Env::read(
            (
                &DATA.0,
                &DATA.1,
                &mut crate::stage::effects::Effects::default(),
            ),
            log,
            key,
            Blackboard::default(),
        )
    })
    .unwrap()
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
fn opening_pause_reasons_and_win_override_belong_to_one_battle() {
    let (mut b, _) = super::buff_tests::crowd();
    b.set_speed_level(2);
    b.set_paused("first", true);
    b.set_paused("second", true);
    b.set_paused("second", false);
    assert!(b.presentation_paused());
    b.set_paused("first", false);
    assert!(!b.presentation_paused());
    b.mark_always_win(true);
    let mut c = b.clone();
    c.mark_always_win(false);
    for (game, result) in [
        (&mut b, crate::engine::GameResult::Win),
        (&mut c, crate::engine::GameResult::Lose),
    ] {
        game.finish_game(crate::engine::GameResult::Lose, true, None);
        assert_eq!(game.game().unwrap().result(), Some(result));
    }
}

#[test]
fn opening_shipped_reed_reads_three_timers_and_three_grant_lists() {
    let tile = DATA
        .1
        .tile(&crate::read::Log::default(), "tile_reed")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    let grants = tile.grants.as_ref().unwrap();
    assert!(tile.class.ticking());
    assert_eq!(
        grants.groups.iter().map(Vec::len).collect::<Vec<_>>(),
        [0, 1, 1, 1]
    );
}

#[test]
fn wiring_dialogue_executes_the_supplied_action_array() {
    let input = Input::default();
    let mut state = StoryState::cleared(STAGE);
    let mut args = Blackboard::default();
    args.put("key", Value::String("event".into()));
    let (_, scripts) = crate::read::Log::load(|log| {
        DATA.1.scripts(
            log,
            crate::stage::AssetKind::EnvSystem,
            "env_019_sandbox_1_xbaarm",
        )
    })
    .unwrap();
    let raw = &scripts
        .iter()
        .find(|c| c.name == "EnvActionToGlobal")
        .unwrap()
        .fields;
    state.action_commands.insert(
        "event".into(),
        serde_json::from_str(raw["_actions"]["SerializedState"].as_str().unwrap()).unwrap(),
    );
    state.action_board.put("multiplier", Value::Number(7.));
    state.playback.insert(
        KEY.into(),
        vec![
            (0, "executeactionarray".into(), args),
            (0, "end".into(), Blackboard::default()),
        ],
    );
    let mut b = super::side_tests::start(open(BattleInput::replay(&input, &state)).unwrap());
    assert!(b.start_dialog(KEY.into()));
    let h = b.global_board(2);
    assert_eq!(b.board(Some(&h)).int("multiplier"), Some(7));
}
#[test]
fn opening_same_frame_dialog_completes_after_the_coroutine_poll() {
    let input = Input::default();
    let mut state = StoryState::cleared(STAGE);
    state
        .playback
        .insert(KEY.into(), vec![(0, "end".into(), Blackboard::default())]);
    let mut b = super::side_tests::start(open(BattleInput::replay(&input, &state)).unwrap());
    assert!(b.start_dialog(KEY.into()));
    assert!(b.dialog_playing());
    b.on_tick(|_, _| {});
    assert!(!b.dialog_playing());
}

/// 2DEAD4C/68: supply the shipped playanim parameters on the ordinary playback clock.
#[test]
fn dialog_clips_keep_the_last_command_per_actor_and_per_fork() {
    let source =
        std::fs::read_to_string("data/story/activities/act49side/level/act49side_11_a.txt")
            .unwrap();
    let line = |n: usize| -> Blackboard {
        let text = source.lines().nth(n - 1).unwrap();
        let args = text
            .strip_prefix("[playanim(")
            .unwrap()
            .strip_suffix(")]")
            .unwrap();
        args.split(", ")
            .map(|arg| {
                let (key, value) = arg.split_once('=').unwrap();
                (key.into(), Value::String(value.trim_matches('"').into()))
            })
            .collect()
    };
    let mut enemy = Blackboard::default();
    enemy.put("enemyId", Value::String("enemy_3017_ycsho".into()));
    for (key, value) in [("x", 8.), ("y", 2.), ("endRow", 2.), ("endCol", 8.)] {
        enemy.put(key, Value::Number(value));
    }
    let mut shu = Blackboard::default();
    shu.put("charId", Value::String("char_2025_shu".into()));
    shu.put("isChar", Value::Number(1.));
    shu.put("x", Value::Number(2.));
    shu.put("y", Value::Number(2.));
    let mut state = StoryState::cleared(STAGE);
    let end = (300, "end".into(), Blackboard::default());
    state.playback.insert(
        KEY.into(),
        vec![
            (0, "summonenemy".into(), enemy),
            (0, "summontrap".into(), shu),
            end.clone(),
        ],
    );
    let mut hold = line(46);
    hold.put("noIdleWhenFinish", Value::String(" \0TrUe ".into()));
    let mut plain = line(86);
    plain.remove("noIdleWhenFinish");
    let mut empty = line(46);
    empty.put("looporidle", Value::String(String::new()));
    empty.put("noIdleWhenFinish", Value::String("FALSE".into()));
    for (key, first, second) in [
        ("loop", line(24), line(46)),
        ("hold", line(86), hold),
        ("idle", plain, empty),
    ] {
        state.playback.insert(
            key.into(),
            vec![
                (0, "playanim".into(), first),
                (0, "playanim".into(), second),
                end.clone(),
            ],
        );
    }
    let mut b = side_tests::start(open(BattleInput::replay(&Input::default(), &state)).unwrap());
    assert!(b.start_dialog(KEY.into()));
    let enemy = side_tests::find(&b, "enemy_3017_ycsho").unwrap();
    let shu = b.character_by_key("char_2025_shu").unwrap();
    side_tests::advance_until(&mut b, |b| {
        b.enemy(enemy).hanging
            && [enemy, shu]
                .iter()
                .all(|&id| b.unit(id).dialog_ear.is_some())
    });
    let finish = |b: &mut BattleController| {
        [enemy, shu].map(|id| {
            let left = b.unit(id).dialog_left;
            assert!(left > Fp::default());
            b.tick_state(id, left);
            b.unit(id).playback.as_ref().unwrap().face.name.to_string()
        })
    };
    assert!(b.start_dialog("loop".into()));
    let mut fork = b.clone();
    assert!(fork.start_dialog("hold".into()));
    let held = finish(&mut fork);
    let loops = finish(&mut b);
    assert!(fork.start_dialog("idle".into()));
    assert_eq!(finish(&mut fork), ["Idle", "Idle"]);
    assert_eq!(held, ["Skill_1_Attack", "Skill_3_Begin"]);
    assert_eq!(loops, ["Skill_1_Loop", "Skill_3_Idle"]);

    // 2B9D874: entry plays Idle; the next stop still uses the saved bundle.
    b.request_state(enemy, crate::engine::EnemyState::Move as i32);
    b.request_state(enemy, crate::engine::EnemyState::Dialog as i32);
    assert_eq!(&*b.unit(enemy).playback.as_ref().unwrap().face.name, "Idle");
    b.enemy_mut(enemy).hanging = false;
    b.tick_state(enemy, b.delta_play_time_fp());
    assert_eq!(
        &*b.unit(enemy).playback.as_ref().unwrap().face.name,
        "Skill_1_Loop"
    );
}

#[test]
fn dialog_clip_rejects_non_boolean_text() {
    let mut state = StoryState::cleared(STAGE);
    let mut args = Blackboard::default();
    for (key, value) in [
        ("charId", "char_2025_shu"),
        ("anim", "Idle"),
        ("noIdleWhenFinish", "1"),
    ] {
        args.put(key, Value::String(value.into()));
    }
    state.playback.insert(
        KEY.into(),
        vec![
            (0, "playanim".into(), args),
            (1, "end".into(), Blackboard::default()),
        ],
    );
    let error = open(BattleInput::replay(&Input::default(), &state))
        .err()
        .unwrap();
    assert!(error.to_string().contains("noIdleWhenFinish"), "{error}");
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
        stage::{GridPosition, effects::FIRE_RAIN},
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
    let manager = shipped_env(FIRE_RAIN);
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
    let manager = shipped_env(key);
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
    Arc::get_mut(&mut shot)
        .unwrap()
        .parts
        .push(("TestPart", mark));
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

/// 283B61C, 283CFAC and 283CC88: the stories of the carnival play until the stage has been won, but never in an auto replay.
#[test]
fn carnival_stories_refuse_only_a_battle_that_would_play_them() {
    let stage = "act38side_10";
    let rule = "require no interactive carnival story";
    let input = Input::default();
    for (won, auto_replay, refused) in [(1, false, 3), (2, false, 0), (1, true, 0)] {
        let mut state = StoryState::cleared(stage);
        state.stages.insert(stage.into(), won);
        let input = BattleInput {
            auto_replay,
            ..BattleInput::replay(&input, &state)
        };
        let done = Run::load_with(&DATA.0, stage, &DATA.1, input);
        let said = done.err().map(|error| error.to_string());
        assert_eq!(
            said.as_deref().unwrap_or_default().matches(rule).count(),
            refused,
            "{said:?}"
        );
        assert_eq!(said.is_none(), refused == 0, "{said:?}");
    }
}
