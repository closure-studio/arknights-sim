use arknights_sim::{Battle, Gate, Outcome, Replay, Scenario};
use serde_json::json;

#[test]
fn main_00_01_uses_bottom_left_coordinates() {
    let stage = Scenario::from_json(
        &std::fs::read("data/levels/obt/main/level_main_00-01.json").unwrap(),
        &std::fs::read("data/levels/enemydata/enemy_database.json").unwrap(),
    )
    .unwrap();
    assert_eq!(
        stage.gates().collect::<Vec<_>>(),
        [(2, 8, Gate::Red), (3, 0, Gate::Blue)]
    );
    assert!(stage.high_ground(0, 0));
    assert!(!stage.tile(0, 0).unwrap().can_deploy_ranged());
    assert!(stage.tile(1, 1).unwrap().can_deploy_ranged());
    assert!(stage.tile(2, 1).unwrap().can_deploy_melee());
    assert!(stage.tile(6, 0).is_none());
}

fn lane(mode: u32, end: usize, damage: i32) -> arknights_sim::Result<Scenario> {
    configured_lane(mode, end, damage, |_| {})
}

fn configured_lane(
    mode: u32,
    end: usize,
    damage: i32,
    configure: impl FnOnce(&mut serde_json::Value),
) -> arknights_sim::Result<Scenario> {
    let field = |value| json!({"m_defined":true,"m_value":value});
    let attributes = json!({"maxHp":field(100),"def":field(0),"moveSpeed":field(30)});
    let database = json!({"enemies":[{"key":"e","value":[{"level":0,"enemyData":{
        "attributes":attributes,"lifePointReduce":field(1)
    }}]}]});
    let mut level = json!({
        "options":{"characterLimit":1,"initialCost":5,"maxCost":10,"maxLifePoint":5,
            "costIncreaseTime":1,"moveMultiplier":1},
        "mapData":{"map":[[0,1,2,2,3]],"tiles":[
            {"tileKey":"tile_flystart","heightType":0,"passableMask":3,"buildableType":0},
            {"tileKey":"tile_wall","heightType":1,"passableMask":2,"buildableType":2},
            {"tileKey":"tile_end","heightType":0,"passableMask":3,"buildableType":3},
            {"tileKey":"tile_road","heightType":0,"passableMask":3,"buildableType":3}
        ]},
        "routes":[{"motionMode":mode,"startPosition":{"row":0,"col":0},"endPosition":{"row":0,"col":end}}],
        "enemyDbRefs":[{"id":"e","level":0,"overwrittenData":{
            "attributes":attributes,"lifePointReduce":field(damage)
        }}],
        "waves":[{"preDelay":0,"fragments":[{"preDelay":0,"actions":[{
            "actionType":0,"key":"e","count":1,"preDelay":0,"interval":0,"routeIndex":0,"blockFragment":false
        }]}]}]
    });
    configure(&mut level);
    Scenario::from_json(
        &serde_json::to_vec(&level)?,
        &serde_json::to_vec(&database)?,
    )
}

fn empty_battle(stage: &Scenario) -> Battle<'_> {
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
fn loss_preempts_final_enemy_clear_and_post_delay() {
    for delay in [0, 1] {
        let stage = configured_lane(1, 2, 9, |level| {
            level["waves"][0]["postDelay"] = json!(delay)
        })
        .unwrap();
        let state = empty_battle(&stage).run().unwrap();
        assert_eq!(
            (state.result, state.frame, state.life, state.leaked),
            // Even a zero wave pre-wait consumes frame 0.
            (Outcome::Loss, 3, 0, 1)
        );
    }
}

#[test]
fn fatal_leak_ends_immediately_while_survival_waits_for_recycle() {
    for (damage, outcome, frame, life) in [(1, Outcome::Win, 37, 4), (5, Outcome::Loss, 7, 0)] {
        let stage = configured_lane(1, 3, damage, |level| {
            // Six travel frames after spawn put the leak on the first final poll.
            level["enemyDbRefs"][0]["overwrittenData"]["attributes"]["moveSpeed"]["m_value"] =
                json!(15);
            level["waves"][0]["fragments"][0]["actions"][0]["dontBlockWave"] = json!(true);
        })
        .unwrap();
        let mut battle = empty_battle(&stage);
        while battle.observe().result == Outcome::Running {
            battle.step(&[]).unwrap();
        }
        let state = battle.observe();
        assert_eq!(
            (state.result, state.frame, state.life, state.leaked),
            (outcome, frame, life, 1)
        );
        assert!(battle.step(&[]).is_err());
    }
}

#[test]
fn wave_and_final_enemy_checks_are_independent() {
    for (speed, flags, end_frame, remaining) in [
        // Managed exits remain visible for 30 frames, even when they do not block the wave.
        (30, json!({}), 34, 0),
        (30, json!({"dontBlockWave":true}), 34, 0),
        (30, json!({"managedByScheduler":false}), 8, 0),
        (30, json!({"notCountInTotal":true}), 8, 0),
        // The slow lane exits at 31, separating wave, final-only and unmanaged admission.
        (3, json!({}), 61, 0),
        (3, json!({"dontBlockWave":true}), 61, 0),
        (3, json!({"managedByScheduler":false}), 8, 1),
        (3, json!({"notCountInTotal":true}), 8, 1),
    ] {
        let stage = configured_lane(1, 3, 1, |level| {
            level["enemyDbRefs"][0]["overwrittenData"]["attributes"]["moveSpeed"]["m_value"] =
                json!(speed);
            let wave = &mut level["waves"][0];
            wave["postDelay"] = json!(2.0 / 30.0);
            wave["fragments"][0]["actions"][0]
                .as_object_mut()
                .unwrap()
                .extend(flags.as_object().unwrap().clone());
        })
        .unwrap();
        let mut battle = empty_battle(&stage);
        battle.step(&[]).unwrap();
        let saved = battle.snapshot();
        let state = battle.run().unwrap();
        assert_eq!(state, saved.run().unwrap());
        assert_eq!(
            (state.result, state.frame, state.enemies.len()),
            (Outcome::Win, end_frame, remaining)
        );
    }
}

#[test]
fn uncounted_enemy_does_not_skip_pending_actions_or_empty_fragments() {
    for (speed, remaining) in [(30, 0), (3, 1)] {
        let stage = configured_lane(1, 3, 1, |level| {
            level["enemyDbRefs"][0]["overwrittenData"]["attributes"]["moveSpeed"]["m_value"] =
                json!(speed);
            level["enemyDbRefs"][0]["overwrittenData"]["notCountInTotal"] =
                json!({"m_defined":true,"m_value":true});
            let fragments = &mut level["waves"][0]["fragments"];
            fragments[0]["actions"][0]["preDelay"] = json!(1);
            fragments
                .as_array_mut()
                .unwrap()
                .push(json!({"preDelay":1.03333333,"actions":[]}));
        })
        .unwrap();
        let state = empty_battle(&stage).run().unwrap();
        assert_eq!(
            (
                state.result,
                state.frame,
                state.spawned,
                state.enemies.len()
            ),
            // D1 polls the empty fragment once, ignoring its preDelay. Only the fast enemy exits by 38.
            (Outcome::Win, 38, 1, remaining)
        );
    }
}

#[test]
fn flying_lane_respects_masks_and_only_charges_at_selected_exit() {
    assert!(matches!(lane(0, 3, 2), Err(e) if e.to_string().contains("unreachable")));
    for (end, damage, life, leaked) in [(3, 2, 3, 1), (2, 0, 5, 1), (4, 2, 5, 0)] {
        let stage = lane(1, end, damage).unwrap();
        assert_eq!(
            stage.gates().collect::<Vec<_>>(),
            [
                (0, 0, Gate::FlyingRed),
                (0, 2, Gate::Blue),
                (0, 3, Gate::Blue)
            ]
        );
        assert!(!stage.tile(0, 2).unwrap().can_deploy_ranged());
        let road = stage.tile(0, 4).unwrap();
        assert!(road.can_deploy_ranged() && road.can_deploy_melee());
        let mut battle = empty_battle(&stage);
        assert_eq!(battle.step(&[]).unwrap().spawned, 0);
        assert_eq!(battle.step(&[]).unwrap().enemies[&1].pos, [0., 0.]);
        // Final membership clears 30 frames after removal, even on a non-charging exit.
        let end_frame = 1 + end + 30;
        let state = battle.run().unwrap();
        assert_eq!(
            (state.frame, state.life, state.leaked),
            (end_frame, life, leaked)
        );
    }
}
