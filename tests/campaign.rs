use arknights_sim::{Battle, Outcome, Replay, Scenario};
use serde_json::json;
use std::{fs, process::Command};

const ID: &str = "obt/test/lane";
const TABLE: &[u8] = br#"{"stages":{"a":{"levelId":"obt/test/lane","stageType":"CAMPAIGN"}}}"#;

fn lane(life: u32) -> (Vec<u8>, Vec<u8>) {
    let field = |value| json!({"m_defined":true,"m_value":value});
    let db = json!({"enemies":[{"key":"e","value":[{"level":0,"enemyData":{
        "attributes":{"maxHp":field(100),"def":field(0),"moveSpeed":field(3)},
        "lifePointReduce":field(1)
    }}]}]});
    let level = json!({
        "options":{"characterLimit":1,"initialCost":5,"maxCost":10,"maxLifePoint":life,
            "costIncreaseTime":1,"moveMultiplier":1},
        "mapData":{"map":[[0,1]],"tiles":[
            {"tileKey":"tile_start","heightType":0,"passableMask":3,"buildableType":0},
            {"tileKey":"tile_end","heightType":0,"passableMask":3,"buildableType":0}
        ]},
        "routes":[{"motionMode":0,"startPosition":{"row":0,"col":0},"endPosition":{"row":0,"col":1}}],
        "enemyDbRefs":[{"id":"e","level":0}],
        "waves":[{"preDelay":0,"postDelay":1,"fragments":[{"preDelay":0,"actions":[{
            "actionType":0,"key":"e","count":2,"preDelay":0,"interval":0,"routeIndex":0,"blockFragment":false
        }]}]}]
    });
    (
        serde_json::to_vec(&level).unwrap(),
        serde_json::to_vec(&db).unwrap(),
    )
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
fn campaign_changes_only_the_fatal_leak_result() {
    let (level, db) = lane(1);
    let ordinary = Scenario::from_json(&level, &db).unwrap();
    let campaign = Scenario::from_stage_json(&level, &db, TABLE, ID).unwrap();
    let mut expected = battle(&ordinary).run().unwrap();
    assert_eq!(
        (expected.result, expected.life, expected.leaked),
        (Outcome::Loss, 0, 1)
    );
    assert_eq!(expected.enemies.len(), 1);
    expected.result = Outcome::Win;

    let mut game = battle(&campaign);
    while game.observe().result == Outcome::Running {
        game.step(&[]).unwrap();
    }
    assert_eq!(game.observe(), &expected);
    assert_eq!(
        game.step(&[]).unwrap_err().to_string(),
        "battle already finished"
    );
}

#[test]
fn campaign_with_life_waits_for_the_scheduler() {
    let (level, db) = lane(3);
    let ordinary = Scenario::from_json(&level, &db).unwrap();
    let expected = battle(&ordinary).run().unwrap();
    assert_eq!((expected.result, expected.life), (Outcome::Win, 1));

    let campaign = Scenario::from_stage_json(&level, &db, TABLE, ID).unwrap();
    let mut game = battle(&campaign);
    for _ in 0..expected.frame {
        assert_eq!(game.step(&[]).unwrap().result, Outcome::Running);
    }
    assert_eq!(game.observe().leaked, 2);
    assert_eq!(game.step(&[]).unwrap(), &expected);
}

#[test]
fn campaign_requires_a_matching_normalized_level_id() {
    let (level, db) = lane(1);
    for (id, expected) in [
        (r"OBT\Test\LANE.json", Outcome::Win),
        ("obt/other/lane", Outcome::Loss),
    ] {
        let stage = Scenario::from_stage_json(&level, &db, TABLE, id).unwrap();
        assert_eq!(battle(&stage).run().unwrap().result, expected, "{id}");
    }
}

#[test]
fn conflicting_stage_types_report_the_level_id() {
    let (level, db) = lane(1);
    let table = br#"{"stages":{
        "a":{"levelId":"obt/test/lane","stageType":"CAMPAIGN"},
        "b":{"levelId":"OBT\\test\\lane.json","stageType":"MAIN"}
    }}"#;
    let Err(error) = Scenario::from_stage_json(&level, &db, table, ID) else {
        panic!("accepted conflicting stage types for {ID}");
    };
    assert!(error.to_string().contains(ID), "{error}");
}

fn cli(path: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_arknights-sim"))
        .args(["--level", path])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn camp_r_17_wins_at_zero_life_in_library_and_cli() {
    let path = "data/levels/obt/campaign/level_camp_r_17.json";
    let stage = Scenario::from_stage_json(
        &fs::read(path).unwrap(),
        &fs::read("data/levels/enemydata/enemy_database.json").unwrap(),
        &fs::read("data/excel/stage_table.json").unwrap(),
        "obt/campaign/level_camp_r_17",
    )
    .unwrap();
    let state = battle(&stage).run().unwrap();
    // Four preview pairs precede the fatal leak, which ends campaign play immediately.
    assert_eq!(
        (state.result, state.life, state.frame),
        (Outcome::Win, 0, 2719)
    );
    let output: serde_json::Value = serde_json::from_str(&cli(path)).unwrap();
    assert_eq!(output["result"], "win");
}

#[test]
fn main_00_02_cli_matches_from_json() {
    let path = "data/levels/obt/main/level_main_00-02.json";
    let stage = Scenario::from_json(
        &fs::read(path).unwrap(),
        &fs::read("data/levels/enemydata/enemy_database.json").unwrap(),
    )
    .unwrap();
    let state = battle(&stage).run().unwrap();
    assert_eq!(
        cli(path),
        format!("{}\n", serde_json::to_string(&state).unwrap())
    );
}
