use crate::common::export::{duplicate_root_component, export, replace, save};
use crate::common::{
    self, BREAKS, CUT, DB, DEMON, ID, LEVEL, LURKER, MIRROR, MISC, PREFABS, Root, SABER, SCRIPTS,
    SLIME, STAGES, STORIES, STORY, only,
};
use arknights_sim::stage::{Failure, GameData, GridPosition, PrefabData, RouteMap, Stage};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

#[test]
fn missing_root_or_table_reports_the_unreadable_path() {
    let check = |dir: &Path, expected: &Path| match only(GameData::open(dir)) {
        Failure::Read { path, source } => {
            assert_eq!(path, expected);
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("{expected:?}: expected Read, got {other:?}"),
    };
    let root = Root::new();
    let absent = root.0.join("absent");
    check(&absent, &absent);
    for file in [STAGES, DB, STORIES, MISC, SCRIPTS, BREAKS] {
        let root = Root::write(&CUT);
        let path = root.0.join(file);
        fs::remove_file(&path).unwrap();
        check(&root.0, &path);
    }
}

/// The rule by which `file` is refused at `path` alone, or what happens instead.
fn refusal(
    cut: &Value,
    prefabs: &PrefabData,
    file: &str,
    path: &str,
) -> Result<&'static str, String> {
    let root = Root::write(cut);
    let Err(error) = root.load(prefabs) else {
        return Err(format!("{path} loads"));
    };
    let wanted = root.0.join(file);
    match error.failures() {
        [
            Failure::Refused {
                file,
                path: own,
                rule,
            },
        ] if *file == wanted && own == path => Ok(rule.text()),
        _ => Err(format!("{path}: {error}")),
    }
}

#[track_caller]
fn reject(cut: &Value, file: &str, path: &str) -> &'static str {
    refusal(cut, &PREFABS, file, path).unwrap_or_else(|other| panic!("{other}"))
}

#[track_caller]
fn reject_fields(file: &str, pointer: &str, prefix: &str, edits: &[(&str, Value)]) {
    let refused = |cut: &Value, member: &str| {
        refusal(cut, &PREFABS, file, &format!("{prefix}{member}")).map(|_| ())
    };
    each(file, pointer, edits, refused);
}

#[track_caller]
fn load_fields(file: &str, pointer: &str, edits: &[(&str, Value)]) {
    each(file, pointer, edits, |cut, _| {
        let loaded = Root::write(cut).load(&PREFABS);
        loaded.map(|_| ()).map_err(|error| error.to_string())
    });
}

/// Asks `check` for each of the edits and tells of all with which it does not agree.
#[track_caller]
fn each(
    file: &str,
    pointer: &str,
    edits: &[(&str, Value)],
    check: impl Fn(&Value, &str) -> Result<(), String>,
) {
    let wrong = edits.iter().filter_map(|(member, value)| {
        let mut cut = CUT.clone();
        let field = &mut cut[file].pointer_mut(pointer).unwrap()[*member];
        assert_ne!(field, value, "{pointer}/{member}");
        *field = value.clone();
        let other = check(&cut, member).err()?;
        Some(format!("{member}={value}: {other}"))
    });
    let wrong: Vec<_> = wrong.collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn shipped_visual_map_effects_and_skadi_load() {
    Stage::load(&MIRROR, "a001_03", &PREFABS).unwrap();
}
#[test]
fn shipped_base_buff_tiles_load_a001_04() {
    Stage::load(&MIRROR, "a001_04", &PREFABS).unwrap();
}
#[test]
fn battle_stage_info_uses_row_difficulty_but_not_navigation_flags() {
    let run =
        arknights_sim::stage::Run::load(&MIRROR, "main_00-01#f#", &PREFABS, &Default::default())
            .unwrap();
    let mut b = arknights_sim::engine::BattleController::new(0);
    b.start_game(std::sync::Arc::new(run));
    assert_eq!(b.game().unwrap().life_point(), 1);
    let err = Stage::load(&MIRROR, "act1halfidle_h01", &PREFABS)
        .err()
        .unwrap();
    assert!(err.to_string().contains("HALF_IDLE"), "{err}");
    reject_fields(
        STAGES,
        "/stages/main_00-01",
        "stages[main_00-01].",
        &[("stageId", json!("other")), ("levelId", Value::Null)],
    );
    // 2683E34 copies the difficulty independently of navigation flags.
    load_fields(
        STAGES,
        "/stages/main_00-01",
        &[
            ("stageType", json!("CAMPAIGN")),
            ("difficulty", json!("FOUR_STAR")),
            ("diffGroup", json!("TOUGH")),
            ("isStoryOnly", json!(true)),
            ("isPredefined", json!(true)),
            ("isHardPredefined", json!(true)),
            ("isSkillSelectablePredefined", json!(true)),
            ("isStagePatch", json!(true)),
            ("performanceStageFlag", json!("PERFORMANCE_STAGE")),
            ("maxSlot", json!(0)),
            ("canBattleReplay", json!(false)),
        ],
    );
}

#[test]
fn a_shipped_environment_loads_without_the_optional_enemy_pack() {
    // 2E3D84C: 15 includes NORMAL. The unselected optional pack is not injected.
    Stage::load(&MIRROR, "main_15-03", &PREFABS).unwrap();
}

#[test]
fn scene_pairs_redirect_data_once_by_exact_key_and_keep_the_stage_id() {
    Stage::load(&MIRROR, "tough_10-01", &PREFABS).unwrap();
    let mut cut = CUT.clone();
    let original = cut[STAGES]["stages"][ID]["levelId"].take();
    cut[STAGES]["stages"][ID]["levelId"] = json!("Other/Level");
    cut[MISC]["levelScenePairs"] = json!({
        "Other/Level": {"levelId": original, "sceneId": "not/a/data/gamedata/path"},
        "Obt/Main/level_main_00-01": {"levelId": "missing", "sceneId": ""}
    });
    let stage = Root::write(&cut).load(&PREFABS).unwrap();
    assert_eq!(stage.stage_id(), ID);
    cut[STAGES]["stages"][ID]["levelId"] = json!("other/level");
    reject(&cut, STAGES, "stages[main_00-01].levelId");
}

#[test]
fn navigation_lists_are_not_battle_overrides() {
    load_fields(
        STAGES,
        "",
        &[
            ("spNormalStageIdFor4StarList", json!([ID])),
            ("actCustomStageDatas", json!({ID: {}})),
            ("stageStartConds", json!({ID: {}})),
            ("runeStageGroups", json!({ID: {}})),
        ],
    );
    // 2E0908C: each script dictionary points to an array of names.
    for (field, key) in [
        ("levelScriptDataLevelDict", "level_main_00-01"),
        ("levelScriptDataEnemyDict", SLIME),
        ("levelScriptDataGameModeDict", "MAIN"),
        ("levelScriptDataCharacterDict", "char"),
    ] {
        let mut cut = CUT.clone();
        cut[SCRIPTS][field] = json!({key:{}});
        shape(&cut, SCRIPTS, &format!("{field}.{key}"), "array");
    }
    let mut cut = CUT.clone();
    cut[SCRIPTS]["levelScriptDataMiscList"] = json!([{}]);
    shape(&cut, SCRIPTS, "levelScriptDataMiscList[]", "string");
    // 2A2D4BC reads every reference, not only those named in the main waves.
    let mut cut = with_extra_ref(LURKER);
    cut[DB]["enemies"][2]["value"][0]["enemyData"]["prefabKey"]["m_value"] = json!(DEMON);
    let mut spawned = cut.clone();
    spawned[LEVEL].pointer_mut(SPAWN).unwrap()["key"] = json!(LURKER);
    for level in [&mut cut, &mut spawned] {
        level[SCRIPTS]["levelScriptDataEnemyDict"] = json!({LURKER:["../bad"]});
        assert_eq!(reject(level, SCRIPTS, "../bad"), "require one script key");
        level[SCRIPTS]["levelScriptDataEnemyDict"] = json!({DEMON:["../bad"]});
        loads(level, "2E0908C uses the level key, not the prefab");
    }
}

#[test]
fn rejects_unsupported_options_and_level_mechanics() {
    reject_fields(LEVEL, "/options", "options.", &[("maxLifePoint", json!(0))]);
    let mut cut = CUT.clone();
    cut[LEVEL]["options"]["configBlackBoard"] = json!({});
    shape(&cut, LEVEL, "options.configBlackBoard", "array");
    load_fields(
        LEVEL,
        "/options",
        &[
            ("maxPlayTime", json!(1)),
            ("functionDisableMask", json!(1)),
            ("isTrainingLevel", json!(true)),
            ("moveMultiplier", json!(1)),
            ("steeringEnabled", json!(false)),
        ],
    );
    reject_fields(
        LEVEL,
        "",
        "",
        &[
            ("randomSeed", json!(-1)),
            ("runtimeData", json!({"enabled": true})),
            ("excludeCharIdList", json!(["char"])),
            ("mapId", json!("map")),
        ],
    );
    // 2A2D4BC reads these rows. Malformed contents now fail at the row rather than the container.
    let mut cut = CUT.clone();
    cut[LEVEL]["branches"] = json!({"branch": {}});
    shape(&cut, LEVEL, "branches.branch.phases", "required member");
    let mut cut = CUT.clone();
    cut[LEVEL]["enemies"] = json!([{}]);
    reject(&cut, LEVEL, "enemies[0]");
    let mut cut = CUT.clone();
    cut[LEVEL]["extraRoutes"] = json!([{}]);
    let error = Root::write(&cut).load(&PREFABS).err().unwrap();
    assert!(
        error
            .failures()
            .iter()
            .any(|e| matches!(e, Failure::Shape {path,..} if path == "extraRoutes[].motionMode")),
        "{error}"
    );
    // Malformed rows now reach their readers, not the former neutral-only guard.
    for (member, value, path, form) in [
        ("optionalRunes", json!([{}]), "optionalRunes", "object"),
        (
            "globalBuffs",
            json!([{}]),
            "globalBuffs[0].prefabKey",
            "required member",
        ),
        (
            "operaConfig",
            json!({"enabled":true}),
            "operaConfig",
            "string",
        ),
        (
            "tilesDisallowToLocate",
            json!([{"row":1}]),
            "tilesDisallowToLocate[0].col",
            "required member",
        ),
    ] {
        let mut cut = CUT.clone();
        cut[LEVEL][member] = value;
        shape(&cut, LEVEL, path, form);
    }
    load_fields(LEVEL, "/runes/0", &[("difficultyMask", json!(1))]);
}

#[test]
fn neutral_members_accept_only_null_or_their_own_empty_type() {
    for (member, empty, wrong) in [
        ("globalBuffs", json!([]), [json!(""), json!({})]),
        ("branches", json!({}), [json!([]), json!("")]),
        ("mapId", json!(""), [json!([]), json!({})]),
    ] {
        let mut cut = CUT.clone();
        for value in [Value::Null, empty] {
            cut[LEVEL][member] = value;
            loads(&cut, member);
        }
        for value in wrong {
            cut[LEVEL][member] = value;
            if member == "branches" {
                shape(&cut, LEVEL, member, "object");
            } else if member == "globalBuffs" {
                shape(&cut, LEVEL, member, "array");
            } else {
                reject(&cut, LEVEL, member);
            }
        }
    }
    let mut cut = CUT.clone();
    cut[LEVEL]["operaConfig"] = Value::Null;
    loads(&cut, "operaConfig=null");
    let level = cut[LEVEL].as_object_mut().unwrap();
    level.remove("operaConfig").unwrap();
    loads(&cut, "operaConfig absent");
    for value in [json!([]), json!({})] {
        cut[LEVEL]["operaConfig"] = value;
        shape(&cut, LEVEL, "operaConfig", "string");
    }
    cut[LEVEL]["operaConfig"] = json!("");
    assert!(
        matches!(only(Root::write(&cut).load(&PREFABS)),Failure::Refused{rule,..} if rule.text()=="require one asset key")
    );
}

#[test]
fn rejects_invalid_map_and_tile_fields() {
    reject_fields(
        LEVEL,
        "/mapData",
        "mapData.",
        &[
            ("map", json!([])),
            ("map", json!([[0], [1, 2]])),
            ("width", json!(10)),
            ("height", json!(5)),
        ],
    );
    load_fields(
        LEVEL,
        "/mapData/tiles/0",
        &[
            ("blackboard", json!([])),
            ("effects", json!([])),
            ("blackboard", json!([{"key":"other","value":1}])),
        ],
    );
    let mut cut = CUT.clone();
    cut[LEVEL]["mapData"]["tiles"][0]["blackboard"] = json!([{"key":"","value":1}]);
    reject(&cut, LEVEL, "mapData.tiles[].blackboard[0].key");
    reject_fields(
        LEVEL,
        "/mapData/tiles/0",
        "mapData.tiles[].",
        &[
            ("playerSideMask", json!(256)),
            ("passableMask", json!(4)),
            ("heightType", json!(2)),
        ],
    );
}

#[test]
fn an_edge_and_a_tile_can_say_who_passes() {
    // Below the cell that every walker of route 2 comes from.
    let edge = |row, direction, mask| {
        let pos = json!({"row": row, "col": 8});
        let mut cut = CUT.clone();
        cut[LEVEL]["mapData"]["blockEdges"] =
            json!([{"pos": pos, "direction": direction, "blockMask": mask}]);
        cut
    };
    let nodes = |cut: &Value| {
        let stage = Root::write(cut).load(&PREFABS).unwrap();
        let cells = (0..6).flat_map(|row| (0..9).map(move |col| GridPosition { row, col }));
        let nodes = cells.map(|at| stage.route_node(2, RouteMap::Target, at));
        nodes
            .map(|own| own.map(|own| own.distance))
            .collect::<Vec<_>>()
    };
    let open = nodes(&CUT);
    // Nobody but fliers, and nobody: `blockMask` 2 and 0.
    assert!([0, 2].iter().all(|&mask| nodes(&edge(2, 3, mask)) == open));
    let left = nodes(&edge(2, 3, 1));
    assert_ne!(left, open);
    // The same edge from the cell on its other side.
    let mut other = edge(2, 1, 1);
    other[LEVEL]["mapData"]["blockEdges"][0]["pos"]["col"] = json!(7);
    assert_eq!(nodes(&other), left);
    for (cut, field) in [(edge(2, 4, 1), "direction"), (edge(2, 3, 4), "blockMask")] {
        reject(&cut, LEVEL, &format!("mapData.blockEdges[].{field}"));
    }
    for board in [json!([]), json!([{"key": "tile_blockable", "value": 0}])] {
        load_fields(LEVEL, "/mapData/tiles/0", &[("blackboard", board)]);
    }
}

/// 2A2D7C8-854: what the level describes itself comes after its references and gives way to them.
#[test]
fn a_level_can_describe_its_own_enemies() {
    let mut cut = CUT.clone();
    let level = std::fs::read("data/gamedata/levels/activities/act23side/level_act23side_01.json").unwrap();
    let level: Value = serde_json::from_slice(&level).unwrap();
    let own = |key: &str| {
        let mut row = level["enemies"][0].clone();
        row["key"] = json!(key);
        row
    };
    cut[LEVEL].pointer_mut(SPAWN).unwrap()["key"] = json!(LURKER);
    reject(&cut, LEVEL, "waves[].fragments[].actions[].key");
    cut[LEVEL]["enemies"] = json!([own(LURKER)]);
    loads(&cut, "an enemy of the level");
    // One whose key is taken is not even read.
    let mut taken = own(SLIME);
    taken["motion"] = json!(9);
    cut[LEVEL]["enemies"].as_array_mut().unwrap().push(taken);
    loads(&cut, "one that gives way");
    cut[LEVEL]["enemies"] = json!([{}]);
    reject(&cut, LEVEL, "enemies[0]");
}

#[test]
fn a_tile_requires_a_prefab_of_a_known_class() {
    let mut cut = CUT.clone();
    for (key, rule) in [("edge", PLAIN), ("tile_missing", "require a tile prefab")] {
        cut[LEVEL]["mapData"]["tiles"][0]["tileKey"] = json!(key);
        assert_eq!(
            reject(&cut, LEVEL, &format!("mapData.tiles[].tileKey {key}")),
            rule
        );
    }
    for key in ["tile_fence", "tile_hole", "tile_telin"] {
        cut[LEVEL]["mapData"]["tiles"][0]["tileKey"] = json!(key);
        loads(&cut, key);
    }
}

#[test]
fn reads_empty_or_timed_waves_and_fragments() {
    load_fields(LEVEL, "", &[("waves", json!([]))]);
    load_fields(
        LEVEL,
        "/waves/0",
        &[
            ("preDelay", json!(1)),
            ("postDelay", json!(-1)),
            ("advancedWaveTag", json!("tag")),
            ("fragments", json!([])),
        ],
    );
    let mut cut = CUT.clone();
    cut[LEVEL]["waves"]
        .as_array_mut()
        .unwrap()
        .push(CUT[LEVEL]["waves"][0].clone());
    cut[LEVEL]["waves"][0]["maxTimeWaitingForNextWave"] = json!(0);
    loads(&cut, "timed wave");
    load_fields(
        LEVEL,
        "/waves/0/fragments/0",
        &[("actions", json!([])), ("preDelay", json!(-1))],
    );
}

const SPAWN: &str = "/waves/0/fragments/1/actions/1";
const ACTION: &str = "waves[].fragments[].actions[].";

#[test]
fn reads_action_controls_but_rejects_bad_spawn_references() {
    load_fields(
        LEVEL,
        SPAWN,
        &[
            ("actionType", json!(1)),
            ("hiddenGroup", json!("group")),
            ("randomType", json!(1)),
            ("managedByScheduler", json!(false)),
            ("dontBlockWave", json!(true)),
            ("blockFragment", json!(true)),
            ("autoDisplayEnemyInfo", json!(true)),
            ("count", json!(0)),
            ("interval", json!(-1)),
            ("preDelay", json!(-1)),
            ("preDelay", json!(0.99)),
        ],
    );
    reject_fields(
        LEVEL,
        SPAWN,
        ACTION,
        &[
            ("routeIndex", json!(0)),
            ("routeIndex", json!(10)),
            ("key", json!("unlisted")),
        ],
    );
}

#[test]
fn a_missing_story_or_a_matching_condition_requires_playback() {
    let mut cut = CUT.clone();
    cut[STORIES].as_object_mut().unwrap().remove(STORY).unwrap();
    reject(&cut, LEVEL, &format!("playback.{STORY}"));
    let mut cut = CUT.clone();
    cut[STORIES][STORY]["condition"]["requiredStages"] = json!([]);
    reject(&cut, LEVEL, &format!("playback.{STORY}"));
}

#[test]
fn rejects_unsupported_routes_and_unreachable_legs() {
    reject_fields(
        LEVEL,
        "/routes/2",
        "routes[].",
        &[
            ("startPosition", json!({"row":2,"col":9})),
            ("endPosition", json!({"row":-1,"col":0})),
        ],
    );
    load_fields(
        LEVEL,
        "/routes/2",
        &[
            ("allowDiagonalMove", json!(false)),
            ("visitEveryTileCenter", json!(true)),
            ("spawnOffset", json!({"x":0,"y":1})),
            ("spawnRandomRange", json!({"x":-1,"y":0})),
            ("spawnRandomRange", json!({"x":0.6,"y":0})),
            ("startPosition", json!({"row":3,"col":2})),
        ],
    );
    // 29795D4 needs BossRush; the two schedule-clock waits need no special mode.
    load_fields(
        LEVEL,
        "/routes/2/checkpoints/0",
        &[("type", json!(3)), ("type", json!(4))],
    );
    reject_fields(
        LEVEL,
        "/routes/2/checkpoints/0",
        "routes[].checkpoints[].",
        &[("type", json!(9)), ("position", json!({"row":6,"col":0}))],
    );
    load_fields(
        LEVEL,
        "/routes/2/checkpoints/0",
        &[
            ("type", json!(2)),
            ("position", json!({"row":3,"col":2})),
            ("reachOffset", json!({"x":1,"y":0})),
            ("reachDistance", json!(1)),
            ("randomizeReachOffset", json!(true)),
        ],
    );
}

#[test]
fn null_checkpoints_leave_only_the_target_map() {
    let mut cut = CUT.clone();
    cut[LEVEL]["routes"][2]["checkpoints"] = Value::Null;
    let stage = Root::write(&cut).load(&PREFABS).unwrap();
    let start = GridPosition { row: 2, col: 8 };
    assert!(stage.route_node(2, RouteMap::Target, start).is_some());
    assert_eq!(stage.route_node(2, RouteMap::Checkpoint(0), start), None);
}

#[test]
fn a_wait_may_be_empty_and_come_first() {
    load_fields(LEVEL, "/routes/9/checkpoints/1", &[("time", json!(0))]);
    let mut cut = CUT.clone();
    cut[LEVEL]["routes"][9]["checkpoints"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    loads(&cut, "a wait before every move");
}

const OVERRIDE: &str = "/enemyDbRefs/1/overwrittenData";
const ENEMY: &str = "/enemies/0/value/0/enemyData";

#[test]
fn a_reference_takes_any_level_that_the_database_has_and_overwrites_it() {
    let mut cut = CUT.clone();
    cut[LEVEL]["enemyDbRefs"][0]["useDb"] = json!(false);
    reject(&cut, LEVEL, "enemyDbRefs[0].overwrittenData");
    let mut cut = CUT.clone();
    cut[LEVEL]["enemyDbRefs"][0]["level"] = json!(2);
    reject(&cut, DB, SLIME);
    load_fields(LEVEL, "/enemyDbRefs/0", &[("level", json!(1))]);
    load_fields(
        LEVEL,
        OVERRIDE,
        &[
            ("prefabKey", json!({"m_defined":true,"m_value":DEMON})),
            ("lifePointReduce", json!({"m_defined":true,"m_value":2})),
            ("motion", json!({"m_defined":true,"m_value":1})),
            ("notCountInTotal", json!({"m_defined":true,"m_value":false})),
            ("skills", json!([])),
            ("talentBlackboard", json!([])),
        ],
    );
    load_fields(
        LEVEL,
        "/enemyDbRefs/1/overwrittenData/attributes",
        &[("moveSpeed", json!({"m_defined":true,"m_value":1.0}))],
    );
}

#[test]
fn rejects_unsupported_enemy_data() {
    reject_fields(
        DB,
        ENEMY,
        "enemy_1007_slime.value[0].enemyData.",
        &[
            ("lifePointReduce", json!({"m_defined":true,"m_value":-1})),
            ("levelType", json!({"m_defined":true,"m_value":3})),
        ],
    );
    // 442F7D4 and 4073B74: nothing else stands in for it.
    let mut cut = CUT.clone();
    cut[DB].pointer_mut(ENEMY).unwrap()["prefabKey"] = json!({"m_defined":false});
    reject(&cut, DB, "enemy_1007_slime.value[0].enemyData.prefabKey");
    let mut cut = CUT.clone();
    cut[DB].pointer_mut(ENEMY).unwrap()["notCountInTotal"] =
        json!({"m_defined":true,"m_value":true});
    loads(&cut, "enemy_1007_slime.notCountInTotal");
    load_fields(
        DB,
        ENEMY,
        &[
            ("prefabKey", json!({"m_defined":true,"m_value":DEMON})),
            ("skills", json!([])),
            ("talentBlackboard", json!([])),
            ("lifePointReduce", json!({"m_defined":false,"m_value":1})),
            ("motion", json!({"m_defined":true,"m_value":1})),
            ("motion", json!({"m_defined":false,"m_value":0})),
        ],
    );
    load_fields(
        DB,
        "/enemies/0/value/0/enemyData/attributes",
        &[
            ("moveSpeed", json!({"m_defined":true,"m_value":0})),
            ("moveSpeed", json!({"m_defined":true,"m_value":4})),
        ],
    );
}

#[test]
fn hit_rates_are_supported_in_the_database_and_the_stage_override() {
    let rate = |value: f32| json!({"m_defined": true, "m_value": value});
    for name in ["damageHitratePhysical", "damageHitrateMagical"] {
        let mut cut = CUT.clone();
        cut[DB]["enemies"][0]["value"][0]["enemyData"]["attributes"][name] = rate(0.5);
        loads(&cut, name);
        cut[LEVEL]["enemyDbRefs"][1]["overwrittenData"]["attributes"][name] = rate(0.0);
        loads(&cut, name);
    }
    // Only the last layer that defines it counts.
    let mut cut = CUT.clone();
    let id = cut[LEVEL]["enemyDbRefs"][1]["id"].clone();
    let rows = cut[DB]["enemies"].as_array_mut().unwrap();
    let row = rows.iter_mut().find(|row| row["key"] == id).unwrap();
    row["value"][0]["enemyData"]["attributes"]["damageHitratePhysical"] = rate(0.5);
    cut[LEVEL]["enemyDbRefs"][1]["overwrittenData"]["attributes"]["damageHitratePhysical"] =
        rate(1.0);
    loads(&cut, "rate restored by the stage");
}

fn with_extra_ref(id: &str) -> Value {
    let mut cut = CUT.clone();
    let mut entry = cut[LEVEL]["enemyDbRefs"][0].clone();
    entry["id"] = json!(id);
    cut[LEVEL]["enemyDbRefs"]
        .as_array_mut()
        .unwrap()
        .push(entry);
    cut
}

#[test]
fn enemies_have_distinct_ids_and_may_share_a_prefab() {
    reject(&with_extra_ref(SLIME), LEVEL, "enemyDbRefs[2]");
    let mut cut = with_extra_ref(LURKER);
    cut[DB]["enemies"][2]["value"][0]["enemyData"]["prefabKey"]["m_value"] = json!(SLIME);
    cut[LEVEL].pointer_mut(SPAWN).unwrap()["key"] = json!(LURKER);
    loads(&cut, "two of one prefab");
}

#[test]
fn spawn_requires_an_admitted_prefab() {
    // Enemy._ignoreBlockMode in schema order.
    let (_root, data) = edited(SABER, |r| r[2][2][49] = json!(1));
    let manifest = format!("{}/manifest.json", common::PREFAB_DIR);
    let error = Root::write(&CUT).load(&data).err().unwrap().to_string();
    let expected = "manifest.json: enemy_1002_nsabr._ignoreBlockMode: ";
    assert!(error.contains(expected), "{error}");
    let missing: Value =
        serde_json::from_str(&CUT.to_string().replace(SLIME, "enemy_missing")).unwrap();
    assert_eq!(
        reject(&missing, &manifest, "enemy enemy_missing"),
        "SPAWN requires an enemy prefab"
    );
}

const FORBIDDEN: &str = "mapData.tiles[].tileKey tile_forbidden";
const PLAIN: &str = "require a single known tile with zero heights";

fn edited(key: &str, edit: impl FnOnce(&mut Value)) -> (Root, PrefabData) {
    let (root, mut manifest) = export(
        &[SABER, SLIME, DEMON],
        &[
            "tile_end",
            "tile_forbidden",
            "tile_road",
            "tile_start",
            "tile_wall",
        ],
    );
    let entry = manifest["prefabs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["key"] == key)
        .unwrap();
    let text = PREFABS
        .enemy_record(key)
        .or_else(|| PREFABS.tile_record(key))
        .unwrap();
    let mut record: Value = serde_json::from_str(text).unwrap();
    let before = record.to_string();
    edit(&mut record);
    let changed = record.to_string();
    assert_ne!(before, changed, "{key}");
    replace(&root, entry, &changed);
    save(&root, &manifest);
    let data = PrefabData::open(&root.0).unwrap();
    (root, data)
}

#[test]
fn plain_tile_accepts_a_key_override_and_forced_collider_but_not_height_changes() {
    for (slot, value) in [(4, json!("tile_floor")), (7, json!(1))] {
        let (_root, data) = edited("tile_forbidden", |r| r[2][2][slot] = value);
        Root::write(&CUT).load(&data).unwrap();
    }
    for (slot, bad) in [
        (5, json!("3f800000")),
        (5, json!("80000000")),
        (6, json!("3f800000")),
    ] {
        let (_root, data) = edited("tile_forbidden", |r| r[2][2][slot] = bad);
        assert_eq!(refusal(&CUT, &data, LEVEL, FORBIDDEN), Ok(PLAIN));
    }
    let (_root, extra) = edited("tile_forbidden", |r| duplicate_root_component(r, 2));
    assert_eq!(refusal(&CUT, &extra, LEVEL, FORBIDDEN), Ok(PLAIN));
    let (_root, data) = edited("tile_forbidden", |r| {
        let mut child: Value =
            serde_json::from_str(PREFABS.tile_record("tile_floor").unwrap()).unwrap();
        child[0][2][0].as_array_mut().unwrap().truncate(1);
        child[1][2][5] = json!([0, r[1][0]]);
        r[1][2][4] = json!([[0, child[1][0]]]);
        r.as_array_mut()
            .unwrap()
            .extend(child.as_array_mut().unwrap().drain(..2));
    });
    assert_eq!(refusal(&CUT, &data, LEVEL, FORBIDDEN), Ok(PLAIN));
}

fn unknown(file: &str, pointer: &str, parent: &str) {
    let name = if parent.is_empty() {
        "future".into()
    } else {
        format!("{parent}.future")
    };
    for value in [Value::Null, json!({"m_defined":true,"m_value":1})] {
        let mut cut = CUT.clone();
        cut[file].pointer_mut(pointer).unwrap()["future"] = value;
        shape(&cut, file, &name, "known field");
    }
}

#[track_caller]
fn shape(cut: &Value, file: &str, name: &str, form: &str) {
    let root = Root::write(cut);
    let (actual, path, expected) = match only(root.load(&PREFABS)) {
        Failure::Shape {
            file,
            path,
            expected,
        } => (file, path, expected),
        Failure::Unread { file, path } => (file, path, "known field"),
        other => panic!("{file}:{name}: expected Shape or Unread, got {other:?}"),
    };
    assert_eq!(actual, root.0.join(file), "{name}");
    assert_eq!(path, name);
    assert_eq!(expected, form, "{name}");
}

#[test]
fn unknown_global_table_members_fail_at_open() {
    for file in [STAGES, MISC, SCRIPTS, DB] {
        for value in [Value::Null, json!({"m_defined":true,"m_value":1})] {
            let mut cut = CUT.clone();
            cut[file]["future"] = value;
            let root = Root::write(&cut);
            match only(GameData::open(&root.0)) {
                Failure::Unread { file: actual, path } => {
                    assert_eq!(actual, root.0.join(file));
                    assert_eq!(path, "future");
                }
                other => panic!("{file}: expected Unread at open, got {other:?}"),
            }
        }
    }
}

#[test]
fn unknown_table_and_story_members_are_shape_errors() {
    unknown(STAGES, "/stages/main_00-01", "stages[main_00-01]");
    let mut cut = CUT.clone();
    cut[STAGES]["stages"][ID]["futureRewardList"] = json!([]);
    shape(
        &cut,
        STAGES,
        "stages[main_00-01].futureRewardList",
        "known field",
    );
    for (pointer, path) in [
        ("", ""),
        ("/condition", ".condition"),
        ("/condition/requiredStages/0", ".condition.requiredStages[]"),
    ] {
        unknown(
            STORIES,
            &format!("/obt~1tutorial~1level~1main_00-01{pointer}"),
            &format!("[{STORY}]{path}"),
        );
    }
}

#[test]
fn unknown_level_members_are_shape_errors_even_on_unused_routes() {
    for (pointer, path) in [
        ("", ""),
        ("/options", "options"),
        ("/predefines", "predefines"),
        ("/mapData", "mapData"),
        ("/mapData/tiles/0", "mapData.tiles[]"),
        ("/waves/0", "waves[]"),
        ("/waves/0/fragments/1", "waves[].fragments[]"),
        (SPAWN, "waves[].fragments[].actions[]"),
        ("/routes/0", "routes[]"),
        ("/routes/2", "routes[]"),
        ("/routes/2/startPosition", "routes[].startPosition"),
        ("/routes/2/spawnOffset", "routes[].spawnOffset"),
        ("/routes/2/checkpoints/0", "routes[].checkpoints[]"),
        ("/enemyDbRefs/0", "enemyDbRefs[0]"),
    ] {
        unknown(LEVEL, pointer, path);
    }
}

#[test]
fn unknown_enemy_row_and_wrapper_members_are_shape_errors_even_when_null() {
    for (pointer, path) in [
        ("/enemies/0", "enemies[]"),
        ("/enemies/0/value/0", "enemy_1007_slime.value[0]"),
        (
            "/enemies/0/value/0/enemyData/motion",
            "enemy_1007_slime.value[0].enemyData.motion",
        ),
        (
            "/enemies/0/value/0/enemyData/prefabKey",
            "enemy_1007_slime.value[0].enemyData.prefabKey",
        ),
    ] {
        unknown(DB, pointer, path);
    }
}

#[test]
fn valued_unknown_enemy_members_are_shape_errors() {
    for (file, pointer, path) in [
        (LEVEL, OVERRIDE, "enemyDbRefs[1].overwrittenData"),
        (
            LEVEL,
            "/enemyDbRefs/1/overwrittenData/attributes",
            "enemyDbRefs[1].overwrittenData.attributes",
        ),
        (DB, ENEMY, "enemy_1007_slime.value[0].enemyData"),
        (
            DB,
            "/enemies/0/value/0/enemyData/attributes",
            "enemy_1007_slime.value[0].enemyData.attributes",
        ),
    ] {
        for value in [
            json!({"m_defined":true,"m_value":1}),
            json!(0),
            json!(false),
        ] {
            let mut cut = CUT.clone();
            cut[file].pointer_mut(pointer).unwrap()["future"] = value;
            shape(&cut, file, &format!("{path}.future"), "known field");
        }
    }
}

#[test]
fn required_members_reject_absence_and_wrong_types() {
    for (pointer, key, bad, expected) in [
        ("/options", "maxLifePoint", None, "options.maxLifePoint"),
        (
            "/options",
            "maxLifePoint",
            Some(json!("20")),
            "options.maxLifePoint",
        ),
        (
            SPAWN,
            "autoPreviewRoute",
            Some(json!(1)),
            "waves[].fragments[].actions[].autoPreviewRoute",
        ),
    ] {
        let mut cut = CUT.clone();
        let object = cut[LEVEL]
            .pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap();
        if let Some(value) = bad {
            object.insert(key.into(), value);
        } else {
            object.remove(key).unwrap();
        }
        let root = Root::write(&cut);
        match only(root.load(&PREFABS)) {
            Failure::Shape { file, path, .. } => {
                assert_eq!(file, root.0.join(LEVEL));
                assert_eq!(path, expected);
            }
            other => panic!("{expected}: expected Shape, got {other:?}"),
        }
    }
}

#[test]
fn unknown_stage_is_unsupported_at_the_stage_key() {
    let mut cut = CUT.clone();
    cut[STAGES]["stages"] = json!({});
    reject(&cut, STAGES, "stages[main_00-01]");
}

#[test]
fn missing_level_is_unsupported_at_the_stage_level_id() {
    let root = Root::write(&CUT);
    fs::remove_file(root.0.join(LEVEL)).unwrap();
    match only(root.load(&PREFABS)) {
        Failure::Refused { file, path, rule } => {
            assert_eq!(file, root.0.join(STAGES));
            assert_eq!(path, "stages[main_00-01].levelId");
            assert_eq!(
                rule.text(),
                "require an existing level file at levels/<levelId in lower case>.json"
            );
        }
        other => panic!("expected Refused, got {other:?}"),
    }
}

#[test]
fn level_io_errors_other_than_not_found_remain_read_errors() {
    let root = Root::write(&CUT);
    let level = root.0.join(LEVEL);
    fs::remove_file(&level).unwrap();
    fs::create_dir(&level).unwrap();
    match only(root.load(&PREFABS)) {
        Failure::Read { path, source } => {
            assert_eq!(path, level);
            assert_eq!(source.kind(), std::io::ErrorKind::IsADirectory);
        }
        other => panic!("expected Read, got {other:?}"),
    }
}

#[test]
fn malformed_level_preserves_syntax_error_and_path() {
    let root = Root::write(&CUT);
    fs::write(root.0.join(LEVEL), "{").unwrap();
    match only(root.load(&PREFABS)) {
        Failure::Syntax { path, source } => {
            assert_eq!(path, root.0.join(LEVEL));
            assert!(source.is::<serde_json::Error>());
        }
        other => panic!("expected Syntax, got {other:?}"),
    }
}

#[test]
fn ignored_fields_accept_any_value() {
    for (file, pointer, value) in [
        (LEVEL, "/bgmEvent", json!("other")),
        (STAGES, "/stages/main_00-01/apCost", json!(7)),
        (STAGES, "/stages/main_00-01/name", json!("editor")),
        (
            STORIES,
            "/obt~1tutorial~1level~1main_00-01/videoResource",
            json!(true),
        ),
        (DB, "/enemies/1/value/0/enemyData/name", json!("editor")),
        (
            DB,
            "/enemies/1/value/0/enemyData/attributes/maxHp/m_value",
            json!(12345),
        ),
        (LEVEL, "/routes/2/checkpoints/0/time", json!(7)),
        (
            LEVEL,
            "/enemyDbRefs/1/overwrittenData/motion/m_value",
            json!(1),
        ),
        (
            LEVEL,
            "/enemyDbRefs/1/overwrittenData/attributes/def/m_value",
            json!(31),
        ),
        (LEVEL, "/options/initialCost", json!(20)),
        (LEVEL, "/mapData/tiles/0/heightType", json!(0)),
        (LEVEL, "/waves/0/fragments/1/actions/1/isValid", json!(true)),
        (LEVEL, "/waves/0/fragments/0/actions/0/count", json!(0)),
        (LEVEL, "/waves/0/fragments/1/actions/0/key", json!("other")),
        (LEVEL, "/routes/0/allowDiagonalMove", json!(false)),
        (LEVEL, "/routes/0/startPosition/row", json!(1)),
    ] {
        let mut cut = CUT.clone();
        let field = cut[file].pointer_mut(pointer).unwrap();
        assert_ne!(*field, value, "{pointer}");
        *field = value;
        loads(&cut, pointer);
    }
    for (file, pointer, member, value) in [
        (LEVEL, "/waves/0", "name", json!("editor")),
        (LEVEL, "/waves/0/fragments/0", "name", json!("editor")),
        (
            STAGES,
            "/stages/main_00-01",
            "sixStarStageId",
            json!("main_15-03#s"),
        ),
        (
            STAGES,
            "/stages/main_00-01",
            "sixStarDisplayRewardList",
            json!([{"id": "4002", "count": 1, "type": "DIAMOND"}]),
        ),
    ] {
        let mut cut = CUT.clone();
        cut[file].pointer_mut(pointer).unwrap()[member] = value;
        loads(&cut, &format!("{pointer}/{member}"));
    }
}

#[test]
fn enemy_members_are_required_unless_real_overrides_omit_them() {
    let without = |file: &str, pointer: &str, member: &str| {
        let mut cut = CUT.clone();
        let (parent, name) = member.rsplit_once('.').unwrap_or(("", member));
        let mut object = cut[file].pointer_mut(pointer).unwrap();
        if !parent.is_empty() {
            object = &mut object[parent];
        }
        object.as_object_mut().unwrap().remove(name).unwrap();
        cut
    };
    let row = "enemy_1007_slime.value[0].enemyData";
    let omitted = [
        "motion",
        "notCountInTotal",
        "attributes.tauntLevel",
        "attributes.epDamageResistance",
        "attributes.damageHitratePhysical",
        "attributes.epBreakRecoverSpeed",
        "attributes.blockVolume",
    ];
    for member in ["attributes.maxHp", "rangeRadius"] {
        let path = format!("{row}.{member}");
        shape(&without(DB, ENEMY, member), DB, &path, "required member");
        let path = format!("enemyDbRefs[1].overwrittenData.{member}");
        let cut = without(LEVEL, OVERRIDE, member);
        shape(&cut, LEVEL, &path, "required member");
    }
    for member in omitted {
        let path = format!("{row}.{member}");
        shape(&without(DB, ENEMY, member), DB, &path, "required member");
        loads(&without(LEVEL, OVERRIDE, member), member);
    }
}

#[test]
fn valueless_unknown_enemy_members_are_accepted() {
    for (file, pointer) in [(LEVEL, OVERRIDE), (DB, ENEMY)] {
        for suffix in ["", "/attributes"] {
            for value in [
                Value::Null,
                json!({"m_defined":false}),
                json!({"m_defined":false,"m_value":3}),
            ] {
                let mut cut = CUT.clone();
                let path = format!("{pointer}{suffix}");
                cut[file].pointer_mut(&path).unwrap()["future"] = value;
                loads(&cut, &path);
            }
        }
    }
}

#[test]
fn an_unused_enemy_still_needs_a_prefab_for_the_temporary_body() {
    let mut cut = with_extra_ref("unused");
    let overrides = CUT[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
    cut[LEVEL]["enemyDbRefs"][2]["overwrittenData"] = overrides;
    reject(&cut, DB, "unused");
    // By its own data alone it is an enemy whose prefab is not there.
    let own = &mut cut[LEVEL]["enemyDbRefs"][2];
    own["useDb"] = json!(false);
    own["overwrittenData"]["prefabKey"] = json!({"m_defined": true, "m_value": "unused"});
    // 2A2DCA0 also needs a prefab for a row that no main wave names.
    let error = Root::write(&cut).load(&PREFABS).err().unwrap();
    assert!(
        matches!(error.failures(), [Failure::Refused {path, rule, ..}] if path == "enemy unused" && rule.text() == "SPAWN requires an enemy prefab"),
        "{error}"
    );
}

#[track_caller]
fn loads(cut: &Value, case: &str) {
    if let Err(e) = Root::write(cut).load(&PREFABS) {
        panic!("{case}: {e}");
    }
}

#[test]
fn only_selected_presets_require_their_fields_and_prefabs() {
    for (list, name) in [
        ("tokenInsts", "predefines"),
        ("characterCards", "hardPredefines"),
    ] {
        let mut cut = CUT.clone();
        cut[LEVEL][name] = json!({
            "characterInsts": [], "tokenInsts": [], "characterCards": [], "tokenCards": [],
        });
        loads(&cut, "empty lists");
        let unit = |key: &str| json!({"inst": {"characterKey": key}, "hidden": false});
        cut[LEVEL][name][list] = json!([unit("trap_a"), unit("trap_b")]);
        // 4725BA4 chooses hard cards only on a four-star hard training run.
        if name == "hardPredefines" {
            loads(&cut, "hard cards not selected");
            continue;
        }
        let error = Root::write(&cut).load(&PREFABS).err().unwrap();
        assert_eq!(error.failures().len(), 2);
        for (i, e) in error.failures().iter().enumerate() {
            assert!(
                matches!(e,Failure::Shape{path,..} if path==&format!("{name}.{list}[{i}].skillIndex")),
                "{e}"
            );
        }
    }
    Stage::load(&MIRROR, "main_05-09", &PREFABS).unwrap();
}
