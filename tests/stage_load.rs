use arknights_sim::stage::{GameData, GridPosition, LoadError, PrefabTable, RouteMap, Stage};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    LazyLock,
    atomic::{AtomicUsize, Ordering},
};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");
const TEXT: &str = include_str!("../docs/evidence/stage/prefab_table.txt");
static TABLE: LazyLock<PrefabTable> = LazyLock::new(|| PrefabTable::parse(TEXT).unwrap());
const STAGES: &str = "excel/stage_table.json";
const DB: &str = "levels/enemydata/enemy_database.json";
const STORIES: &str = "excel/story_table.json";
const MISC: &str = "battle/battle_misc_table.json";
const SCRIPTS: &str = "battle/level_script_table.json";
const LEVEL: &str = "levels/obt/main/level_main_00-01.json";
const ID: &str = "main_00-01";
const STORY: &str = "obt/tutorial/level/main_00-01";
const SLIME: &str = "enemy_1007_slime";
const SABER: &str = "enemy_1002_nsabr";
const LURKER: &str = "enemy_1009_lurker";

static MIRROR: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new(DATA)).unwrap());

#[test]
fn exactly_eighteen_stages_load() {
    let mut ids = Vec::new();
    let mut count = 0;
    for id in MIRROR.stage_ids() {
        count += 1;
        if let Ok(stage) = Stage::load(&MIRROR, id, &TABLE) {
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

struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Root {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "stage-load-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(cut: &Value) -> Self {
        let root = Self::new();
        for (file, value) in cut.as_object().unwrap() {
            let path = root.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value.to_string()).unwrap();
        }
        root
    }

    fn load(&self, table: &PrefabTable) -> Result<Stage, LoadError> {
        Stage::load(&GameData::open(&self.0)?, ID, table)
    }
}

#[test]
fn missing_root_or_table_reports_the_unreadable_path() {
    let check = |dir: &Path, expected: &Path| match GameData::open(dir) {
        Err(LoadError::Read { path, source }) => {
            assert_eq!(path, expected);
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("{expected:?}: expected Read, got {:?}", other.err()),
    };
    let root = Root::new();
    let absent = root.0.join("absent");
    check(&absent, &absent);
    for file in [STAGES, DB, STORIES, MISC, SCRIPTS] {
        let root = Root::write(&CUT);
        let path = root.0.join(file);
        fs::remove_file(&path).unwrap();
        check(&root.0, &path);
    }
}

static CUT: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&fs::read(Path::new(DATA).join(file)).unwrap()).unwrap()
    };
    let mut stages = read(STAGES);
    let mut enemies = read(DB);
    let stories = read(STORIES);
    let mut rows = Vec::new();
    for key in [SLIME, SABER, LURKER] {
        let row = enemies["enemies"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["key"] == key)
            .unwrap();
        rows.push(row.take());
    }
    json!({
        STAGES: {"stages": {ID: stages["stages"][ID].take()}, "spNormalStageIdFor4StarList": [],
                 "actCustomStageDatas": {}, "stageStartConds": {}, "runeStageGroups": {}},
        LEVEL: read(LEVEL), DB: {"enemies": rows}, STORIES: {STORY: stories[STORY]},
        MISC: {"levelScenePairs": {}}, SCRIPTS: read(SCRIPTS),
    })
});

#[track_caller]
fn reject(cut: &Value, table: &PrefabTable, file: &str, path: &str) -> &'static str {
    let root = Root::write(cut);
    let case = cut[file]
        .get(path)
        .map_or_else(|| path.to_owned(), |v| format!("{path}={v}"));
    let expected = if file == "<prefab table>" {
        PathBuf::from(file)
    } else {
        root.0.join(file)
    };
    match root.load(table).map(|_| ()) {
        Err(LoadError::Unsupported {
            file,
            path: actual,
            rule,
        }) => {
            assert_eq!(file, expected, "{case}");
            assert_eq!(actual, path, "{case}");
            rule
        }
        other => panic!("{file}:{case}: expected Unsupported, got {other:?}"),
    }
}

fn reject_fields(file: &str, pointer: &str, prefix: &str, edits: &[(&str, Value)]) {
    for (member, value) in edits {
        let mut cut = CUT.clone();
        let field = &mut cut[file].pointer_mut(pointer).unwrap()[*member];
        assert_ne!(field, value, "{pointer}/{member}");
        *field = value.clone();
        reject(&cut, &TABLE, file, &format!("{prefix}{member}"));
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
    reject(&cut, &TABLE, STAGES, "stages[main_00-01].levelId");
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
    Root::write(&cut).load(&TABLE).unwrap();
    for key in [LURKER, prefab] {
        cut[SCRIPTS]["levelScriptDataEnemyDict"] = json!({key: {}});
        reject(&cut, &TABLE, SCRIPTS, "levelScriptDataEnemyDict");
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
    reject_fields(
        LEVEL,
        "/predefines",
        "predefines.",
        &[("characterInsts", json!([{}])), ("tokenCards", json!([{}]))],
    );
}

#[test]
fn neutral_members_accept_only_null_or_their_own_empty_type() {
    let before = inputs(&CUT, &TABLE);
    for (member, empty, wrong) in [
        ("globalBuffs", json!([]), [json!(""), json!({})]),
        ("branches", json!({}), [json!([]), json!("")]),
        ("cameraPlugin", json!(""), [json!([]), json!({})]),
        ("mapId", json!(""), [json!([]), json!({})]),
    ] {
        let mut cut = CUT.clone();
        for value in [Value::Null, empty] {
            cut[LEVEL][member] = value;
            assert_eq!(inputs(&cut, &TABLE), before, "{member}");
        }
        for value in wrong {
            cut[LEVEL][member] = value;
            reject(&cut, &TABLE, LEVEL, member);
        }
    }
    let mut cut = CUT.clone();
    cut[LEVEL]["operaConfig"] = Value::Null;
    assert_eq!(inputs(&cut, &TABLE), before, "operaConfig=null");
    let level = cut[LEVEL].as_object_mut().unwrap();
    level.remove("operaConfig").unwrap();
    assert_eq!(inputs(&cut, &TABLE), before, "operaConfig absent");
    for value in [json!(""), json!([]), json!({})] {
        cut[LEVEL]["operaConfig"] = value;
        assert_eq!(
            reject(&cut, &TABLE, LEVEL, "operaConfig"),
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
        ],
    );
}

#[test]
fn tiles_require_both_a_plain_prefab_and_a_runtime_witness() {
    let mut reasons = Vec::new();
    for key in ["tile_hole", "tile_telin"] {
        let mut cut = CUT.clone();
        cut[LEVEL]["mapData"]["tiles"][0]["tileKey"] = json!(key);
        let root = Root::write(&cut);
        match root.load(&TABLE) {
            Err(LoadError::Unsupported { file, path, rule }) => {
                assert_eq!(file, root.0.join(LEVEL), "{key}");
                assert_eq!(path, "mapData.tiles[].tileKey", "{key}");
                reasons.push(rule);
            }
            other => panic!("{key}: expected Unsupported, got {:?}", other.err()),
        }
    }
    assert_ne!(reasons[0], reasons[1]);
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
    reject(&cut, &TABLE, LEVEL, "waves[].maxTimeWaitingForNextWave");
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
    reject(&cut, &TABLE, LEVEL, "waves[].fragments[].actions[].key");
    let mut cut = CUT.clone();
    cut[STORIES][STORY]["condition"]["requiredStages"] = json!([]);
    reject(
        &cut,
        &TABLE,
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
fn null_checkpoints_leave_only_the_target_map() {
    let mut cut = CUT.clone();
    cut[LEVEL]["routes"][2]["checkpoints"] = Value::Null;
    let stage = Root::write(&cut).load(&TABLE).unwrap();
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
    reject(&cut, &TABLE, LEVEL, "routes[].checkpoints[].type");
}

const OVERRIDE: &str = "/enemyDbRefs/1/overwrittenData";
const ENEMY: &str = "/enemies/0/value/0/enemyData";

#[test]
fn spawns_require_unmodified_database_level_zero() {
    reject_fields(
        LEVEL,
        "/enemyDbRefs/0",
        "enemyDbRefs[].",
        &[("useDb", json!(false)), ("level", json!(1))],
    );
    let mut cut = CUT.clone();
    cut[DB]["enemies"][0]["value"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    reject(&cut, &TABLE, LEVEL, "enemyDbRefs[].level");
    reject_fields(
        LEVEL,
        OVERRIDE,
        "enemyDbRefs[].overwrittenData.",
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
        "enemyDbRefs[].overwrittenData.attributes.",
        &[("moveSpeed", json!({"m_defined":true,"m_value":1.0}))],
    );
}

#[test]
fn rejects_unsupported_enemy_data_and_speed_regimes() {
    reject_fields(
        DB,
        ENEMY,
        "enemies[].value[].enemyData.",
        &[
            ("prefabKey", json!({"m_defined":true,"m_value":"other"})),
            ("prefabKey", json!({"m_defined":false})),
            ("skills", json!([])),
            ("talentBlackboard", json!([])),
            ("spData", json!({})),
            ("lifePointReduce", json!({"m_defined":true,"m_value":2})),
            ("notCountInTotal", json!({"m_defined":true,"m_value":true})),
            ("motion", json!({"m_defined":true,"m_value":1})),
            ("motion", json!({"m_defined":false,"m_value":0})),
        ],
    );
    reject_fields(
        DB,
        "/enemies/0/value/0/enemyData/attributes",
        "enemies[].value[].enemyData.attributes.",
        &[
            ("moveSpeed", json!({"m_defined":true,"m_value":0})),
            ("moveSpeed", json!({"m_defined":true,"m_value":4})),
        ],
    );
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
    reject(&with_extra_ref(SLIME), &TABLE, LEVEL, "enemyDbRefs[]");
    let mut cut = with_extra_ref(LURKER);
    cut[DB]["enemies"][2]["value"][0]["enemyData"]["prefabKey"]["m_value"] = json!(SLIME);
    reject(&cut, &TABLE, LEVEL, "enemyDbRefs[]");
    let mut cut = with_extra_ref("unused");
    let mut alias = CUT[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
    alias["prefabKey"] = json!({"m_defined":true,"m_value":SLIME});
    cut[LEVEL]["enemyDbRefs"][2]["overwrittenData"] = alias;
    reject(&cut, &TABLE, LEVEL, "enemyDbRefs[]");
}

#[test]
fn spawn_requires_an_admitted_prefab_row() {
    let mut cut = with_extra_ref(LURKER);
    cut[LEVEL].pointer_mut(SPAWN).unwrap()["key"] = json!(LURKER);
    reject(
        &cut,
        &TABLE,
        "<prefab table>",
        "enemy enemy_1009_lurker components Torappu.Battle.Abilities.AdvancedCompoundToggleChecker",
    );
    let missing = edit_row("enemy enemy_1007_slime ", |_| String::new());
    reject(&CUT, &missing, "<prefab table>", "enemy enemy_1007_slime");
}

fn edit_row(prefix: &str, edit: impl FnOnce(&str) -> String) -> PrefabTable {
    let line = TEXT
        .split_inclusive('\n')
        .find(|s| s.starts_with(prefix))
        .unwrap();
    let changed = edit(line);
    assert_ne!(line, changed, "{prefix}");
    PrefabTable::parse(&TEXT.replacen(line, &changed, 1)).unwrap()
}

#[test]
fn plain_tile_row_requires_matching_key_single_node_class_and_zero_heights() {
    for (column, bad) in [
        (2, "tile_floor"),
        (3, "2"),
        (4, "Torappu.Battle.HoleTile,Transform"),
        (5, "3f800000"),
        (6, "3f800000"),
    ] {
        let table = edit_row("tile tile_forbidden ", |line| {
            let mut fields: Vec<_> = line.split_whitespace().collect();
            fields[column] = bad;
            fields.join(" ") + "\n"
        });
        reject(&CUT, &table, LEVEL, "mapData.tiles[].tileKey");
    }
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
    match root.load(&TABLE) {
        Err(LoadError::Shape {
            file: actual,
            path,
            expected,
        }) => {
            assert_eq!(actual, root.0.join(file), "{name}");
            assert_eq!(path, name);
            assert_eq!(expected, form, "{name}");
        }
        other => panic!("{file}:{name}: expected Shape, got {:?}", other.err()),
    }
}

#[test]
fn pinned_free_strings_reject_embedded_nul() {
    shape(
        &with_extra_ref("unused\0id"),
        LEVEL,
        "enemyDbRefs[].id",
        "string without NUL",
    );

    let mut cut = CUT.clone();
    let key = "story\0key";
    cut[LEVEL]["waves"][0]["fragments"][0]["actions"][0]["key"] = json!(key);
    cut[STORIES] = json!({key: CUT[STORIES][STORY]});
    shape(
        &cut,
        LEVEL,
        "waves[].fragments[].actions[].key",
        "string without NUL",
    );
}

#[test]
fn unknown_global_table_members_fail_at_open() {
    for file in [STAGES, MISC, SCRIPTS, DB] {
        for value in [Value::Null, json!({"m_defined":true,"m_value":1})] {
            let mut cut = CUT.clone();
            cut[file]["future"] = value;
            let root = Root::write(&cut);
            match GameData::open(&root.0) {
                Err(LoadError::Shape {
                    file: actual,
                    path,
                    expected,
                }) => {
                    assert_eq!(actual, root.0.join(file));
                    assert_eq!(path, "future");
                    assert_eq!(expected, "known field");
                }
                other => panic!("{file}: expected Shape at open, got {:?}", other.err()),
            }
        }
    }
}

#[test]
fn unknown_table_and_story_members_are_shape_errors() {
    unknown(STAGES, "/stages/main_00-01", "stages[main_00-01]");
    let mut cut = CUT.clone();
    cut[STAGES]["stages"][ID]["sixStarDisplayRewardList"] = json!([]);
    shape(
        &cut,
        STAGES,
        "stages[main_00-01].sixStarDisplayRewardList",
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
        ("/enemyDbRefs/0", "enemyDbRefs[]"),
    ] {
        unknown(LEVEL, pointer, path);
    }
}

#[test]
fn unknown_enemy_row_and_wrapper_members_are_shape_errors_even_when_null() {
    for (pointer, path) in [
        ("/enemies/0", "enemies[]"),
        ("/enemies/0/value/0", "enemies[].value[]"),
        (
            "/enemies/0/value/0/enemyData/motion",
            "enemies[].value[].enemyData.motion",
        ),
        (
            "/enemies/0/value/0/enemyData/prefabKey",
            "enemies[].value[].enemyData.prefabKey",
        ),
    ] {
        unknown(DB, pointer, path);
    }
}

#[test]
fn valued_unknown_enemy_members_are_shape_errors() {
    for (file, pointer, path) in [
        (LEVEL, OVERRIDE, "enemyDbRefs[].overwrittenData"),
        (
            LEVEL,
            "/enemyDbRefs/1/overwrittenData/attributes",
            "enemyDbRefs[].overwrittenData.attributes",
        ),
        (DB, ENEMY, "enemies[].value[].enemyData"),
        (
            DB,
            "/enemies/0/value/0/enemyData/attributes",
            "enemies[].value[].enemyData.attributes",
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
        match root.load(&TABLE) {
            Err(LoadError::Shape { file, path, .. }) => {
                assert_eq!(file, root.0.join(LEVEL));
                assert_eq!(path, expected);
            }
            other => panic!("{expected}: expected Shape, got {:?}", other.err()),
        }
    }
}

#[test]
fn unknown_stage_is_unsupported_at_the_stage_key() {
    let mut cut = CUT.clone();
    cut[STAGES]["stages"] = json!({});
    reject(&cut, &TABLE, STAGES, "stages[main_00-01]");
}

#[test]
fn missing_level_is_unsupported_at_the_stage_level_id() {
    let root = Root::write(&CUT);
    fs::remove_file(root.0.join(LEVEL)).unwrap();
    match root.load(&TABLE) {
        Err(LoadError::Unsupported { file, path, rule }) => {
            assert_eq!(file, root.0.join(STAGES));
            assert_eq!(path, "stages[main_00-01].levelId");
            assert_eq!(
                rule,
                "require an existing level file at levels/<levelId in lower case>.json"
            );
        }
        other => panic!("expected Unsupported, got {:?}", other.err()),
    }
}

#[test]
fn level_io_errors_other_than_not_found_remain_read_errors() {
    let root = Root::write(&CUT);
    let level = root.0.join(LEVEL);
    fs::remove_file(&level).unwrap();
    fs::create_dir(&level).unwrap();
    match root.load(&TABLE) {
        Err(LoadError::Read { path, source }) => {
            assert_eq!(path, level);
            assert_eq!(source.kind(), std::io::ErrorKind::IsADirectory);
        }
        other => panic!("expected Read, got {:?}", other.err()),
    }
}

#[test]
fn malformed_level_preserves_syntax_error_and_path() {
    let root = Root::write(&CUT);
    fs::write(root.0.join(LEVEL), "{").unwrap();
    match root.load(&TABLE) {
        Err(LoadError::Syntax { path, source }) => {
            assert_eq!(path, root.0.join(LEVEL));
            assert!(source.is::<serde_json::Error>());
        }
        other => panic!("expected Syntax, got {:?}", other.err()),
    }
}

#[track_caller]
fn inputs(cut: &Value, table: &PrefabTable) -> Vec<(String, u64)> {
    Root::write(cut).load(table).unwrap().inputs().to_vec()
}

fn changed(case: &str, before: &[(String, u64)], after: &[(String, u64)], expected: &[&str]) {
    let names = [
        "row",
        "level",
        "enemy enemy_1002_nsabr",
        "enemy enemy_1007_slime",
        "prefab enemy_1002_nsabr",
        "prefab enemy_1007_slime",
    ];
    for lines in [before, after] {
        assert!(
            lines.iter().map(|(key, _)| key.as_str()).eq(names),
            "{case}: {lines:?}"
        );
    }
    let diff: Vec<_> = before
        .iter()
        .zip(after)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0.as_str())
        .collect();
    assert_eq!(diff, expected, "{case}");
}

#[test]
fn consumed_edits_change_only_the_owning_input() {
    // The exported first fragment contains STORY alone. Give both cuts the same second action.
    let mut base = CUT.clone();
    base[LEVEL]["waves"][0]["fragments"][0]["actions"]
        .as_array_mut()
        .unwrap()
        .push(CUT[LEVEL].pointer(SPAWN).unwrap().clone());
    let before = inputs(&base, &TABLE);
    for (file, pointer, value, line) in [
        (
            LEVEL,
            "/waves/0/fragments/0/actions/1/preDelay",
            json!(4),
            "level",
        ),
        (
            DB,
            "/enemies/0/value/0/enemyData/attributes/moveSpeed/m_value",
            json!(1.25),
            "enemy enemy_1007_slime",
        ),
        (STAGES, "/stages/main_00-01/stageType", json!("SUB"), "row"),
        (
            LEVEL,
            "/waves/0/fragments/1/actions/1/interval",
            json!(1.5),
            "level",
        ),
        (
            LEVEL,
            "/waves/0/maxTimeWaitingForNextWave",
            json!(5),
            "level",
        ),
        (LEVEL, "/randomSeed", json!(42), "level"),
        (LEVEL, "/routes/2/spawnRandomRange/x", json!(0.1), "level"),
        (LEVEL, "/routes/9/checkpoints/1/time", json!(4), "level"),
    ] {
        let mut cut = base.clone();
        *cut[file].pointer_mut(pointer).unwrap() = value;
        changed(pointer, &before, &inputs(&cut, &TABLE), &[line]);
    }
}

#[test]
fn prefab_input_covers_the_whole_spawned_row_only() {
    let before = inputs(&CUT, &TABLE);
    // FNV-1a64 of each evidence row without the terminating LF.
    for (index, key) in [(4, SABER), (5, SLIME)] {
        let prefix = format!("enemy {key} ");
        let row = TEXT.lines().find(|s| s.starts_with(&prefix)).unwrap();
        let hash = row.bytes().fold(0xcbf29ce484222325_u64, |state, b| {
            (state ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        assert_eq!(before[index], (format!("prefab {key}"), hash), "{key}");
    }
    for (prefix, token, replacement, expected) in [
        (
            "enemy enemy_1007_slime ",
            "80000000",
            "00000000",
            &["prefab enemy_1007_slime"][..],
        ),
        (
            "enemy enemy_1007_slime ",
            "SpriteRenderer,",
            "",
            &["prefab enemy_1007_slime"][..],
        ),
        ("enemy enemy_1010_demon ", "80000000", "00000000", &[][..]),
    ] {
        let table = edit_row(prefix, |s| s.replacen(token, replacement, 1));
        changed(
            &format!("{prefix}{token}"),
            &before,
            &inputs(&CUT, &table),
            expected,
        );
    }
}

#[test]
fn ignored_fields_do_not_change_inputs() {
    let before = inputs(&CUT, &TABLE);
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
        changed(pointer, &before, &inputs(&cut, &TABLE), &[]);
    }
    for pointer in ["/waves/0", "/waves/0/fragments/0"] {
        let mut cut = CUT.clone();
        cut[LEVEL].pointer_mut(pointer).unwrap()["name"] = json!("editor");
        changed(pointer, &before, &inputs(&cut, &TABLE), &[]);
    }
}

#[test]
fn valueless_unknown_enemy_members_are_accepted_and_unpinned() {
    let before = inputs(&CUT, &TABLE);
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
                changed(&path, &before, &inputs(&cut, &TABLE), &[]);
            }
        }
    }
}

#[test]
fn reserialized_cut_has_the_same_inputs_as_the_mirror() {
    let stage = Stage::load(&MIRROR, ID, &TABLE).unwrap();
    assert_eq!(stage.inputs(), inputs(&CUT, &TABLE));
}

#[test]
fn unused_enemy_overrides_do_not_change_inputs() {
    let mut cut = with_extra_ref("unused");
    let before = inputs(&cut, &TABLE);
    let mut overrides = CUT[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
    overrides["motion"] = json!({"m_defined":true,"m_value":1});
    cut[LEVEL]["enemyDbRefs"][2]["overwrittenData"] = overrides;
    assert_eq!(inputs(&cut, &TABLE), before);
}

#[test]
fn json_member_order_does_not_change_inputs() {
    // Rebuilding a Value would sort the keys again before writing.
    fn reversed(value: &Value) -> String {
        match value {
            Value::Object(fields) => {
                let pairs = fields
                    .iter()
                    .rev()
                    .map(|(k, v)| format!("{}:{}", json!(k), reversed(v)))
                    .collect::<Vec<_>>();
                format!("{{{}}}", pairs.join(","))
            }
            Value::Array(items) => format!(
                "[{}]",
                items.iter().map(reversed).collect::<Vec<_>>().join(",")
            ),
            _ => value.to_string(),
        }
    }
    let root = Root::write(&CUT);
    let before = root.load(&TABLE).unwrap();
    for file in [STAGES, LEVEL, DB, STORIES] {
        let text = reversed(&CUT[file]);
        assert_ne!(text, CUT[file].to_string(), "{file}");
        fs::write(root.0.join(file), text).unwrap();
    }
    assert_eq!(before.inputs(), root.load(&TABLE).unwrap().inputs());
}
