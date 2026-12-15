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
        "routes":[route(3),route(2)],"enemyDbRefs":[{"id":"e","level":0}],"waves":waves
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

fn fragment(route: usize, delay: usize) -> Value {
    json!({"preDelay":0,"actions":[{"actionType":0,"key":"e","count":1,"preDelay":delay,
        "interval":0,"routeIndex":route,"blockFragment":false}]})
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
fn timed_out_enemy_still_blocks_victory_and_can_be_killed() {
    let stage = stage(json!([wave(0,0.0),{"preDelay":0,"fragments":[]}]));
    let state = battle(&stage).run().unwrap();
    assert_eq!(
        (state.result, state.frame, state.leaked),
        (Outcome::Win, 31, 1)
    );

    let replay = serde_json::from_value(json!({"seed":0,
        "squad":[{"id":"a","cost":5,"attack":100,"range":3,"interval":10}],
        "timeline":[{"frame":12,"deploy":{"slot":0,"row":0,"col":1}}]}))
    .unwrap();
    let state = Battle::new(&stage, replay).unwrap().run().unwrap();
    assert_eq!(
        (state.result, state.frame, state.killed, state.leaked),
        (Outcome::Win, 12, 1, 0)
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
    let stage = stage(json!([wave(0, 0.1)]));
    let state = battle(&stage).run().unwrap();
    // Post-wait and final polls must still follow the leak at 31.
    assert_eq!(
        (state.result, state.frame, state.leaked),
        (Outcome::Win, 34, 1)
    );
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
            (Outcome::Win, 36, 0)
        );
        let followed = stage(json!([{"preDelay":0,"fragments":[timing,fragment(1,0)]}]));
        let mut run = battle(&followed);
        while run.observe().spawned == 0 {
            run.step(&[]).unwrap();
        }
        assert_eq!(run.observe().enemies[&1].born, 32);
    }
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
