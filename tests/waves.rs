use arknights_sim::{Battle, Outcome, Replay, Scenario};
use serde_json::{Value, json};

fn stage(waves: Value) -> Scenario {
    let field = |value| json!({"m_defined":true,"m_value":value});
    let database = json!({"enemies":[{"key":"e","value":[{"level":0,"enemyData":{
        "attributes":{"maxHp":field(100),"def":field(0),"moveSpeed":field(3)},
        "lifePointReduce":field(1)
    }}]}]});
    let route = |end| json!({"motionMode":1,"startPosition":{"row":0,"col":0},"endPosition":{"row":0,"col":end}});
    let level = json!({
        "options":{"characterLimit":1,"initialCost":5,"maxCost":10,"maxLifePoint":5,
            "costIncreaseTime":1,"moveMultiplier":1},
        "mapData":{"map":[[0,1,2,2]],"tiles":[
            {"tileKey":"tile_flystart","heightType":0,"passableMask":3,"buildableType":0},
            {"tileKey":"tile_wall","heightType":1,"passableMask":2,"buildableType":2},
            {"tileKey":"tile_end","heightType":0,"passableMask":3,"buildableType":0}
        ]},
        "routes":[route(3),route(2),route(3),route(2)],"enemyDbRefs":[{"id":"e","level":0}],"waves":waves
    });
    Scenario::from_json(
        &serde_json::to_vec(&level).unwrap(),
        &serde_json::to_vec(&database).unwrap(),
    )
    .unwrap()
}

fn battle(stage: &Scenario) -> Battle<'_> {
    Battle::new(
        stage,
        Replay {
            seed: 0,
            squad: vec![],
            timeline: vec![],
        },
    )
    .unwrap()
}

#[test]
fn pro_b_1_matches_client_spawn_frames() {
    let mut level: Value = serde_json::from_slice(
        &std::fs::read("data/levels/obt/promote/level_promote_b_1.json").unwrap(),
    )
    .unwrap();
    level["options"]["maxLifePoint"] = json!(1000);
    let stage = Scenario::from_json(
        &serde_json::to_vec(&level).unwrap(),
        &std::fs::read("data/levels/enemydata/enemy_database.json").unwrap(),
    )
    .unwrap();
    let mut battle = battle(&stage);
    // R3A-2 pro_b_1 CreateEnemy frames across both wave-0 fragments.
    let wave_zero = [
        183, 214, 397, 428, 520, 552, 613, 644, 735, 768, 829, 830, 862, 863, 925, 956, 957, 1138,
        1169, 1717, 1718, 1719, 1750, 1933, 1994, 2025, 2026, 2087, 2118, 2299, 2330, 2331, 2362,
        2453, 2484, 2665, 2726,
    ];
    let mut births = Vec::new();
    while battle.observe().leaked < wave_zero.len() {
        let state = battle.step(&[]).unwrap();
        if state.spawned > births.len() {
            births.push(state.enemies[&state.spawned].born);
        }
    }
    assert_eq!(births, wave_zero);

    // Align to client fragment start 2996 via the last exit and two minimum waits.
    let start = battle.observe().frame + 2;
    let mut next = Vec::new();
    while next.len() < 13 {
        let state = battle.step(&[]).unwrap();
        if state.spawned > wave_zero.len() + next.len() {
            let enemy = &state.enemies[&state.spawned];
            next.push((2996 + (enemy.born - start), enemy.route));
        }
    }
    assert_eq!(&next[..3], &[(3154, 18), (3155, 17), (3156, 16)]);
    // Two preview dispatches separate the tied spawns at 19 seconds.
    assert_eq!(&next[11..], &[(3587, 20), (3590, 26)]);
}

fn fragment(route: usize, delay: usize) -> Value {
    json!({"preDelay":0,"actions":[{"actionType":0,"key":"e","count":1,"preDelay":delay,
        "interval":0,"routeIndex":route,"blockFragment":false}]})
}

#[test]
fn mixed_preview_and_spawn_ties_follow_native_quicksort() {
    let mut first = fragment(0, 1)["actions"][0].take();
    first["autoPreviewRoute"] = json!(true);
    first["autoDisplayEnemyInfo"] = json!(true);
    let mut zero = first.clone();
    zero["count"] = json!(0);
    let mut preview = fragment(0, 1)["actions"][0].take();
    preview["actionType"] = json!(1);
    let stage = stage(json!([{"preDelay":0,"fragments":[{"preDelay":0,"actions":[
        first, fragment(1,1)["actions"][0], fragment(2,1)["actions"][0],
        fragment(3,1)["actions"][0], preview, zero
    ]}]}]));
    let mut run = battle(&stage);
    while run.next_frame() <= 101 {
        run.step(&[]).unwrap();
    }
    // queue_model.py predict(), fragment start 1. Both auto previews start at -2 s.
    let enemies = &run.observe().enemies;
    let births = [1, 2, 3, 4].map(|id| (enemies[&id].born, enemies[&id].route));
    assert_ne!(births.map(|(_, route)| route), [0, 1, 2, 3]);
    assert_eq!(births, [(97, 3), (99, 0), (100, 1), (101, 2)]);
    assert_eq!(run.run().unwrap().spawned, 4);
}

#[test]
fn explicit_preview_and_auto_info_charge_each_dispatch() {
    for (preview, info, born) in [
        (false, false, 32),
        (true, false, 34),
        (false, true, 33),
        (true, true, 35),
    ] {
        let mut f = fragment(0, 0);
        f["actions"][0]["autoDisplayEnemyInfo"] = json!(info);
        let actions = f["actions"].as_array_mut().unwrap();
        if preview {
            actions.push(json!({"actionType":1,"key":"","routeIndex":0,"preDelay":0,"count":1,"interval":0,"blockFragment":false}));
        }
        actions.push(fragment(1, 1)["actions"][0].take());
        let stage = stage(json!([{"preDelay":0,"fragments":[f]}]));
        let mut run = battle(&stage);
        while run.observe().spawned < 2 {
            run.step(&[]).unwrap();
        }
        // A single preview action dispatches twice, auto info once.
        assert_eq!(run.observe().enemies[&2].born, born);
    }
}

#[test]
fn d1_next_fragment_waits_for_the_previous_action() {
    let second_birth = |delay| {
        let stage = stage(json!([{"preDelay":0,"fragments":[fragment(0,delay),fragment(1,0)]}]));
        let mut battle = battle(&stage);
        while battle.observe().spawned == 0 {
            battle.step(&[]).unwrap();
        }
        let first = &battle.observe().enemies[&1];
        assert_eq!((first.route, first.born), (0, 1 + delay * 30));
        while battle.observe().spawned == 1 {
            battle.step(&[]).unwrap();
        }
        let second = &battle.observe().enemies[&2];
        assert_eq!(second.route, 1);
        second.born
    };
    let baseline = second_birth(1);
    assert_eq!(second_birth(2), baseline + 30);
}

#[test]
fn repeated_blocking_spawns_finish_before_empty_fragment_poll() {
    let mut first = fragment(0, 0);
    first["actions"][0]["count"] = json!(2);
    first["actions"][0]["blockFragment"] = json!(true);
    let stage = stage(
        json!([{"preDelay":0,"fragments":[first,{"preDelay":2,"actions":[]},fragment(1,0)]}]),
    );
    let mut battle = battle(&stage);
    while battle.observe().spawned < 3 {
        battle.step(&[]).unwrap();
    }
    let enemies = &battle.observe().enemies;
    // Each spawn yields once, then both fragments poll once before B.
    assert_eq!(
        [1, 2, 3].map(|id| (enemies[&id].route, enemies[&id].born)),
        [(0, 1), (0, 2), (1, 5)]
    );
}

fn wave(route: usize, timeout: f64) -> Value {
    json!({"preDelay":0,"maxTimeWaitingForNextWave":timeout,"fragments":[fragment(route,0)]})
}

#[test]
fn timeout_or_early_clearance_starts_the_next_wave() {
    // Gate entry at 3, first poll at 4, exit at 31, then two minimum fixed waits.
    for (timeout, start) in [(0.0, 6), (-0.000001, 6), (0.2, 11), (-1.0, 33), (2.0, 33)] {
        let stage = stage(json!([wave(0, timeout), wave(1, -1.0)]));
        let mut battle = battle(&stage);
        while battle.observe().spawned < 2 {
            battle.step(&[]).unwrap();
        }
        let state = battle.observe();
        assert_eq!(state.enemies[&2].born, start, "timeout {timeout}");
        assert_eq!(state.enemies.contains_key(&1), start < 31);
    }
}

#[test]
fn wave_gate_releases_on_removal_and_unmanaged_exit_does_not_extend_retention() {
    let mut second = wave(1, -1.0);
    second["fragments"][0]["actions"][0]["managedByScheduler"] = json!(false);
    let stage = stage(json!([wave(0, -1.0), second]));
    let mut run = battle(&stage);
    while run.observe().leaked == 0 {
        run.step(&[]).unwrap();
    }
    let finish = run.observe().frame;
    assert_eq!(finish, 31);
    assert!(run.observe().enemies.is_empty());
    while run.observe().spawned < 2 {
        run.step(&[]).unwrap();
    }
    // Only the two minimum wave waits separate removal from the next spawn.
    assert_eq!(run.observe().enemies[&2].born, finish + 2);
    let state = run.run().unwrap();
    assert_eq!(
        (state.result, state.frame, state.leaked),
        (Outcome::Win, finish + 30, 2)
    );
}

#[test]
fn timed_out_enemy_still_blocks_victory_and_can_be_killed() {
    let stage = stage(json!([wave(0,0.0),{"preDelay":0,"fragments":[]}]));
    let state = battle(&stage).run().unwrap();
    assert_eq!(
        (state.result, state.frame, state.leaked),
        // The final gate is already polling when the survivor leaks at 31.
        (Outcome::Win, 61, 1)
    );

    let replay = serde_json::from_value(json!({"seed":0,
        "squad":[{"id":"a","cost":5,"attack":100,"range":3,"interval":10}],
        "timeline":[{"frame":12,"deploy":{"slot":0,"row":0,"col":1}}]}))
    .unwrap();
    let state = Battle::new(&stage, replay).unwrap().run().unwrap();
    assert_eq!(
        (state.result, state.frame, state.killed, state.leaked),
        (Outcome::Win, 42, 1, 0)
    );
}

#[test]
fn old_survivor_leaving_does_not_release_the_second_wave() {
    let stage = stage(json!([wave(1, 0.0), wave(0, -1.0), wave(1, -1.0)]));
    let mut battle = battle(&stage);
    while battle.observe().spawned < 3 {
        battle.step(&[]).unwrap();
    }
    // The first leaks at 21, the second at 36. Only the latter starts the two fixed waits.
    assert_eq!(battle.observe().enemies[&3].born, 38);
    assert_eq!(battle.observe().leaked, 2);
}

#[test]
fn last_wave_ignores_timeout() {
    // A long post-wait makes premature timeout observable even with retention until 61.
    for (post, win) in [(0, 61), (2, 93)] {
        let mut last = wave(0, 0.1);
        last["postDelay"] = json!(post);
        let stage = stage(json!([last]));
        let state = battle(&stage).run().unwrap();
        assert_eq!(
            (state.result, state.frame, state.leaked),
            (Outcome::Win, win, 1)
        );
    }
}

#[test]
fn empty_and_timing_only_waves_observe_waits_without_spawning() {
    let empty = json!({"preDelay":0,"fragments":[]});
    let stage_empty = stage(json!([empty]));
    let state = battle(&stage_empty).run().unwrap();
    assert_eq!(
        (state.result, state.frame, state.spawned),
        (Outcome::Win, 5, 0)
    );
    for kind in [2, 5] {
        let mut timing = fragment(0, 1);
        let action = &mut timing["actions"][0];
        action["actionType"] = json!(kind);
        action["blockFragment"] = json!(true);
        action["count"] = json!(3);
        action["interval"] = json!(1);
        let only = stage(json!([{"preDelay":0,"fragments":[timing]}]));
        let state = battle(&only).run().unwrap();
        assert_eq!(
            (state.result, state.frame, state.spawned),
            // Story and info each yield once regardless of count.
            (Outcome::Win, 37, 0)
        );
        let followed = stage(json!([{"preDelay":0,"fragments":[timing,fragment(1,0)]}]));
        let mut run = battle(&followed);
        while run.observe().spawned == 0 {
            run.step(&[]).unwrap();
        }
        assert_eq!(run.observe().enemies[&1].born, 33);
    }
}

#[test]
fn snapshot_preserves_pending_recycle_while_final_gate_polls() {
    let mut managed = fragment(1, 0);
    managed["actions"][0]["count"] = json!(2);
    let mut unmanaged = fragment(0, 0);
    unmanaged["actions"][0]["managedByScheduler"] = json!(false);
    // Time out into an empty last wave so final polling starts before either managed exit.
    let stage = stage(json!([
        {"preDelay":0,"maxTimeWaitingForNextWave":0,"fragments":[managed, unmanaged]},
        {"preDelay":0,"fragments":[]}
    ]));
    let mut run = battle(&stage);
    while run.next_frame() < 21 {
        run.step(&[]).unwrap();
    }
    assert_eq!(run.step(&[]).unwrap().leaked, 1);
    assert_eq!(run.step(&[]).unwrap().leaked, 2);
    let mut restored = battle(&stage);
    restored.restore(&run.snapshot());
    for frame in 23..=52 {
        let state = run.step(&[]).unwrap();
        assert_eq!(restored.step(&[]).unwrap(), state, "frame {frame}");
        assert_eq!(state.leaked, if frame < 34 { 2 } else { 3 });
    }
    // The second managed exit at 22 sets the deadline. The unmanaged exit cannot extend it.
    assert_eq!(run.observe().result, Outcome::Win);
}

#[test]
fn snapshots_at_action_wait_timed_gate_and_post_wait_replay_every_frame() {
    let stage = stage(json!([
        {"preDelay":0,"fragments":[fragment(0,1)],"maxTimeWaitingForNextWave":0.2,"postDelay":0.3},
        wave(1,-1.0)
    ]));
    let mut run = battle(&stage);
    // Spawn at 31, gate from 33 to 39, post-wait until 48.
    for frame in [15, 35, 42] {
        while run.next_frame() < frame {
            run.step(&[]).unwrap();
        }
        let mut saved = run.snapshot();
        let mut reference = battle(&stage);
        while reference.observe().result == Outcome::Running {
            let state = reference.step(&[]).unwrap();
            if state.frame >= frame {
                assert_eq!(saved.step(&[]).unwrap(), state);
            }
        }
        assert_eq!(saved.observe().result, Outcome::Win);
    }
}
