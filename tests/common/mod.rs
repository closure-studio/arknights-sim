use arknights_sim::stage::{GameData, LoadError, PrefabTable, Stage};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    LazyLock,
    atomic::{AtomicUsize, Ordering},
};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data");
pub(super) const TEXT: &str = include_str!("../../docs/evidence/stage/prefab_table.txt");
pub(super) static TABLE: LazyLock<PrefabTable> =
    LazyLock::new(|| PrefabTable::parse(TEXT).unwrap());
pub(super) const STAGES: &str = "excel/stage_table.json";
pub(super) const DB: &str = "levels/enemydata/enemy_database.json";
pub(super) const STORIES: &str = "excel/story_table.json";
pub(super) const MISC: &str = "battle/battle_misc_table.json";
pub(super) const SCRIPTS: &str = "battle/level_script_table.json";
pub(super) const LEVEL: &str = "levels/obt/main/level_main_00-01.json";
pub(super) const ID: &str = "main_00-01";
pub(super) const STORY: &str = "obt/tutorial/level/main_00-01";
pub(super) const SLIME: &str = "enemy_1007_slime";
pub(super) const SABER: &str = "enemy_1002_nsabr";
pub(super) const LURKER: &str = "enemy_1009_lurker";
pub(super) const DEMON: &str = "enemy_1010_demon";

pub(super) static MIRROR: LazyLock<GameData> =
    LazyLock::new(|| GameData::open(Path::new(DATA)).unwrap());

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

    pub(super) fn load(&self, table: &PrefabTable) -> Result<Stage, LoadError> {
        Stage::load(&GameData::open(&self.0)?, ID, table)
    }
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
    json!({
        STAGES: {"stages": {ID: stages["stages"][ID].take()}, "spNormalStageIdFor4StarList": [],
                 "actCustomStageDatas": {}, "stageStartConds": {}, "runeStageGroups": {}},
        LEVEL: read(LEVEL), DB: {"enemies": rows}, STORIES: {STORY: stories[STORY]},
        MISC: {"levelScenePairs": {}}, SCRIPTS: read(SCRIPTS),
    })
});
