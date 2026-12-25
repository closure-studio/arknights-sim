use crate::common::export::{duplicate_root_component, export, replace, save};
use crate::common::{
    self, BREAKS, CUT, DB, ID, LEVEL, LURKER, MIRROR, MISC, PREFABS, Root, SABER, SCRIPTS, SLIME,
    STAGES, STORIES, STORY, only,
};
use arknights_sim::stage::{Failure, GameData, GridPosition, PrefabData, RouteMap, Stage};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

#[test]
fn exactly_eighteen_stages_load() {
    let mut ids = Vec::new();
    let mut count = 0;
    for id in MIRROR.stage_ids() {
        count += 1;
        if let Ok(stage) = Stage::load(&MIRROR, id, &PREFABS) {
            assert_eq!(stage.stage_id(), id);
            ids.push(id);
        }
    }
    assert_eq!(count, 3720);
    ids.sort_unstable();
    assert_eq!(
        ids,
        [
            "main_00-01",
            "main_00-02",
            "main_00-04",
            "main_00-05",
            "main_00-08",
            "main_00-09",
            "main_00-10",
            "main_01-01",
            "main_01-04",
            "main_01-09",
            "main_01-10",
            "main_02-01",
            "main_04-02",
            "main_06-01",
            "wk_armor_1",
            "wk_armor_2",
            "wk_armor_3",
            "wk_melee_1",
        ]
    );
}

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

#[track_caller]
fn reject(cut: &Value, prefabs: &PrefabData, file: &str, path: &str) -> &'static str {
    let root = Root::write(cut);
    let case = cut[file]
        .get(path)
        .map_or_else(|| path.to_owned(), |v| format!("{path}={v}"));
    let expected = root.0.join(file);
    match only(root.load(prefabs)) {
        Failure::Refused {
            file,
            path: actual,
            rule,
        } => {
            assert_eq!(file, expected, "{case}");
            assert_eq!(actual, path, "{case}");
            rule.text()
        }
        other => panic!("{file}:{case}: expected Refused, got {other:?}"),
    }
}

fn reject_fields(file: &str, pointer: &str, prefix: &str, edits: &[(&str, Value)]) {
    for (member, value) in edits {
        let mut cut = CUT.clone();
        let field = &mut cut[file].pointer_mut(pointer).unwrap()[*member];
        assert_ne!(field, value, "{pointer}/{member}");
        *field = value.clone();
        reject(&cut, &PREFABS, file, &format!("{prefix}{member}"));
    }
}

#[test]
fn rejects_unsupported_stage_rows() {
    reject_fields(
        STAGES,
        "/stages/main_00-01",
        "stages[main_00-01].",
        &[
            ("stageId", json!("other")),
            ("levelId", Value::Null),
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
    let error = Stage::load(&MIRROR, "main_15-03", &PREFABS).err().unwrap();
    let error = error.to_string();
    assert!(error.contains(": runes[].difficultyMask: "), "{error}");
}

#[test]
fn rejects_stage_overrides_and_scripts() {
    reject_fields(
        STAGES,
        "",
        "",
        &[
            ("spNormalStageIdFor4StarList", json!([ID])),
            ("actCustomStageDatas", json!({ID: {}})),
            ("stageStartConds", json!({ID: {}})),
            ("runeStageGroups", json!({ID: {}})),
        ],
    );
    let mut cut = CUT.clone();
    cut[MISC]["levelScenePairs"]["OBT/MAIN/LEVEL_MAIN_00-01"] = json!("redirect");
    reject(&cut, &PREFABS, STAGES, "stages[main_00-01].levelId");
    reject_fields(
        SCRIPTS,
        "",
        "",
        &[
            ("levelScriptDataLevelDict", json!({"level_main_00-01": {}})),
            ("levelScriptDataEnemyDict", json!({SLIME: {}})),
            ("levelScriptDataGameModeDict", json!({"MAIN": {}})),
            ("levelScriptDataMiscList", json!([{}])),
            ("levelScriptDataCharacterDict", json!({"char": {}})),
        ],
    );
    // Only an unspawned reference can resolve to a prefab other than its id.
    let mut cut = with_extra_ref(LURKER);
    let prefab = "unused_prefab";
    cut[DB]["enemies"][2]["value"][0]["enemyData"]["prefabKey"]["m_value"] = json!(prefab);
    Root::write(&cut).load(&PREFABS).unwrap();
    for key in [LURKER, prefab] {
        cut[SCRIPTS]["levelScriptDataEnemyDict"] = json!({key: {}});
        reject(&cut, &PREFABS, SCRIPTS, "levelScriptDataEnemyDict");
    }
}

#[test]
fn rejects_unsupported_options_and_level_mechanics() {
    reject_fields(
        LEVEL,
        "/options",
        "options.",
        &[
            ("maxLifePoint", json!(0)),
            ("moveMultiplier", json!(1)),
            ("steeringEnabled", json!(false)),
            ("maxPlayTime", json!(1)),
            ("configBlackBoard", json!({})),
            ("functionDisableMask", json!(1)),
            ("isTrainingLevel", json!(true)),
        ],
    );
    reject_fields(
        LEVEL,
        "",
        "",
        &[
            ("randomSeed", json!(-1)),
            ("optionalRunes", json!([{}])),
            ("globalBuffs", json!([{}])),
            ("branches", json!({"branch": {}})),
            ("extraRoutes", json!([{}])),
            ("enemies", json!([{}])),
            ("operaConfig", json!({"enabled": true})),
            ("runtimeData", json!({"enabled": true})),
            ("excludeCharIdList", json!(["char"])),
            ("mapId", json!("map")),
            ("tilesDisallowToLocate", json!([{}])),
            ("cameraPlugin", json!("plugin")),
        ],
    );
    reject_fields(
        LEVEL,
        "/runes/0",
        "runes[].",
        &[("difficultyMask", json!(1))],
    );
}

#[test]
fn neutral_members_accept_only_null_or_their_own_empty_type() {
    for (member, empty, wrong) in [
        ("globalBuffs", json!([]), [json!(""), json!({})]),
        ("branches", json!({}), [json!([]), json!("")]),
        ("cameraPlugin", json!(""), [json!([]), json!({})]),
        ("mapId", json!(""), [json!([]), json!({})]),
    ] {
        let mut cut = CUT.clone();
        for value in [Value::Null, empty] {
            cut[LEVEL][member] = value;
            loads(&cut, member);
        }
        for value in wrong {
            cut[LEVEL][member] = value;
            reject(&cut, &PREFABS, LEVEL, member);
        }
    }
    let mut cut = CUT.clone();
    cut[LEVEL]["operaConfig"] = Value::Null;
    loads(&cut, "operaConfig=null");
    let level = cut[LEVEL].as_object_mut().unwrap();
    level.remove("operaConfig").unwrap();
    loads(&cut, "operaConfig absent");
    for value in [json!(""), json!([]), json!({})] {
        cut[LEVEL]["operaConfig"] = value;
        assert_eq!(
            reject(&cut, &PREFABS, LEVEL, "operaConfig"),
            "require null",
            "operaConfig={}",
            cut[LEVEL]["operaConfig"]
        );
    }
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
            ("blockEdges", json!([{}])),
            ("width", json!(10)),
            ("height", json!(5)),
        ],
    );
    reject_fields(
        LEVEL,
        "/mapData/tiles/0",
        "mapData.tiles[].",
        &[
            ("blackboard", json!([])),
            ("effects", json!([])),
            ("playerSideMask", json!(1)),
            ("passableMask", json!(4)),
            ("heightType", json!(2)),
        ],
    );
}

#[test]
fn tiles_require_both_a_plain_prefab_and_a_runtime_witness() {
    let mut cut = CUT.clone();
    for (key, rule) in [
        ("tile_hole", PLAIN),
        ("edge", PLAIN),
        ("tile_telin", "require a tile key witnessed at runtime"),
        ("tile_missing", "require a tile prefab"),
    ] {
        cut[LEVEL]["mapData"]["tiles"][0]["tileKey"] = json!(key);
        assert_eq!(
            reject(
                &cut,
                &PREFABS,
                LEVEL,
                &format!("mapData.tiles[].tileKey {key}")
            ),
            rule
        );
    }
    cut[LEVEL]["mapData"]["tiles"][0]["tileKey"] = json!("tile_fence");
    Root::write(&cut).load(&PREFABS).unwrap();
}

#[test]
fn rejects_empty_or_timed_waves_and_fragments() {
    reject_fields(LEVEL, "", "", &[("waves", json!([]))]);
    reject_fields(
        LEVEL,
        "/waves/0",
        "waves[].",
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
    reject(&cut, &PREFABS, LEVEL, "waves[].maxTimeWaitingForNextWave");
    reject_fields(
        LEVEL,
        "/waves/0/fragments/0",
        "waves[].fragments[].",
        &[("actions", json!([])), ("preDelay", json!(-1))],
    );
}

const SPAWN: &str = "/waves/0/fragments/1/actions/1";
const ACTION: &str = "waves[].fragments[].actions[].";

#[test]
fn rejects_unsupported_actions_and_spawn_parameters() {
    reject_fields(
        LEVEL,
        SPAWN,
        ACTION,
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
            ("routeIndex", json!(0)),
            ("routeIndex", json!(10)),
            ("key", json!("unlisted")),
        ],
    );
}

#[test]
fn story_requires_a_row_and_the_cleared_stage_condition() {
    let mut cut = CUT.clone();
    cut[STORIES].as_object_mut().unwrap().remove(STORY).unwrap();
    reject(&cut, &PREFABS, LEVEL, "waves[].fragments[].actions[].key");
    let mut cut = CUT.clone();
    cut[STORIES][STORY]["condition"]["requiredStages"] = json!([]);
    reject(
        &cut,
        &PREFABS,
        STORIES,
        "[obt/tutorial/level/main_00-01].condition.requiredStages",
    );
}

#[test]
fn rejects_unsupported_routes_and_unreachable_legs() {
    reject_fields(
        LEVEL,
        "/routes/2",
        "routes[].",
        &[
            ("allowDiagonalMove", json!(false)),
            ("visitEveryTileCenter", json!(true)),
            ("spawnOffset", json!({"x":0,"y":1})),
            ("spawnRandomRange", json!({"x":-1,"y":0})),
            ("startPosition", json!({"row":2,"col":9})),
            ("endPosition", json!({"row":-1,"col":0})),
            ("startPosition", json!({"row":3,"col":2})),
        ],
    );
    reject_fields(
        LEVEL,
        "/routes/2/checkpoints/0",
        "routes[].checkpoints[].",
        &[
            ("type", json!(2)),
            ("position", json!({"row":6,"col":0})),
            ("position", json!({"row":3,"col":2})),
            ("reachOffset", json!({"x":1,"y":0})),
            ("reachDistance", json!(1)),
            ("randomizeReachOffset", json!(true)),
        ],
    );
}

#[test]
fn used_route_spawn_jitter_is_at_most_half_a_cell_per_axis() {
    // The upper bound is inclusive on both axes.
    for axis in ["x", "y"] {
        let mut cut = CUT.clone();
        eprintln!("L2 routes[2].spawnRandomRange.{axis}=0.6");
        cut[LEVEL]["routes"][2]["spawnRandomRange"][axis] = json!(0.6);
        assert_eq!(
            reject(&cut, &PREFABS, LEVEL, "routes[].spawnRandomRange"),
            "require x and y at most 0.5",
            "L2 {axis}=0.6"
        );
    }
    let mut cut = CUT.clone();
    cut[LEVEL]["routes"][2]["spawnRandomRange"] = json!({"x":0.5,"y":0.5});
    Root::write(&cut).load(&PREFABS).expect("L2 x=y=0.5");

    let mut cut = CUT.clone();
    cut[LEVEL]["routes"][0]["spawnRandomRange"]["x"] = json!(0.6);
    Root::write(&cut)
        .load(&PREFABS)
        .expect("L2 unused route 0 x=0.6");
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
fn wait_requires_positive_time_and_a_preceding_move() {
    reject_fields(
        LEVEL,
        "/routes/9/checkpoints/1",
        "routes[].checkpoints[].",
        &[("time", json!(0))],
    );
    let mut cut = CUT.clone();
    cut[LEVEL]["routes"][9]["checkpoints"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    reject(&cut, &PREFABS, LEVEL, "routes[].checkpoints[].type");
}

const OVERRIDE: &str = "/enemyDbRefs/1/overwrittenData";
const ENEMY: &str = "/enemies/0/value/0/enemyData";

#[test]
fn spawns_require_unmodified_database_level_zero() {
    reject_fields(
        LEVEL,
        "/enemyDbRefs/0",
        "enemyDbRefs[0].",
        &[("useDb", json!(false)), ("level", json!(1))],
    );
    let mut cut = CUT.clone();
    cut[DB]["enemies"][0]["value"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    reject(&cut, &PREFABS, LEVEL, "enemyDbRefs[0].level");
    reject_fields(
        LEVEL,
        OVERRIDE,
        "enemyDbRefs[1].overwrittenData.",
        &[
            ("prefabKey", json!({"m_defined":true,"m_value":SABER})),
            ("lifePointReduce", json!({"m_defined":true,"m_value":1})),
            ("motion", json!({"m_defined":true,"m_value":0})),
            ("notCountInTotal", json!({"m_defined":true,"m_value":false})),
            ("skills", json!([])),
            ("talentBlackboard", json!([])),
            ("spData", json!({})),
        ],
    );
    reject_fields(
        LEVEL,
        "/enemyDbRefs/1/overwrittenData/attributes",
        "enemyDbRefs[1].overwrittenData.attributes.",
        &[("moveSpeed", json!({"m_defined":true,"m_value":1.0}))],
    );
}

#[test]
fn rejects_unsupported_enemy_data_and_speed_regimes() {
    reject_fields(
        DB,
        ENEMY,
        "enemy_1007_slime.value[0].enemyData.",
        &[
            (
                "prefabKey",
                json!({"m_defined":true,"m_value":"enemy_1003_ncbow_2"}),
            ),
            ("prefabKey", json!({"m_defined":false})),
            ("skills", json!([])),
            ("talentBlackboard", json!([])),
            ("spData", json!({})),
            ("lifePointReduce", json!({"m_defined":true,"m_value":-1})),
            ("levelType", json!({"m_defined":true,"m_value":3})),
            ("lifePointReduce", json!({"m_defined":false,"m_value":1})),
            ("notCountInTotal", json!({"m_defined":true,"m_value":true})),
            ("motion", json!({"m_defined":true,"m_value":1})),
            ("motion", json!({"m_defined":false,"m_value":0})),
        ],
    );
    reject_fields(
        DB,
        "/enemies/0/value/0/enemyData/attributes",
        "enemy_1007_slime.value[0].enemyData.attributes.",
        &[
            ("moveSpeed", json!({"m_defined":true,"m_value":0})),
            ("moveSpeed", json!({"m_defined":true,"m_value":4})),
        ],
    );
}

#[test]
fn a_hit_rate_other_than_one_is_refused_where_it_is_defined() {
    let rate = |value: f32| json!({"m_defined": true, "m_value": value});
    for name in ["damageHitratePhysical", "damageHitrateMagical"] {
        reject_fields(
            DB,
            "/enemies/0/value/0/enemyData/attributes",
            "enemy_1007_slime.value[0].enemyData.attributes.",
            &[(name, rate(0.5))],
        );
        reject_fields(
            LEVEL,
            "/enemyDbRefs/1/overwrittenData/attributes",
            "enemyDbRefs[1].overwrittenData.attributes.",
            &[(name, rate(0.0))],
        );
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
fn resolved_prefabs_must_be_distinct_even_for_unused_aliases() {
    reject(&with_extra_ref(SLIME), &PREFABS, LEVEL, "enemyDbRefs[]");
    let mut cut = with_extra_ref(LURKER);
    cut[DB]["enemies"][2]["value"][0]["enemyData"]["prefabKey"]["m_value"] = json!(SLIME);
    reject(&cut, &PREFABS, LEVEL, "enemyDbRefs[]");
    let mut cut = with_extra_ref("unused");
    let mut alias = CUT[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
    alias["prefabKey"] = json!({"m_defined":true,"m_value":SLIME});
    cut[LEVEL]["enemyDbRefs"][2]["overwrittenData"] = alias;
    reject(&cut, &PREFABS, LEVEL, "enemyDbRefs[]");
}

#[test]
fn spawn_requires_an_admitted_prefab() {
    let mut cut = with_extra_ref(LURKER);
    cut[LEVEL].pointer_mut(SPAWN).unwrap()["key"] = json!(LURKER);
    let error = Root::write(&cut).load(&PREFABS).err().unwrap();
    match &error.failures()[0] {
        Failure::Admission {
            file, path, rule, ..
        } => {
            let expected = format!("{}/enemy/{LURKER}.json", common::PREFAB_DIR);
            assert_eq!(file, Path::new(&expected));
            assert_eq!(
                path,
                "enemy enemy_1009_lurker components Torappu.Battle.Abilities.AdvancedCompoundToggleChecker"
            );
            assert_eq!(*rule, 18);
        }
        other => panic!("{LURKER}: expected Admission, got {other:?}"),
    }
    let missing: Value =
        serde_json::from_str(&CUT.to_string().replace(SLIME, "enemy_missing")).unwrap();
    assert_eq!(
        reject(
            &missing,
            &PREFABS,
            &format!("{}/manifest.json", common::PREFAB_DIR),
            "enemy enemy_missing"
        ),
        "SPAWN requires an enemy prefab"
    );
}

const FORBIDDEN: &str = "mapData.tiles[].tileKey tile_forbidden";
const PLAIN: &str =
    "require a single base Tile with matching key, zero heights and no forced collider";

fn edited(key: &str, edit: impl FnOnce(&mut Value)) -> PrefabData {
    let (root, mut manifest) = export(
        &[SABER, SLIME, common::DEMON],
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
    PrefabData::open(&root.0).unwrap()
}

#[test]
fn plain_tile_requires_matching_key_single_node_class_and_zero_heights() {
    // Tile._tileKey, _height, _locateHeightOffset, _forceBoxCollider in schema order.
    for (slot, bad) in [
        (4, json!("tile_floor")),
        (5, json!("3f800000")),
        (5, json!("80000000")),
        (6, json!("3f800000")),
        (7, json!(1)),
    ] {
        let data = edited("tile_forbidden", |r| r[2][2][slot] = bad);
        assert_eq!(reject(&CUT, &data, LEVEL, FORBIDDEN), PLAIN);
    }
    let extra = edited("tile_forbidden", |r| duplicate_root_component(r, 2));
    assert_eq!(reject(&CUT, &extra, LEVEL, FORBIDDEN), PLAIN);
    let data = edited("tile_forbidden", |r| {
        let mut child: Value =
            serde_json::from_str(PREFABS.tile_record("tile_floor").unwrap()).unwrap();
        child[0][2][0].as_array_mut().unwrap().truncate(1);
        child[1][2][5] = json!([0, r[1][0]]);
        r[1][2][4] = json!([[0, child[1][0]]]);
        r.as_array_mut()
            .unwrap()
            .extend(child.as_array_mut().unwrap().drain(..2));
    });
    assert_eq!(reject(&CUT, &data, LEVEL, FORBIDDEN), PLAIN);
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
    reject(&cut, &PREFABS, STAGES, "stages[main_00-01]");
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
fn unused_enemy_overrides_skip_spawn_rules() {
    let mut cut = with_extra_ref("unused");
    let mut overrides = CUT[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
    overrides["motion"] = json!({"m_defined":true,"m_value":1});
    cut[LEVEL]["enemyDbRefs"][2]["overwrittenData"] = overrides;
    loads(&cut, "unused override");
}

#[track_caller]
fn loads(cut: &Value, case: &str) {
    if let Err(e) = Root::write(cut).load(&PREFABS) {
        panic!("{case}: {e}");
    }
}

#[test]
fn a_preset_unit_is_refused_with_its_key() {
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
        let error = Root::write(&cut).load(&PREFABS).err().unwrap().to_string();
        let expected = format!("{name}.{list} trap_a: require an empty preset list");
        assert!(error.contains(&expected), "{error}");
    }
    let error = Stage::load(&MIRROR, "main_05-09", &PREFABS).err().unwrap();
    let expected = "predefines.tokenInsts trap_007_ballis: require an empty preset list";
    assert!(error.to_string().contains(expected), "{error}");
}
