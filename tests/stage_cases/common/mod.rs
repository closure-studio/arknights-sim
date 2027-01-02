use arknights_sim::stage::{AssetKind, Failure, GameData, LoadError, PrefabData, Stage};
use serde_json::{Value, json, value::RawValue};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicUsize, Ordering},
};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data/gamedata");
pub(super) const PREFAB_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data/prefabs");
pub(super) static PREFABS: LazyLock<PrefabData> =
    LazyLock::new(|| PrefabData::open(Path::new(PREFAB_DIR)).unwrap());

pub(super) mod export;

pub(super) const STAGES: &str = "excel/stage_table.json";
pub(super) const DB: &str = "levels/enemydata/enemy_database.json";
pub(super) const STORIES: &str = "excel/story_table.json";
pub(super) const MISC: &str = "battle/battle_misc_table.json";
pub(super) const SCRIPTS: &str = "battle/level_script_table.json";
pub(super) const CHARS: &str = "excel/character_table.json";
pub(super) const FORMS: &str = "excel/char_patch_table.json";
pub(super) const SKILLS: &str = "excel/skill_table.json";
pub(super) const MODULES: &str = "excel/uniequip_table.json";
pub(super) const MODULE_LEVELS: &str = "excel/battle_equip_table.json";
pub(super) const TEMPLATES: &str = "battle/buff_template_data.json";
pub(super) const BUFFS: &str = "buff_table.json";
pub(super) const BREAKS: &str = "battle/ep_breakbuff_table.json";
pub(super) const CONSTANTS: &str = "excel/gamedata_const.json";
pub(super) const LEVEL: &str = "levels/obt/main/level_main_00-01.json";
/// The key of [`LEVEL`] in [`HEIGHTS`].
pub(super) const LEVEL_ID: &str = "obt/main/level_main_00-01";
pub(super) const HEIGHTS: &str = "map_camera_views/summary.json";
pub(super) const ID: &str = "main_00-01";
pub(super) const STORY: &str = "obt/tutorial/level/main_00-01";
pub(super) const SLIME: &str = "enemy_1007_slime";
pub(super) const SABER: &str = "enemy_1002_nsabr";
pub(super) const LURKER: &str = "enemy_1009_lurker";
pub(super) const DEMON: &str = "enemy_1010_demon";

pub(super) static MIRROR: LazyLock<GameData> =
    LazyLock::new(|| GameData::open(Path::new(DATA)).unwrap());

/// The shipped row `key` of a table. The rows of a table are found once.
pub(super) fn shipped(file: &'static str, key: &str) -> Value {
    type Rows = BTreeMap<String, Box<RawValue>>;
    static TABLES: Mutex<BTreeMap<&str, Arc<Rows>>> = Mutex::new(BTreeMap::new());
    let read = || {
        let text = fs::read_to_string(Path::new(DATA).join(file)).unwrap();
        Arc::new(serde_json::from_str(&text).unwrap())
    };
    let rows = Arc::clone(TABLES.lock().unwrap().entry(file).or_insert_with(read));
    serde_json::from_str(rows[key].get()).unwrap()
}

/// The shipped row of an enemy in [`DB`].
pub(super) fn shipped_enemy(key: &str) -> Value {
    static ROWS: LazyLock<BTreeMap<String, Value>> = LazyLock::new(|| {
        let mut rows = shipped(DB, "enemies");
        let rows = rows.as_array_mut().unwrap().iter_mut().map(Value::take);
        rows.map(|row| (row["key"].as_str().unwrap().to_owned(), row))
            .collect()
    });
    ROWS[key].clone()
}

pub(super) fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |state, &byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

pub(super) struct Root(pub(super) PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Root {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "stage-load-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub(super) fn write(cut: &Value) -> Self {
        let root = Self::new();
        for (file, value) in cut.as_object().unwrap() {
            let path = root.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value.to_string()).unwrap();
        }
        root
    }

    /// These tables, and from the mirror every row that they lack.
    pub(super) fn data(&self) -> GameData {
        GameData::open(&self.0).unwrap().over(&MIRROR)
    }

    /// These tables with every shipped operator, but nothing else that they lack.
    pub(super) fn closed(&self) -> GameData {
        let read = |file: &Path| serde_json::from_slice::<Value>(&fs::read(file).unwrap()).unwrap();
        let file = self.0.join(CHARS);
        let mut all = read(&Path::new(DATA).join(CHARS));
        let own = read(&file).as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(own);
        fs::write(&file, all.to_string()).unwrap();
        GameData::open(&self.0).unwrap()
    }

    /// This export over the shipped one, of which the enemies stay out.
    pub(super) fn prefabs(&self) -> PrefabData {
        static REST: LazyLock<PrefabData> = LazyLock::new(|| {
            let shipped = PrefabData::open(Path::new(PREFAB_DIR)).unwrap();
            shipped.without(AssetKind::Enemy)
        });
        PrefabData::open_over(&self.0, &REST).unwrap()
    }

    pub(super) fn load(&self, prefabs: &PrefabData) -> Result<Stage, LoadError> {
        Stage::load(&GameData::open(&self.0)?, ID, prefabs)
    }
}

/// What a load reports that fails for one reason.
#[track_caller]
pub(super) fn only<T>(result: Result<T, LoadError>) -> Failure {
    let error = result.err().expect("a load that fails");
    let [failure] = error.failures() else {
        panic!("more than one failure:\n{error}");
    };
    failure.clone()
}

pub(super) static CUT: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&fs::read(Path::new(DATA).join(file)).unwrap()).unwrap()
    };
    let mut stages = read(STAGES);
    let mut enemies = read(DB);
    let stories = read(STORIES);
    let mut rows = Vec::new();
    for key in [SLIME, SABER, LURKER, DEMON] {
        let row = enemies["enemies"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["key"] == key)
            .unwrap();
        rows.push(row.take());
    }
    let mut handbook = read("excel/enemy_handbook_table.json");
    handbook["enemyData"]
        .as_object_mut()
        .unwrap()
        .retain(|key, _| [SLIME, SABER, LURKER, DEMON].contains(&key.as_str()));
    let mut templates = read(TEMPLATES);
    let used = [
        "empty",
        "evade",
        "evade_magic",
        "evade_physical",
        "airforce_enhance",
        "bubble_t_1",
        "kill_to_add_cost",
        "gyuki_e_muso",
        "gyuki_e_muso[heal]",
        "horn_t_1[reborn_effect]",
        "attacker_trait[e_002]",
        "ghost_t_2[e_002]",
        "knockback[relative]",
        "switch_mode",
    ];
    let templates = used.map(|key| (key.to_owned(), templates[key].take()));
    let templates: Value = templates.into_iter().collect();
    let constants = read(CONSTANTS);
    json!({
        STAGES: {"stages": {ID: stages["stages"][ID].take()}, "spNormalStageIdFor4StarList": [],
                 "actCustomStageDatas": {}, "stageStartConds": {}, "runeStageGroups": {}},
        "excel/enemy_handbook_table.json": handbook,
        LEVEL: read(LEVEL), HEIGHTS: {LEVEL_ID: shipped(HEIGHTS, LEVEL_ID)},
        DB: {"enemies": rows}, STORIES: {STORY: stories[STORY]},
        MISC: {"levelScenePairs": {}, "tileTypeDict": {}, "miscConfig": {"slowDownTemplateKey": "slow_down", "defaultDozeAnim": "Idle", "defaultDozeAnimPlaybackSpeed": 0.65, "palsyLimitedStackCnt": 2}},
        SCRIPTS: read(SCRIPTS), CHARS: {}, "excel/token_table.json": {}, FORMS: {}, SKILLS: {},
        MODULES: {"equipDict": {}}, MODULE_LEVELS: {},
        TEMPLATES: templates,
        BUFFS: {},
        BREAKS: {},
        "excel/range_table.json": {},
        CONSTANTS: {"pushForces": constants["pushForces"],
                    "pushForceZeroIndex": constants["pushForceZeroIndex"]},
    })
});

pub(super) mod replay {
    use super::*;
    use arknights_sim::engine::BattleController;
    use arknights_sim::stage::{Input, Run};
    use arknights_sim::trace::Event;
    use std::sync::Arc;

    // The battle seed of every reference.
    pub const SEED: i32 = 78182649;

    pub fn stage(id: &str) -> Arc<Run> {
        Arc::new(
            Run::load(&MIRROR, id, &PREFABS, &Input::default())
                .unwrap_or_else(|e| panic!("{id}: {e}")),
        )
    }

    pub fn recorded(stage: Arc<Run>, counter: u32) -> BattleController {
        let mut battle = BattleController::with_global_counter(SEED, counter);
        battle.record_trace();
        battle.start_game(stage);
        battle
    }

    pub fn advance_to(battle: &mut BattleController, frame: u32) {
        for _ in battle.fixed_frame_cnt()..frame {
            battle.on_tick(|_, _| {});
        }
    }

    /// The source and the key of each buff by its number. That it stays says its `buff_on` alone.
    pub fn buffs(battle: &BattleController) -> BTreeMap<u32, (u32, &str)> {
        let new = battle.trace().unwrap().iter();
        let new = new.filter_map(|r| match &r.event {
            Event::BuffNew {
                buff, source, key, ..
            } => Some((*buff, (*source, key.as_str()))),
            _ => None,
        });
        new.collect()
    }

    pub fn slime(route: usize, delay: u32, count: u32, preview: bool) -> Value {
        json!({
            "actionType": 0, "key": SLIME, "routeIndex": route, "preDelay": delay,
            "count": count, "interval": 1, "autoPreviewRoute": preview,"managedByScheduler":true
        })
    }

    // The cut already includes the demon database row, not its level reference.
    pub fn scenario(delay: u32, actions: &[Value], life: Option<i32>) -> BattleController {
        scenario_from(CUT.clone(), delay, actions, life)
    }

    pub fn scenario_from(
        mut cut: Value,
        delay: u32,
        actions: &[Value],
        life: Option<i32>,
    ) -> BattleController {
        if let Some(life) = life {
            cut[LEVEL]["options"]["maxLifePoint"] = json!(life);
        }
        if actions.iter().any(|a| a["key"] == DEMON) {
            cut[LEVEL]["enemyDbRefs"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "useDb": true, "id": DEMON, "level": 0, "overwrittenData": null
                }));
        }
        cut[LEVEL]["waves"] = json!([{
            "preDelay": 0, "postDelay": 0, "maxTimeWaitingForNextWave": -1,
            "fragments": [{"preDelay": delay, "actions": actions}]
        }]);
        // The scenarios specify the counter at StartGame. NONE borrows one enemy per reference (2A2DE40).
        let before = 100 - cut[LEVEL]["enemyDbRefs"].as_array().unwrap().len() as u32;
        let root = Root::write(&cut);
        recorded(
            Arc::new(
                Run::load(
                    &GameData::open(&root.0).unwrap(),
                    ID,
                    &PREFABS,
                    &Input::default(),
                )
                .unwrap(),
            ),
            before,
        )
    }

    pub fn demon(delay: f32) -> Value {
        json!({
            "actionType": 0, "key": DEMON, "routeIndex": 2, "preDelay": delay,
            "count": 1, "interval": 0, "autoPreviewRoute": false,"managedByScheduler":true
        })
    }

    pub fn pool_battle() -> BattleController {
        scenario(0, &[0.0, 1.0, 24.75, 25.25].map(demon), None)
    }

    // main_00-01 uid 29 at F157..168; S1 shifts the same trajectory by -95.
    pub const E2: [(u32, u32, u32); 12] = [
        (157, 0x41000000, 0x00000000),
        (158, 0x40ffdbf5, 0xbe088880),
        (159, 0x40ff9ce0, 0xbe6ca858),
        (160, 0x40ff4a23, 0xbe9b0a84),
        (161, 0x40fee979, 0xbeb5f6a3),
        (162, 0x40fe7e28, 0xbec9b4dd),
        (163, 0x40fe0aa6, 0xbed82f4c),
        (164, 0x40fd9168, 0xbee2cd59),
        (165, 0x40fd1412, 0xbeea9696),
        (166, 0x40fc9446, 0xbef04c4c),
        (167, 0x40fc1206, 0xbef47c37),
        (168, 0x40fb8e22, 0xbef78e4a),
    ];
}
