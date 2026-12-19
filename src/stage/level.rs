use super::map::TileMap;
use super::prefab::Prefab;
use super::route::{self, Checkpoint, Route, Tables};
use super::{Digest, GridPosition, LoadError, PrefabTable};
use crate::engine::{FIXED_DELTA_TIME_FP, Fp};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, LoadError>;
type Dict = Map<String, Value>;

const STAGES: &str = "excel/stage_table.json";
const ENEMIES: &str = "levels/enemydata/enemy_database.json";
const STORIES: &str = "excel/story_table.json";
const MISC: &str = "battle/battle_misc_table.json";
const SCRIPTS: &str = "battle/level_script_table.json";

fn json(path: &Path) -> Result<Value> {
    let bytes = fs::read(path).map_err(|source| LoadError::Read {
        path: path.into(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| LoadError::Syntax {
        path: path.into(),
        source: Box::new(source),
    })
}

fn shape(file: &Path, path: String, expected: &'static str) -> LoadError {
    LoadError::Shape {
        file: file.into(),
        path,
        expected,
    }
}

fn unsupported(file: &Path, path: &str, rule: &'static str) -> LoadError {
    LoadError::Unsupported {
        file: file.into(),
        path: path.into(),
        rule,
    }
}

struct Field<'a> {
    file: &'a Path,
    path: String,
    name: &'static str,
    value: &'a Value,
    pin: Option<&'a Digest>,
}

struct Object<'a> {
    field: Field<'a>,
    fields: &'a Dict,
    remaining: Vec<&'a str>,
}

impl<'a> Field<'a> {
    fn root(file: &'a Path, value: &'a Value, pin: Option<&'a Digest>) -> Self {
        Self {
            file,
            path: String::new(),
            value,
            name: "",
            pin,
        }
    }

    fn shape(&self, expected: &'static str) -> LoadError {
        shape(self.file, self.path.clone(), expected)
    }

    fn reject(&self, rule: &'static str) -> LoadError {
        unsupported(self.file, &self.path, rule)
    }

    fn require(&self, ok: bool, rule: &'static str) -> Result<()> {
        if ok { Ok(()) } else { Err(self.reject(rule)) }
    }

    fn unpinned(mut self) -> Self {
        self.pin = None;
        self
    }

    // Only typed reads add to a pin, in schema order, never JSON member order.
    fn feed(&self, kind: u8, payload: &[u8]) {
        if let Some(pin) = self.pin {
            pin.feed(self.name.as_bytes());
            pin.feed(&[0, kind]);
            pin.feed(payload);
        }
    }

    fn string(&self) -> Result<&'a str> {
        let s = self.value.as_str().ok_or_else(|| self.shape("string"))?;
        if self.pin.is_some() && s.contains('\0') {
            return Err(self.shape("string without NUL"));
        }
        self.feed(b's', s.as_bytes());
        if let Some(pin) = self.pin {
            pin.feed(&[0]);
        }
        Ok(s)
    }

    fn int(&self) -> Result<i32> {
        let n = self
            .value
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| self.shape("32-bit integer"))?;
        self.feed(b'i', &i64::from(n).to_le_bytes());
        Ok(n)
    }

    fn float(&self) -> Result<f32> {
        let n = self.value.as_f64().ok_or_else(|| self.shape("number"))? as f32;
        if !n.is_finite() {
            return Err(self.shape("finite binary32 number"));
        }
        self.feed(b'f', &n.to_le_bytes());
        Ok(n)
    }

    fn bool(&self) -> Result<bool> {
        let b = self.value.as_bool().ok_or_else(|| self.shape("boolean"))?;
        self.feed(b'b', &[u8::from(b)]);
        Ok(b)
    }

    fn dict(&self) -> Result<&'a Dict> {
        self.value.as_object().ok_or_else(|| self.shape("object"))
    }

    fn object(self) -> Result<Object<'a>> {
        let fields = self.dict()?;
        self.feed(b'o', &[1]);
        Ok(Object {
            field: self,
            fields,
            remaining: fields.keys().map(String::as_str).collect(),
        })
    }

    fn items(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let a = self.value.as_array().ok_or_else(|| self.shape("array"))?;
        let len = u32::try_from(a.len()).map_err(|_| self.shape("array with u32 length"))?;
        self.feed(b'a', &len.to_le_bytes());
        let path = format!("{}[]", self.path);
        let (file, pin) = (self.file, self.pin);
        Ok(a.iter().map(move |value| Field {
            file,
            path: path.clone(),
            name: "",
            value,
            pin,
        }))
    }

    fn nonempty(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let items = self.items()?;
        self.require(items.len() > 0, "require a non-empty array")?;
        Ok(items)
    }
}

impl<'a> Object<'a> {
    fn path(&self, key: &str) -> String {
        if self.field.path.is_empty() {
            key.into()
        } else {
            format!("{}.{key}", self.field.path)
        }
    }

    fn optional(&mut self, name: &'static str) -> Option<Field<'a>> {
        let index = self.remaining.iter().position(|k| *k == name)?;
        self.remaining.swap_remove(index);
        Some(Field {
            file: self.field.file,
            path: self.path(name),
            name,
            value: &self.fields[name],
            pin: self.field.pin,
        })
    }

    fn get(&mut self, name: &'static str) -> Result<Field<'a>> {
        self.optional(name)
            .ok_or_else(|| shape(self.field.file, self.path(name), "required member"))
    }

    fn ignore(&mut self, names: &[&str]) {
        self.remaining.retain(|name| !names.contains(name));
    }

    fn allow(&mut self, names: &[&'static str], form: Neutral) -> Result<()> {
        for name in names {
            if let Some(field) = self.optional(name) {
                form.check(&field)?;
            }
        }
        Ok(())
    }

    fn close_enemy(mut self) -> Result<()> {
        self.remaining.retain(|k| {
            let v = &self.fields[*k];
            !v.is_null() && v.get("m_defined") != Some(&Value::Bool(false))
        });
        self.close()
    }

    fn close(self) -> Result<()> {
        if let Some(k) = self.remaining.iter().min() {
            return Err(shape(self.field.file, self.path(k), "known field"));
        }
        self.end_object();
        Ok(())
    }

    fn end_object(self) {
        if let Some(pin) = self.field.pin {
            pin.feed(&[2]);
        }
    }
}

#[derive(Clone, Copy)]
enum Neutral {
    Null,
    EmptyArray,
    EmptyObject,
    EmptyString,
    Zero,
    False,
    True,
}

impl Neutral {
    fn check(self, f: &Field<'_>) -> Result<()> {
        let v = f.value;
        match self {
            Self::Null => f.require(v.is_null(), "require null"),
            Self::EmptyArray => f.require(
                v.is_null() || v.as_array().is_some_and(Vec::is_empty),
                "require null or empty array",
            ),
            Self::EmptyObject => f.require(
                v.is_null() || v.as_object().is_some_and(Map::is_empty),
                "require null or empty object",
            ),
            Self::EmptyString => f.require(v.is_null() || v == "", "require null or empty string"),
            Self::Zero => f.require(
                v.as_f64().ok_or_else(|| f.shape("number"))? as f32 == 0.0,
                "require zero",
            ),
            Self::False | Self::True => {
                let expected = matches!(self, Self::True);
                f.require(
                    v.as_bool().ok_or_else(|| f.shape("boolean"))? == expected,
                    if expected {
                        "require true"
                    } else {
                        "require false"
                    },
                )
            }
        }
    }
}

pub struct GameData {
    root: PathBuf,
    stages: Dict,
    four_star: BTreeSet<String>,
    custom: BTreeSet<String>,
    conditions: BTreeSet<String>,
    scenes: BTreeSet<String>,
    level_scripts: BTreeSet<String>,
    enemy_scripts: BTreeSet<String>,
    stories: Dict,
    enemies: BTreeMap<String, Value>,
}

fn keys(field: Field<'_>) -> Result<BTreeSet<String>> {
    Ok(field.dict()?.keys().cloned().collect())
}

impl GameData {
    pub fn open(data_root: &Path) -> Result<GameData> {
        fs::metadata(data_root).map_err(|source| LoadError::Read {
            path: data_root.into(),
            source,
        })?;
        let file = data_root.join(STAGES);
        let mut data = json(&file)?;
        let mut table = Field::root(&file, &data, None).object()?;
        table.get("stages")?.dict()?;
        let four_star = table
            .get("spNormalStageIdFor4StarList")?
            .items()?
            .map(|f| f.string().map(str::to_owned))
            .collect::<Result<_>>()?;
        let custom = keys(table.get("actCustomStageDatas")?)?;
        let conditions = keys(table.get("stageStartConds")?)?;
        let groups = table.get("runeStageGroups")?;
        groups.require(
            groups.dict()?.is_empty(),
            "require an empty stage-group rune dictionary",
        )?;
        // Presentation, unlocks, rewards and modes excluded by the selected row.
        table.ignore(&[
            "mapThemes",
            "tileInfo",
            "forceOpenTable",
            "timelyStageDropInfo",
            "overrideDropInfo",
            "overrideUnlockInfo",
            "timelyTable",
            "stageValidInfo",
            "stageFogInfo",
            "diffGroupTable",
            "storyStageShowGroup",
            "specialBattleFinishStageData",
            "recordRewardData",
            "apProtectZoneInfo",
            "antiSpoilerDict",
            "storylines",
            "storylineStorySets",
            "storylineTags",
            "storylineConst",
            "cgGalleryDisplays",
            "cgGalleryGroups",
            "cgGalleryCgs",
            "sixStarRuneData",
            "sixStarMilestoneInfo",
            "sixStarCompatibleInfo",
            "conditionalDropInfo",
        ]);
        table.close()?;
        let Value::Object(stages) = data["stages"].take() else {
            unreachable!()
        };

        let file = data_root.join(ENEMIES);
        let mut data = json(&file)?;
        let mut table = Field::root(&file, &data, None).object()?;
        let entries = table.get("enemies")?;
        if !entries.value.is_array() {
            return Err(entries.shape("array"));
        }
        table.close()?;
        let Value::Array(rows) = data["enemies"].take() else {
            unreachable!()
        };
        let mut enemies = BTreeMap::new();
        for mut row in rows {
            let mut entry = Field {
                path: "enemies[]".into(),
                ..Field::root(&file, &row, None)
            }
            .object()?;
            let key = entry.get("key")?.string()?.to_owned();
            entry.get("value")?;
            entry.close()?;
            if enemies.insert(key, row["value"].take()).is_some() {
                return Err(unsupported(
                    &file,
                    "enemies[].key",
                    "require unique enemy ids",
                ));
            }
        }
        let file = data_root.join(STORIES);
        let Value::Object(stories) = json(&file)? else {
            return Err(shape(&file, String::new(), "story dictionary"));
        };

        let file = data_root.join(MISC);
        let data = json(&file)?;
        let mut table = Field::root(&file, &data, None).object()?;
        let scenes = table
            .get("levelScenePairs")?
            .dict()?
            .keys()
            .map(|k| k.to_lowercase())
            .collect();
        // Rendering only; tile classes come from the prefab table.
        table.ignore(&[
            "effectBlacklist",
            "miscConfig",
            "particleEffectManagerConfigs",
            "tileTypeDict",
        ]);
        table.close()?;

        let file = data_root.join(SCRIPTS);
        let data = json(&file)?;
        let mut table = Field::root(&file, &data, None).object()?;
        let level_scripts = keys(table.get("levelScriptDataLevelDict")?)?;
        let enemy_scripts = keys(table.get("levelScriptDataEnemyDict")?)?;
        for key in [
            "levelScriptDataGameModeDict",
            "levelScriptDataCharacterDict",
        ] {
            let f = table.get(key)?;
            f.require(f.dict()?.is_empty(), "require an empty script dictionary")?;
        }
        let list = table.get("levelScriptDataMiscList")?;
        list.require(list.items()?.len() == 0, "require an empty script list")?;
        table.close()?;
        Ok(Self {
            root: data_root.into(),
            stages,
            four_star,
            custom,
            conditions,
            scenes,
            level_scripts,
            enemy_scripts,
            stories,
            enemies,
        })
    }

    pub fn stage_ids(&self) -> impl Iterator<Item = &str> {
        self.stages.keys().map(String::as_str)
    }

    fn read_level(&self, id: &str, pin: &Digest) -> Result<(PathBuf, Value)> {
        let file = self.root.join(STAGES);
        let path = format!("stages[{id}]");
        let value = self
            .stages
            .get(id)
            .ok_or_else(|| unsupported(&file, &path, "require a known stage id"))?;
        let mut row = Field {
            path,
            ..Field::root(&file, value, Some(pin))
        }
        .object()?;
        let stage = row.get("stageId")?;
        stage.require(
            stage.string()? == id,
            "stageId must equal the dictionary key",
        )?;
        let level = row.get("levelId")?;
        level.require(!level.value.is_null(), "require a battle level id")?;
        let level_id = level.string()?.to_lowercase();
        level.require(
            level_id
                .split('/')
                .all(|s| !matches!(s, "" | "." | "..") && !s.contains('\\')),
            "require a relative level path beneath levels/",
        )?;
        level.require(
            !self.scenes.contains(&level_id),
            "require a level without a scene redirect",
        )?;
        let kind = row.get("stageType")?;
        kind.require(
            matches!(kind.string()?, "MAIN" | "SUB" | "DAILY"),
            "require MAIN, SUB or DAILY",
        )?;
        let difficulty = row.get("difficulty")?;
        difficulty.require(
            difficulty.string()? == "NORMAL",
            "require NORMAL difficulty",
        )?;
        let group = row.get("diffGroup")?;
        group.require(group.string()? == "NONE", "require NONE difficulty group")?;
        Neutral::False.check(&row.get("isStoryOnly")?)?;
        for (name, keys) in [
            ("spNormalStageIdFor4StarList", &self.four_star),
            ("actCustomStageDatas", &self.custom),
            ("stageStartConds", &self.conditions),
        ] {
            if keys.contains(id) {
                return Err(unsupported(&file, name, "stage id must not be listed"));
            }
        }
        for name in [
            "isPredefined",
            "isHardPredefined",
            "isSkillSelectablePredefined",
            "isStagePatch",
        ] {
            Neutral::False.check(&row.get(name)?)?;
        }
        let flag = row.get("performanceStageFlag")?.unpinned();
        flag.require(flag.string()? == "NORMAL_STAGE", "require NORMAL_STAGE")?;
        let slot = row.get("maxSlot")?.unpinned();
        slot.require(slot.int()? == -1, "require maxSlot -1")?;
        Neutral::True.check(&row.get("canBattleReplay")?)?;
        // Economy, navigation and presentation do not affect a replay.
        row.ignore(&[
            "unlockCondition",
            "zoneId",
            "code",
            "name",
            "description",
            "hardStagedId",
            "sixStarStageId",
            "dangerLevel",
            "dangerPoint",
            "loadingPicId",
            "canPractice",
            "apCost",
            "apFailReturn",
            "etItemId",
            "etCost",
            "etFailReturn",
            "etButtonStyle",
            "apProtectTimes",
            "diamondOnceDrop",
            "practiceTicketCost",
            "dailyStageDifficulty",
            "expGain",
            "goldGain",
            "loseExpGain",
            "loseGoldGain",
            "passFavor",
            "completeFavor",
            "slProgress",
            "displayMainItem",
            "hilightMark",
            "bossMark",
            "appearanceStyle",
            "stageDropInfo",
            "levelMapId",
            "canMultipleBattle",
            "startButtonOverrideId",
            "mainStageId",
            "sixStarDisplayRewardList",
        ]);
        row.close()?;
        if self
            .level_scripts
            .contains(level_id.rsplit('/').next().expect("nonempty path"))
        {
            return Err(unsupported(
                &self.root.join(SCRIPTS),
                "levelScriptDataLevelDict",
                "require a level without scripts",
            ));
        }
        let level_path = self.root.join("levels").join(format!("{level_id}.json"));
        let value = json(&level_path).map_err(|error| match error {
            LoadError::Read { source, .. } if source.kind() == ErrorKind::NotFound => level
                .reject("require an existing level file at levels/<levelId in lower case>.json"),
            other => other,
        })?;
        Ok((level_path, value))
    }
}

pub struct Stage {
    stage_id: String,
    inputs: Vec<(String, u64)>,
    pub(crate) max_life_point: i32,
    pub(crate) random_seed: i32,
    pub(crate) map: TileMap,
    pub(crate) waves: Vec<Vec<Fragment>>,
    pub(crate) routes: Vec<Option<Route>>,
    pub(super) tables: Tables,
    pub(crate) enemies: BTreeMap<String, (EnemyData, Prefab)>,
}

pub(crate) struct Fragment {
    pub(crate) pre_delay: f32,
    pub(crate) actions: Vec<Action>,
}

pub(crate) struct Action {
    pub(crate) pre_delay: f32,
    pub(crate) kind: ActionKind,
}

pub(crate) enum ActionKind {
    Spawn {
        key: String,
        route_index: usize,
        count: i32,
        interval: f32,
        auto_preview_route: bool,
    },
    Story,
    DisplayEnemyInfo,
}

pub(crate) struct EnemyData {
    pub(crate) motion: i32,
    pub(crate) move_speed: f32,
}

impl Stage {
    pub fn stage_id(&self) -> &str {
        &self.stage_id
    }
    pub fn inputs(&self) -> &[(String, u64)] {
        &self.inputs
    }

    pub fn load(data: &GameData, stage_id: &str, prefabs: &PrefabTable) -> Result<Stage> {
        let row_pin = Digest::new();
        let (file, value) = data.read_level(stage_id, &row_pin)?;
        let pin = Digest::new();
        let mut level = Field::root(&file, &value, Some(&pin)).object()?;
        let (max_life_point, multiplier) = options(level.get("options")?)?;
        let random_seed = level.get("randomSeed")?.int()?;
        level_rules(&mut level)?;
        let map = tile_map(level.get("mapData")?, prefabs)?;
        let waves = waves(level.get("waves")?, data, stage_id)?;
        let mut stage = Self {
            stage_id: stage_id.into(),
            inputs: vec![("row".into(), row_pin.0.get())],
            max_life_point,
            random_seed,
            map,
            waves,
            routes: Vec::new(),
            tables: Tables::new(),
            enemies: BTreeMap::new(),
        };
        if stage.max_life_point < 1 {
            return Err(unsupported(
                &file,
                "options.maxLifePoint",
                "require at least one life point",
            ));
        }
        if stage.random_seed < 0 {
            return Err(unsupported(
                &file,
                "randomSeed",
                "require non-negative map seed",
            ));
        }
        let mut used = BTreeSet::new();
        let mut spawns = BTreeMap::<&str, Vec<usize>>::new();
        for fragment in stage.waves.iter().flatten() {
            for action in &fragment.actions {
                if let ActionKind::Spawn {
                    key, route_index, ..
                } = &action.kind
                {
                    used.insert(*route_index);
                    spawns.entry(key).or_default().push(*route_index);
                }
            }
        }
        for (index, route) in level.get("routes")?.items()?.enumerate() {
            stage
                .routes
                .push(read_route(route, &stage.map, used.contains(&index))?);
        }
        for i in used {
            let Some(Some(route)) = stage.routes.get(i) else {
                return Err(unsupported(
                    &file,
                    "waves[].fragments[].actions[].routeIndex",
                    "SPAWN requires an existing WALK or FLY route",
                ));
            };
            route::build(&stage.map, route, &mut stage.tables)
                .map_err(|path| unsupported(&file, path, "require a reachable route leg"))?;
        }
        let templates = stage.enemy_refs(level.get("enemyDbRefs")?, data, &spawns, multiplier)?;
        level.close()?;
        if spawns.keys().any(|key| !templates.contains_key(*key)) {
            return Err(unsupported(
                &file,
                "waves[].fragments[].actions[].key",
                "SPAWN requires a referenced enemy id",
            ));
        }
        stage.inputs.push(("level".into(), pin.0.get()));
        for (key, (_, digest)) in &templates {
            stage.inputs.push((format!("enemy {key}"), *digest));
        }
        // Admission is last: every table rejection is a structurally supported stage.
        for (key, (enemy, _)) in templates {
            let (prefab, digest) = prefabs.enemy(&key)?;
            stage.inputs.push((format!("prefab {key}"), digest));
            stage.enemies.insert(key, (enemy, prefab));
        }
        Ok(stage)
    }

    fn enemy_refs(
        &self,
        refs: Field<'_>,
        data: &GameData,
        spawns: &BTreeMap<&str, Vec<usize>>,
        multiplier: f32,
    ) -> Result<BTreeMap<String, (EnemyData, u64)>> {
        let dt = FIXED_DELTA_TIME_FP.as_float();
        let mut resolved = BTreeSet::new();
        let mut templates = BTreeMap::new();
        for entry in refs.items()? {
            let mut reference = entry.object()?;
            let id = reference.get("id")?.string()?;
            let indices = spawns.get(id);
            let using = indices.is_some();
            let db = reference.get("useDb")?;
            let use_db = db.bool()?;
            db.require(!using || use_db, "SPAWN requires useDb true")?;
            let level = reference.get("level")?;
            let n = level.int()?;
            level.require(!using || n == 0, "SPAWN requires database level 0")?;
            let overrides = reference.get("overwrittenData")?.unpinned();
            let override_key = if overrides.value.is_null() {
                None
            } else {
                enemy_fields(overrides, using, false)?.0
            };
            reference.close()?;
            let (prefab_key, enemy) = data.resolve(id, override_key, using)?;
            if !resolved.insert(prefab_key.clone()) {
                return Err(unsupported(
                    refs.file,
                    "enemyDbRefs[]",
                    "require distinct resolved prefab keys",
                ));
            }
            if data.enemy_scripts.contains(id) || data.enemy_scripts.contains(&prefab_key) {
                return Err(unsupported(
                    &data.root.join(SCRIPTS),
                    "levelScriptDataEnemyDict",
                    "require enemy id and prefab key without scripts",
                ));
            }
            let Some(indices) = indices else { continue };
            let (mut enemy, digest) =
                enemy.ok_or_else(|| level.reject("require database entry at level 0"))?;
            enemy.move_speed =
                (Fp::from_float(enemy.move_speed) * Fp::from_float(multiplier)).as_float();
            let step = enemy.move_speed * dt;
            if !(step > 0.0 && step <= 0.05) {
                return Err(unsupported(
                    &data.root.join(ENEMIES),
                    "enemies[].value[].enemyData.attributes.moveSpeed",
                    "require movement per tick in (0, 0.05]",
                ));
            }
            for &index in indices {
                if enemy.motion != self.routes[index].as_ref().expect("resolved route").mode {
                    return Err(unsupported(
                        &data.root.join(ENEMIES),
                        "enemies[].value[].enemyData.motion",
                        "require motion matching every SPAWN route",
                    ));
                }
            }
            templates.insert(prefab_key, (enemy, digest));
        }
        Ok(templates)
    }
}

fn options(f: Field<'_>) -> Result<(i32, f32)> {
    let mut o = f.object()?;
    let life = o.get("maxLifePoint")?.int()?;
    let m = o.get("moveMultiplier")?;
    let multiplier = m.float()?;
    m.require(multiplier == 0.5, "require moveMultiplier 0.5")?;
    Neutral::True.check(&o.get("steeringEnabled")?)?;
    if let Some(limit) = o.optional("maxPlayTime") {
        let limit = limit.unpinned();
        limit.require(limit.float()? <= 0.0, "require a non-positive time limit")?;
    }
    o.allow(&["configBlackBoard"], Neutral::Null)?;
    o.allow(
        &[
            "functionDisableMask",
            "enemyTauntLevelPow",
            "deployCostPostDelta",
            "deployCostPostDeltaMinCost",
        ],
        Neutral::Zero,
    )?;
    o.allow(
        &[
            "isTrainingLevel",
            "isHardTrainingLevel",
            "isPredefinedCardsSelectable",
            "displayRestTime",
            "reachableCheckIgnoreStartTile",
        ],
        Neutral::False,
    )?;
    // Deployment and cost have no consumer without operators.
    o.ignore(&[
        "characterLimit",
        "initialCost",
        "maxCost",
        "costIncreaseTime",
    ]);
    o.close()?;
    Ok((life, multiplier))
}

fn level_rules(level: &mut Object<'_>) -> Result<()> {
    let runes = level.get("runes")?;
    if !runes.value.is_null() {
        for rune in runes.items()? {
            // The body of a rune outside NORMAL is opaque.
            let mut rune = rune.object()?;
            let mask = rune.get("difficultyMask")?;
            mask.require(mask.int()? & 1 == 0, "require NORMAL bit clear")?;
            rune.end_object();
        }
    }
    level.allow(
        &[
            "globalBuffs",
            "extraRoutes",
            "enemies",
            "excludeCharIdList",
            "tilesDisallowToLocate",
        ],
        Neutral::EmptyArray,
    )?;
    level.allow(
        &["optionalRunes", "branches", "runtimeData"],
        Neutral::EmptyObject,
    )?;
    level.allow(&["operaConfig"], Neutral::Null)?;
    level.allow(&["mapId", "cameraPlugin"], Neutral::EmptyString)?;
    for key in ["predefines", "hardPredefines"] {
        if let Some(f) = level.optional(key) {
            if f.value.is_null() {
                continue;
            }
            let mut lists = f.unpinned().object()?;
            for name in [
                "characterInsts",
                "tokenInsts",
                "characterCards",
                "tokenCards",
            ] {
                let list = lists.get(name)?;
                list.require(list.items()?.len() == 0, "require an empty preset list")?;
            }
            lists.close()?;
        }
    }
    // Identity comes from the stage row; audio is presentation only.
    level.ignore(&["levelId", "bgmEvent", "environmentSe"]);
    Ok(())
}

fn tile_map(field: Field<'_>, prefabs: &PrefabTable) -> Result<TileMap> {
    let mut o = field.object()?;
    let mut tiles = Vec::new();
    for t in o.get("tiles")?.items()? {
        let mut tile = t.object()?;
        let key = tile.get("tileKey")?;
        let admitted = prefabs
            .tiles
            .get(key.string()?)
            .ok_or_else(|| key.reject("require a tile prefab row"))?;
        admitted.map_err(|rule| key.reject(rule))?;
        for name in ["blackboard", "effects"] {
            Neutral::Null.check(&tile.get(name)?)?;
        }
        tile.allow(&["playerSideMask"], Neutral::Zero)?;
        let f = tile.get("passableMask")?;
        let mask = f.int()?;
        f.require((0..=3).contains(&mask), "require passable mask 0 through 3")?;
        tiles.push(mask as u8);
        // Deployment metadata is independent of passability.
        tile.ignore(&["heightType", "buildableType", "advancedBuildableMask"]);
        tile.close()?;
    }
    let grid = o.get("map")?;
    let rows = grid.nonempty()?;
    let height = rows.len();
    let mut width = 0;
    let mut masks = Vec::new();
    for (r, row) in rows.enumerate() {
        let cells = row.nonempty()?;
        if r == 0 {
            width = cells.len();
        }
        grid.require(cells.len() == width, "require a rectangular tile map")?;
        for cell in cells {
            let index = cell.int()?;
            masks.push(
                *tiles
                    .get(index as usize)
                    .ok_or_else(|| cell.reject("require an index into tiles"))?,
            );
        }
    }
    for (name, expected) in [("width", width), ("height", height)] {
        if let Some(f) = o.optional(name) {
            let f = f.unpinned();
            f.require(
                f.int()? as usize == expected,
                "require matching map dimension",
            )?;
        }
    }
    o.allow(
        &["blockEdges", "tags", "effects", "layerRects"],
        Neutral::EmptyArray,
    )?;
    o.close()?;
    Ok(TileMap::new(width, height, masks))
}

fn waves(f: Field<'_>, data: &GameData, stage_id: &str) -> Result<Vec<Vec<Fragment>>> {
    let rows = f.nonempty()?;
    let count = rows.len();
    let mut waves = Vec::with_capacity(count);
    for (i, wave) in rows.enumerate() {
        let mut wave = wave.object()?;
        Neutral::Zero.check(&wave.get("preDelay")?)?;
        Neutral::Zero.check(&wave.get("postDelay")?)?;
        let limit = wave.get("maxTimeWaitingForNextWave")?;
        let time = limit.float()?;
        limit.require(
            i + 1 == count || time < -1e-5,
            "non-final waves require an untimed release (< -1e-5)",
        )?;
        wave.allow(&["advancedWaveTag"], Neutral::Null)?;
        wave.ignore(&["name"]); // Editor label.
        let mut fragments = Vec::new();
        for row in wave.get("fragments")?.nonempty()? {
            let mut row = row.object()?;
            let delay = row.get("preDelay")?;
            let mut fragment = Fragment {
                pre_delay: delay.float()?,
                actions: Vec::new(),
            };
            delay.require(
                fragment.pre_delay >= 0.0,
                "require non-negative fragment delay",
            )?;
            row.ignore(&["name"]); // Editor label.
            for field in row.get("actions")?.nonempty()? {
                fragment
                    .actions
                    .push(action(field, data, stage_id, fragment.pre_delay)?);
            }
            row.close()?;
            fragments.push(fragment);
        }
        wave.close()?;
        waves.push(fragments);
    }
    Ok(waves)
}

fn action(f: Field<'_>, data: &GameData, stage_id: &str, fragment_delay: f32) -> Result<Action> {
    let mut o = f.object()?;
    let delay = o.get("preDelay")?;
    let pre_delay = delay.float()?;
    let ty = o.get("actionType")?;
    let kind = match ty.int()? {
        0 => {
            o.allow(&["autoDisplayEnemyInfo"], Neutral::False)?;
            let route = o.get("routeIndex")?;
            ActionKind::Spawn {
                key: o.get("key")?.string()?.into(),
                route_index: usize::try_from(route.int()?)
                    .map_err(|_| route.reject("require non-negative route index"))?,
                count: o.get("count")?.int()?,
                interval: o.get("interval")?.float()?,
                auto_preview_route: o.get("autoPreviewRoute")?.bool()?,
            }
        }
        2 => {
            data.story(o.get("key")?, stage_id)?;
            ActionKind::Story
        }
        5 => {
            o.ignore(&["key"]); // Presentation only.
            ActionKind::DisplayEnemyInfo
        }
        _ => return Err(ty.reject("require SPAWN (0), STORY (2) or DISPLAY_ENEMY_INFO (5)")),
    };
    let action = Action { pre_delay, kind };
    delay.require(action.pre_delay >= 0.0, "require non-negative action delay")?;
    if let ActionKind::Spawn {
        count,
        interval,
        auto_preview_route,
        ..
    } = action.kind
    {
        if count < 1 {
            return Err(unsupported(
                o.field.file,
                &o.path("count"),
                "require at least one spawn",
            ));
        }
        if interval < 0.0 {
            return Err(unsupported(
                o.field.file,
                &o.path("interval"),
                "require non-negative spawn interval",
            ));
        }
        if auto_preview_route {
            delay.require(
                (action.pre_delay + fragment_delay) - 3.0 >= 0.0,
                "preview requires at least three seconds of combined delay",
            )?;
        }
    } else {
        // These fields only affect generated SPAWN items.
        o.ignore(&[
            "count",
            "interval",
            "routeIndex",
            "autoPreviewRoute",
            "autoDisplayEnemyInfo",
        ]);
    }
    o.allow(
        &[
            "hiddenGroup",
            "randomSpawnGroupKey",
            "randomSpawnGroupPackKey",
            "extraMeta",
            "actionId",
        ],
        Neutral::Null,
    )?;
    o.allow(&["randomType", "refreshType", "weight"], Neutral::Zero)?;
    o.allow(&["managedByScheduler"], Neutral::True)?;
    o.allow(
        &[
            "dontBlockWave",
            "forceBlockWaveInBranch",
            "notCountInTotal",
            "isUnharmfulAndAlwaysCountAsKilled",
            "useExtraRoute",
            "blockFragment",
        ],
        Neutral::False,
    )?;
    o.ignore(&["isValid"]); // Recomputed on the client.
    o.close()?;
    Ok(action)
}

impl GameData {
    fn story(&self, key: Field<'_>, stage_id: &str) -> Result<()> {
        let name = key.string()?;
        let value = self.stories.get(name).ok_or_else(|| {
            key.reject("require an existing story row; missing rows play unconditionally")
        })?;
        let file = self.root.join(STORIES);
        let mut row = Field {
            path: format!("[{name}]"),
            ..Field::root(&file, value, key.pin)
        }
        .object()?;
        let disabled = row.get("disabled")?;
        disabled.require(!disabled.bool()?, "require enabled story")?;
        let repeat = row.get("repeatable")?;
        repeat.require(repeat.bool()?, "require repeatable story")?;
        let mut condition = row.get("condition")?.object()?;
        for (name, value, rule) in [
            ("minProgress", 0, "require minimum progress 0"),
            ("maxProgress", -1, "require maximum progress -1"),
            ("minPlayerLevel", 1, "require minimum player level 1"),
        ] {
            let field = condition.get(name)?;
            field.require(field.int()? == value, rule)?;
        }
        for name in ["requiredFlags", "excludedFlags"] {
            let flags = condition.get(name)?;
            flags.require(flags.items()?.len() == 0, "require an empty flag list")?;
        }
        let stages = condition.get("requiredStages")?;
        let mut items = stages.items()?;
        stages.require(
            items.len() == 1,
            "require exactly this stage with state range 0..1",
        )?;
        let mut stage = items.next().expect("one stage").object()?;
        let id = stage.get("stageId")?;
        id.require(id.string()? == stage_id, "require the current stage id")?;
        for (name, state, rule) in [
            ("minState", 0, "require minState 0"),
            ("maxState", 1, "require maxState 1"),
        ] {
            let f = stage.get(name)?;
            f.require(f.int()? == state, rule)?;
        }
        stage.close()?;
        condition.close()?;
        // The trigger is bypassed; a cleared stage fails this condition before playback.
        row.ignore(&[
            "id",
            "needCommit",
            "videoResource",
            "trigger",
            "setProgress",
            "setFlags",
            "completedRewards",
        ]);
        row.close()
    }
}

fn grid(f: Field<'_>) -> Result<GridPosition> {
    let mut o = f.object()?;
    let p = GridPosition {
        row: o.get("row")?.int()?,
        col: o.get("col")?.int()?,
    };
    o.close()?;
    Ok(p)
}

fn vector(f: Field<'_>) -> Result<(f32, f32)> {
    let mut o = f.object()?;
    let p = (o.get("x")?.float()?, o.get("y")?.float()?);
    o.close()?;
    Ok(p)
}

fn read_route(f: Field<'_>, map: &TileMap, used: bool) -> Result<Option<Route>> {
    if f.value.is_null() {
        return Ok(None);
    }
    let f = if used { f } else { f.unpinned() };
    let mut o = f.object()?;
    let mode = o.get("motionMode")?.int()?;
    let diagonal = o.get("allowDiagonalMove")?;
    let allow = diagonal.bool()?;
    diagonal.require(!used || allow, "require diagonal movement")?;
    for name in [
        "visitEveryTileCenter",
        "visitEveryNodeCenter",
        "visitEveryCheckPoint",
    ] {
        if let Some(flag) = o.optional(name) {
            let value = flag.unpinned();
            let enabled = value.bool()?;
            value.require(!used || !enabled, "require false or absent")?;
        }
    }
    let offset = vector(o.get("spawnOffset")?.unpinned())?;
    if used && offset != (0.0, 0.0) {
        return Err(unsupported(
            o.field.file,
            &o.path("spawnOffset"),
            "require zero spawn offset",
        ));
    }
    let mut route = Route {
        mode,
        start: grid(o.get("startPosition")?)?,
        end: grid(o.get("endPosition")?)?,
        spawn_random_range: vector(o.get("spawnRandomRange")?)?,
        checkpoints: Vec::new(),
    };
    if used && (route.spawn_random_range.0 < 0.0 || route.spawn_random_range.1 < 0.0) {
        return Err(unsupported(
            o.field.file,
            &o.path("spawnRandomRange"),
            "require non-negative x and y",
        ));
    }
    if used && (route.spawn_random_range.0 > 0.5 || route.spawn_random_range.1 > 0.5) {
        return Err(unsupported(
            o.field.file,
            &o.path("spawnRandomRange"),
            "require x and y at most 0.5",
        ));
    }
    if used && matches!(mode, 0 | 1) {
        for (name, pos) in [("startPosition", route.start), ("endPosition", route.end)] {
            if !map.contains(pos) {
                return Err(unsupported(
                    o.field.file,
                    &o.path(name),
                    "require a position inside the map",
                ));
            }
        }
    }
    let cps = o.get("checkpoints")?;
    if !cps.value.is_null() {
        for (index, item) in cps.items()?.enumerate() {
            let mut cp = item.object()?;
            let ty = cp.get("type")?;
            let kind = ty.int()?;
            let pos = cp.get("position")?;
            let time = cp.get("time")?;
            let offset = vector(cp.get("reachOffset")?.unpinned())?;
            if used && offset != (0.0, 0.0) {
                return Err(unsupported(
                    cp.field.file,
                    &cp.path("reachOffset"),
                    "require zero reach offset",
                ));
            }
            let distance = cp.get("reachDistance")?.unpinned();
            let reach = distance.float()?;
            distance.require(!used || reach == 0.0, "require zero reach distance")?;
            let random = cp.get("randomizeReachOffset")?.unpinned();
            let randomize = random.bool()?;
            random.require(!used || !randomize, "require false")?;
            let point = match (used, kind) {
                (false, _) => {
                    grid(pos)?;
                    time.float()?;
                    cp.close()?;
                    continue;
                }
                (true, 0) => {
                    time.unpinned().float()?;
                    Checkpoint::Move { target: grid(pos)? }
                }
                (true, 1) => {
                    grid(pos.unpinned())?;
                    ty.require(index != 0, "WAIT cannot be the first checkpoint")?;
                    Checkpoint::WaitForSeconds {
                        time: Fp::from_float(time.float()?),
                    }
                }
                (true, _) => return Err(ty.reject("require MOVE (0) or WAIT_FOR_SECONDS (1)")),
            };
            match point {
                Checkpoint::Move { target } if !map.contains(target) => {
                    return Err(unsupported(
                        cp.field.file,
                        &cp.path("position"),
                        "require MOVE position inside map",
                    ));
                }
                Checkpoint::WaitForSeconds { time } if time <= Fp::from(0) => {
                    return Err(unsupported(
                        cp.field.file,
                        &cp.path("time"),
                        "require positive WAIT time",
                    ));
                }
                Checkpoint::Move { .. } | Checkpoint::WaitForSeconds { .. } => {
                    route.checkpoints.push(point)
                }
            }
            cp.close()?;
        }
    }
    o.close()?;
    Ok((used && matches!(mode, 0 | 1)).then_some(route))
}

// EnemyData and overwrittenData have the same schema; only defined fields override.
fn defined<'a, T>(f: Field<'a>, read: fn(&Field<'a>) -> Result<T>) -> Result<Option<T>> {
    let mut o = f.object()?;
    let value = if o.get("m_defined")?.bool()? {
        Some(read(&o.get("m_value")?)?)
    } else {
        o.ignore(&["m_value"]); // Serialized storage is inactive.
        None
    };
    o.close()?;
    Ok(value)
}

fn enemy_fields(
    f: Field<'_>,
    used: bool,
    database: bool,
) -> Result<(Option<&str>, Option<EnemyData>)> {
    let mut o = f.object()?;
    let key = defined(o.get("prefabKey")?, Field::string)?;
    let motion = defined(o.get("motion")?, Field::int)?;
    let life = defined(o.get("lifePointReduce")?, Field::int)?;
    let hidden = defined(o.get("notCountInTotal")?, Field::bool)?;
    let mut attributes = o.get("attributes")?.object()?;
    let speed = defined(attributes.get("moveSpeed")?, Field::float)?;
    for name in ["skills", "talentBlackboard", "spData"] {
        let f = o.get(name)?;
        if used {
            Neutral::Null.check(&f)?;
        }
    }
    let enemy = match (used, database) {
        (false, _) => None,
        (true, false) => {
            for (name, present) in [
                ("prefabKey", key.is_some()),
                ("motion", motion.is_some()),
                ("lifePointReduce", life.is_some()),
                ("notCountInTotal", hidden.is_some()),
                ("attributes.moveSpeed", speed.is_some()),
            ] {
                if present {
                    return Err(unsupported(
                        o.field.file,
                        &o.path(name),
                        "require undefined override",
                    ));
                }
            }
            None
        }
        (true, true) => {
            if life != Some(1) {
                return Err(unsupported(
                    o.field.file,
                    &o.path("lifePointReduce"),
                    "require defined life reduction 1",
                ));
            }
            if hidden == Some(true) {
                return Err(unsupported(
                    o.field.file,
                    &o.path("notCountInTotal"),
                    "require false or undefined",
                ));
            }
            Some(EnemyData {
                motion: motion.ok_or_else(|| {
                    unsupported(o.field.file, &o.path("motion"), "require defined motion")
                })?,
                move_speed: speed.ok_or_else(|| {
                    unsupported(
                        o.field.file,
                        &attributes.path("moveSpeed"),
                        "require defined speed",
                    )
                })?,
            })
        }
    };
    // Combat attributes, presentation and rewards are outside no-operator movement.
    attributes.ignore(&[
        "maxHp",
        "atk",
        "def",
        "magicResistance",
        "cost",
        "blockCnt",
        "attackSpeed",
        "baseAttackTime",
        "respawnTime",
        "hpRecoveryPerSec",
        "spRecoveryPerSec",
        "maxDeployCount",
        "massLevel",
        "baseForceLevel",
        "tauntLevel",
        "epDamageResistance",
        "epResistance",
        "damageHitratePhysical",
        "damageHitrateMagical",
        "epBreakRecoverSpeed",
        "blockVolume",
        "stunImmune",
        "silenceImmune",
        "sleepImmune",
        "frozenImmune",
        "levitateImmune",
        "disarmedCombatImmune",
        "fearedImmune",
        "palsyImmune",
        "attractImmune",
        "teleportImmune",
        "groundBoundImmune",
        "isolateImmune",
    ]);
    attributes.close_enemy()?;
    o.ignore(&[
        "name",
        "description",
        "applyWay",
        "enemyTags",
        "levelType",
        "rangeRadius",
        "numOfExtraDrops",
        "viewRadius",
    ]);
    o.close_enemy()?;
    Ok((key, enemy))
}

impl GameData {
    fn resolve(
        &self,
        id: &str,
        override_key: Option<&str>,
        used: bool,
    ) -> Result<(String, Option<(EnemyData, u64)>)> {
        // Even unused templates participate in the pairwise distinctness rule.
        if let Some(key) = override_key {
            return Ok((key.into(), None));
        }
        let Some(levels) = self.enemies.get(id) else {
            return Ok((id.into(), None));
        };
        let file = self.root.join(ENEMIES);
        let rows = Field {
            path: "enemies[].value".into(),
            ..Field::root(&file, levels, None)
        };
        for entry in rows.items()? {
            let pin = Digest::new();
            let mut row = Field {
                pin: used.then_some(&pin),
                ..entry
            }
            .object()?;
            if row.get("level")?.int()? != 0 {
                // Other levels do not contribute to the selected entry's pin.
                row.ignore(&["enemyData"]);
                row.close()?;
                continue;
            }
            let (prefab, enemy) = enemy_fields(row.get("enemyData")?, used, true)?;
            if used && prefab != Some(id) {
                return Err(unsupported(
                    &file,
                    &row.path("enemyData.prefabKey"),
                    "require defined prefab key equal to enemy id",
                ));
            }
            row.close()?;
            return match prefab {
                Some(key) => Ok((key.into(), enemy.map(|e| (e, pin.0.get())))),
                None => Ok((id.into(), None)),
            };
        }
        Ok((id.into(), None))
    }
}
