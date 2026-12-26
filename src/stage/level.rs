use super::map::{Tile, TileMap};
use super::parameters::{
    Attributes, EnemyLayer, EnemyLayers, EnemyRow, HIT_RATE_RULE, HIT_RATES, MemberTables,
};
use super::prefab::Prefab;
use super::route::{self, Checkpoint, Route, Tables};
use super::{GridPosition, LoadError, PrefabData};
use crate::engine::{Attribute, FIXED_DELTA_TIME_FP, Fp};
use crate::entity::{ELEMENT_NAMES, Element, ElementBreak, Masks};
use crate::parts::buff::{BuffTable, in_range};
use crate::read::Rule::{self, Abilities, Data, Enemies, Levels, Scope, Waves};
use crate::read::{
    Dict, Failure, Field, Fields, Log, Object, Reported, Result, Table, Unused, every,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const STAGES: &str = "excel/stage_table.json";
const ENEMIES: &str = "levels/enemydata/enemy_database.json";
const STORIES: &str = "excel/story_table.json";
const MISC: &str = "battle/battle_misc_table.json";
const SCRIPTS: &str = "battle/level_script_table.json";
const BREAKS: &str = "battle/ep_breakbuff_table.json";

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
    /// `subject` names what lacks the part that would execute another value.
    fn check(self, field: &Field<'_>, subject: fn(&'static str) -> Rule) {
        let value = field.value;
        let (neutral, rule) = match self {
            Self::Null => (value.is_null(), "require null"),
            Self::EmptyArray => (
                value.is_null() || value.as_array().is_some_and(Vec::is_empty),
                "require null or empty array",
            ),
            Self::EmptyObject => (
                value.is_null() || value.as_object().is_some_and(Map::is_empty),
                "require null or empty object",
            ),
            Self::EmptyString => (
                value.is_null() || value == "",
                "require null or empty string",
            ),
            Self::Zero => match value.as_f64() {
                Some(number) => (number as f32 == 0., "require zero"),
                None => {
                    field.shape("number");
                    return;
                }
            },
            Self::False | Self::True => {
                let expected = matches!(self, Self::True);
                let rule = if expected {
                    "require true"
                } else {
                    "require false"
                };
                match field.bool() {
                    Ok(value) => (value == expected, rule),
                    Err(Reported { .. }) => return,
                }
            }
        };
        field.check(neutral, subject(rule));
    }
}

impl Object<'_> {
    /// The members with these `names`, if they are there, are of this `form`.
    fn allow(&mut self, names: &[&str], form: Neutral, subject: fn(&'static str) -> Rule) {
        for name in names {
            if let Some(field) = self.optional(name) {
                form.check(&field, subject);
            }
        }
    }

    /// As [`Self::allow`], but each must be there.
    fn neutral(&mut self, names: &[&str], form: Neutral, subject: fn(&'static str) -> Rule) {
        for name in names {
            if let Ok(field) = self.get(name) {
                form.check(&field, subject);
            }
        }
    }
}

pub struct GameData {
    pub(super) root: PathBuf,
    stages: Dict,
    four_star: BTreeSet<String>,
    custom: BTreeSet<String>,
    conditions: BTreeSet<String>,
    scenes: BTreeSet<String>,
    slowing: String,
    /// The kinds of the tiles by their keys (`tileTypeDict`).
    tile_kinds: BTreeMap<String, i32>,
    level_scripts: BTreeSet<String>,
    enemy_scripts: BTreeSet<String>,
    stories: Dict,
    pub(super) enemy_file: PathBuf,
    pub(super) enemies: BTreeMap<String, Value>,
    pub(super) members: MemberTables,
    /// The buff templates, by name. The file has 31 MB.
    pub(super) templates: Table,
    pub(super) buffs: BuffTable,
    pub(super) breaks: BTreeMap<Element, ElementBreak>,
}

fn keys(field: Field<'_>) -> Result<BTreeSet<String>> {
    Ok(field.dict()?.keys().cloned().collect())
}

/// What the stage table says beside its rows.
struct StageTable {
    stages: Dict,
    four_star: BTreeSet<String>,
    custom: BTreeSet<String>,
    conditions: BTreeSet<String>,
}

fn stage_table(log: &Log, root: &Path) -> Result<StageTable> {
    let file = root.join(STAGES);
    let mut data = log.json(&file)?;
    let mut table = Field::root(log, &file, &data).object()?;
    let stages = table.get("stages").and_then(|f| f.dict());
    let four_star = table.get("spNormalStageIdFor4StarList");
    let four_star =
        four_star.and_then(|f| every(f.items()?.map(|f| f.string().map(str::to_owned))));
    let custom = table.get("actCustomStageDatas").and_then(keys);
    let conditions = table.get("stageStartConds").and_then(keys);
    table.verify(
        "runeStageGroups",
        Field::dict,
        |dict| dict.is_empty(),
        Levels("require an empty stage-group rune dictionary"),
    );
    // Presentation, unlocks, rewards and modes excluded by the selected row.
    table.ignore(
        Unused::Battle,
        &[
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
        ],
    );
    table.close();
    stages?;
    let Value::Object(stages) = data["stages"].take() else {
        unreachable!()
    };
    Ok(StageTable {
        stages,
        four_star: four_star?.into_iter().collect(),
        custom: custom?,
        conditions: conditions?,
    })
}

fn enemy_table(log: &Log, file: &Path) -> Result<BTreeMap<String, Value>> {
    let mut data = log.json(file)?;
    let mut table = Field::root(log, file, &data).object()?;
    let entries = table.get("enemies").and_then(|f| f.array());
    table.close();
    entries?;
    let Value::Array(rows) = data["enemies"].take() else {
        unreachable!()
    };
    let mut enemies = BTreeMap::new();
    for mut row in rows {
        let entry = Field {
            path: "enemies[]".into(),
            ..Field::root(log, file, &row)
        };
        let Ok(mut entry) = entry.object() else {
            continue;
        };
        let (key, value) = (entry.string("key"), entry.get("value").is_ok());
        entry.close();
        let (Ok(key), true) = (key.map(str::to_owned), value) else {
            continue;
        };
        if enemies.insert(key, row["value"].take()).is_some() {
            log.refuse(file, "enemies[].key", Data("require unique enemy ids"));
        }
    }
    Ok(enemies)
}

/// Of battle_misc_table.json.
struct Misc {
    /// The levels, in lower case, that load the scene of another one.
    pairs: BTreeSet<String>,
    /// The template of the buff that slows a unit down.
    slowing: String,
    /// The kinds of the tiles by their keys.
    kinds: BTreeMap<String, i32>,
}

fn misc(log: &Log, root: &Path) -> Result<Misc> {
    let file = root.join(MISC);
    let data = log.json(&file)?;
    let mut table = Field::root(log, &file, &data).object()?;
    let pairs = table.get("levelScenePairs").and_then(keys);
    let slowing = table.get("miscConfig").and_then(|config| {
        let mut config = config.object()?;
        let slowing = config.get("slowDownTemplateKey");
        // DOZE plays it (2B75304). A unit that attacks has no events in it (`check_replacements`).
        let doze = config.get("defaultDozeAnim").and_then(|doze| {
            doze.check(doze.string()? == "Idle", Abilities("require Idle"));
            Ok(())
        });
        // Animations, and another game mode.
        config.ignore(
            Unused::Battle,
            &[
                "palsyOverflowEffect",
                "defaultDozeAnimPlaybackSpeed",
                "AUTOCHESS",
            ],
        );
        config.ignore(Unused::T12, &["palsyLimitedStackCnt"]); // Of PalsyController (2BCF7E4).
        config.ignore(Unused::P6, &["prdBaseProbs"]); // Of DicePRD (3285E08).
        config.close();
        doze?;
        Ok(slowing?.string()?.to_owned())
    });
    let kinds = table.get("tileTypeDict").and_then(tile_kinds);
    let shown = &["effectBlacklist", "particleEffectManagerConfigs"];
    table.ignore(Unused::Battle, shown);
    table.close();
    let pairs = pairs?.iter().map(|key| key.to_lowercase()).collect();
    Ok(Misc {
        pairs,
        slowing: slowing?,
        kinds: kinds?,
    })
}

/// `tileTypeDict`: the TileTypesMask of each key of a tile that is there, whatever its class (2C07DB4).
fn tile_kinds(table: Field<'_>) -> Result<BTreeMap<String, i32>> {
    const KINDS: &[(&str, i32)] = &[
        ("HOLE", 1 << 1),
        ("END", 1 << 2),
        ("START", 1 << 3),
        ("FAKE_HIGHLAND", 1 << 4),
        ("RESPAWN_ABNORMAL", 1 << 5),
    ];
    let mut kinds = BTreeMap::new();
    for (name, keys) in table.members()? {
        let kind = KINDS.iter().find(|(known, _)| *known == name);
        let (_, kind) = kind.ok_or_else(|| keys.reject(Data("require a TileTypesMask")))?;
        for key in keys.items()? {
            *kinds.entry(key.string()?.to_owned()).or_default() |= kind;
        }
    }
    Ok(kinds)
}

/// EPBreakBuffDB (cs 469110).
fn breaks(log: &Log, root: &Path) -> Result<BTreeMap<Element, ElementBreak>> {
    let file = root.join(BREAKS);
    let data = log.json(&file)?;
    let rows = every(
        Field::root(log, &file, &data)
            .members()?
            .map(|(name, row)| {
                let element = ELEMENT_NAMES.iter().find(|(known, _)| *known == name);
                let element = element.ok_or_else(|| row.reject(Data("require an ElementType")));
                let mut row = row.object()?;
                let mut seconds = |name| {
                    let field = row.get(name)?;
                    let seconds = field.float()?;
                    let rule = Data("require binary32 within FP range");
                    field.require(in_range(seconds), rule)?;
                    Ok(seconds)
                };
                let (ally, other) = (
                    seconds("elementBreakDuration"),
                    seconds("enemyElementBreakDuration"),
                );
                let buffs = Fields::words(&mut row, "elementBuffs");
                row.close();
                let (ally, other, buffs) = (ally?, other?, buffs?);
                Ok((element?.1, ElementBreak { ally, other, buffs }))
            }),
    )?;
    Ok(rows.into_iter().collect())
}

/// The levels and the enemies that have scripts.
fn scripts(log: &Log, root: &Path) -> Result<[BTreeSet<String>; 2]> {
    let file = root.join(SCRIPTS);
    let data = log.json(&file)?;
    let mut table = Field::root(log, &file, &data).object()?;
    let levels = table.get("levelScriptDataLevelDict").and_then(keys);
    let enemies = table.get("levelScriptDataEnemyDict").and_then(keys);
    for key in [
        "levelScriptDataGameModeDict",
        "levelScriptDataCharacterDict",
    ] {
        table.verify(
            key,
            Field::dict,
            |dict| dict.is_empty(),
            Levels("require an empty script dictionary"),
        );
    }
    table.verify(
        "levelScriptDataMiscList",
        Field::array,
        |items| items.is_empty(),
        Levels("require an empty script list"),
    );
    table.close();
    Ok([levels?, enemies?])
}

impl GameData {
    pub fn open(data_root: &Path) -> std::result::Result<GameData, LoadError> {
        Log::load(|log| Self::read(log, data_root))
    }

    fn read(log: &Log, root: &Path) -> Result<Self> {
        fs::metadata(root).map_err(|source| {
            log.report(Failure::Read {
                path: root.into(),
                source: Arc::new(source),
            })
        })?;
        let table = stage_table(log, root);
        let enemy_file = root.join(ENEMIES);
        let enemies = enemy_table(log, &enemy_file);
        let file = root.join(STORIES);
        let stories = log.json(&file).and_then(|stories| match stories {
            Value::Object(stories) => Ok(stories),
            _ => Err(log.shape(&file, String::new(), "story dictionary")),
        });
        let misc = misc(log, root);
        let scripts = scripts(log, root);
        let breaks = breaks(log, root);
        let members = MemberTables::open(log, root);
        let table = table?;
        let [level_scripts, enemy_scripts] = scripts?;
        let misc = misc?;
        let (scenes, slowing) = (misc.pairs, misc.slowing);
        Ok(Self {
            root: root.into(),
            stages: table.stages,
            four_star: table.four_star,
            custom: table.custom,
            conditions: table.conditions,
            scenes,
            slowing,
            tile_kinds: misc.kinds,
            level_scripts,
            enemy_scripts,
            stories: stories?,
            enemy_file,
            enemies: enemies?,
            members: members?,
            templates: Table::new(root.join("battle/buff_template_data.json")),
            buffs: BuffTable::new(root),
            breaks: breaks?,
        })
    }

    pub fn stage_ids(&self) -> impl Iterator<Item = &str> {
        self.stages.keys().map(String::as_str)
    }

    /// The level file of a stage. What its row asks for beside does not keep the level from being read.
    pub(super) fn read_level(&self, log: &Log, id: &str) -> Result<(PathBuf, Value, String)> {
        let file = self.root.join(STAGES);
        let path = format!("stages[{id}]");
        let value = self.stages.get(id);
        let value =
            value.ok_or_else(|| log.refuse(&file, &*path, Data("require a known stage id")))?;
        let mut row = Field {
            path,
            ..Field::root(log, &file, value)
        }
        .object()?;
        row.verify(
            "stageId",
            Field::string,
            |own| own == id,
            Data("stageId must equal the dictionary key"),
        );
        let level = row.get("levelId");
        for (name, known, rule) in [
            (
                "stageType",
                &["MAIN", "SUB", "DAILY"][..],
                "require MAIN, SUB or DAILY",
            ),
            ("difficulty", &["NORMAL"], "require NORMAL difficulty"),
            ("diffGroup", &["NONE"], "require NONE difficulty group"),
            (
                "performanceStageFlag",
                &["NORMAL_STAGE"],
                "require NORMAL_STAGE",
            ),
        ] {
            row.verify(
                name,
                Field::string,
                |value| known.contains(&value),
                Scope(rule),
            );
        }
        for (name, keys) in [
            ("spNormalStageIdFor4StarList", &self.four_star),
            ("actCustomStageDatas", &self.custom),
            ("stageStartConds", &self.conditions),
        ] {
            if keys.contains(id) {
                log.refuse(&file, name, Scope("stage id must not be listed"));
            }
        }
        row.neutral(
            &[
                "isStoryOnly",
                "isPredefined",
                "isHardPredefined",
                "isSkillSelectablePredefined",
                "isStagePatch",
            ],
            Neutral::False,
            Levels,
        );
        row.verify(
            "maxSlot",
            Field::int,
            |most| most == -1,
            Levels("require maxSlot -1"),
        );
        row.neutral(&["canBattleReplay"], Neutral::True, Levels);
        // Economy, navigation and presentation do not affect a replay.
        row.ignore(
            Unused::Battle,
            &[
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
            ],
        );
        row.close();
        let level = level?;
        level.require(!level.value.is_null(), Data("require a battle level id"))?;
        let level_id = level.string()?.to_lowercase();
        let name = |s: &str| !matches!(s, "" | "." | "..") && !s.contains('\\');
        level.require(
            level_id.split('/').all(name),
            Data("require a relative level path beneath levels/"),
        )?;
        let last = level_id.rsplit('/').next().expect("nonempty path");
        if self.level_scripts.contains(last) {
            let rule = Levels("require a level without scripts");
            log.refuse(&self.root.join(SCRIPTS), "levelScriptDataLevelDict", rule);
        }
        level.require(
            !self.scenes.contains(&level_id),
            Scope("require a level without a scene redirect"),
        )?;
        let path = self.root.join("levels").join(format!("{level_id}.json"));
        if matches!(path.try_exists(), Ok(false)) {
            let rule = "require an existing level file at levels/<levelId in lower case>.json";
            return Err(level.reject(Data(rule)));
        }
        let value = log.json(&path)?;
        Ok((path, value, level_id))
    }
}

#[derive(Clone)]
pub struct Stage {
    stage_id: String,
    pub(crate) max_life_point: i32,
    pub(crate) random_seed: i32,
    pub(crate) map: TileMap,
    pub(crate) waves: Vec<Vec<Fragment>>,
    pub(crate) routes: Vec<Option<Route>>,
    /// The start column of every route but the placeholders, those no enemy takes included.
    pub(super) starts: Vec<i32>,
    pub(super) tables: Tables,
    pub(crate) enemies: BTreeMap<String, (EnemyData, Prefab)>,
    /// `slowDownTemplateKey`: the buff with this template lasts as long as it says on a unit that is slowed
    /// down.
    pub(crate) slowing: String,
    /// What the break of each element brings, if it brings anything.
    pub(crate) breaks: BTreeMap<Element, ElementBreak>,
}

#[derive(Clone)]
pub(crate) struct Fragment {
    pub(crate) pre_delay: f32,
    pub(crate) actions: Vec<Action>,
}

#[derive(Clone)]
pub(crate) struct Action {
    pub(crate) pre_delay: f32,
    pub(crate) kind: ActionKind,
}

#[derive(Clone)]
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

#[derive(Clone)]
pub(crate) struct EnemyData {
    pub(crate) motion: i32,
    pub(crate) move_speed: f32,
    pub(crate) life_reduction: i32,
    /// What its level adds to its maximum of each element.
    pub(crate) extra_ep: i32,
    pub(super) attributes: Attributes,
    pub(super) range_radius: Option<f32>,
    pub(super) block_volume: Option<i32>,
    pub(crate) immunities: Masks,
    /// Whether its apply way has RANGED. An undefined one is NONE.
    pub(crate) way: u8,
    pub(crate) tags: Arc<[String]>,
}

impl Stage {
    pub fn stage_id(&self) -> &str {
        &self.stage_id
    }

    pub fn load(
        data: &GameData,
        stage_id: &str,
        prefabs: &PrefabData,
    ) -> std::result::Result<Stage, LoadError> {
        Log::load(|log| {
            let (file, value, _) = data.read_level(log, stage_id)?;
            Self::parse(log, data, stage_id, prefabs, &file, &value)
        })
    }

    /// A list here lacks what could not be read. The load has failed then, so no battle runs it: it only
    /// lets the rest be judged.
    pub(super) fn parse(
        log: &Log,
        data: &GameData,
        stage_id: &str,
        prefabs: &PrefabData,
        file: &Path,
        value: &Value,
    ) -> Result<Self> {
        let mut level = Field::root(log, file, value).object()?;
        let options = level.get("options").and_then(options);
        let random_seed = level.get("randomSeed").and_then(|seed| {
            let value = seed.int()?;
            seed.check(value >= 0, Levels("require non-negative map seed"));
            Ok(value)
        });
        level_rules(&mut level);
        let map = level
            .get("mapData")
            .and_then(|f| tile_map(f, prefabs, &data.tile_kinds));
        let waves = level.get("waves").and_then(|f| waves(f, data, stage_id));
        let routes = level.get("routes").and_then(|f| f.items());
        let refs = level.get("enemyDbRefs");
        level.close();

        let mut spawns = BTreeMap::<&str, Vec<usize>>::new();
        let mut used = BTreeSet::new();
        for action in waves.iter().flatten().flatten().flat_map(|f| &f.actions) {
            if let ActionKind::Spawn {
                key, route_index, ..
            } = &action.kind
            {
                used.insert(*route_index);
                spawns.entry(key).or_default().push(*route_index);
            }
        }
        let mut tables = Tables::new();
        let mut starts = Vec::new();
        let routes: Result<Vec<_>> = routes.map(|routes| {
            let mut read = |(index, route)| {
                let used = used.contains(&index);
                let mut route = read_route(route, map.as_ref().ok(), used)?;
                starts.extend(route.as_ref().map(|r| r.start.col));
                let walked = route.take().filter(|r| used && matches!(r.mode, 0 | 1));
                let Some(mut route) = walked else {
                    return Ok(None);
                };
                route::build(map.as_ref().map_err(|&e| e)?, &mut route, &mut tables).map_err(
                    |path| log.refuse(file, path, Enemies("require a reachable route leg")),
                )?;
                Ok(Some(route))
            };
            routes.enumerate().map(&mut read).collect()
        });
        let listed = routes.as_ref().map_or(&[][..], |routes| routes);
        let missing = |&i: &usize| matches!(listed.get(i), None | Some(Ok(None)));
        if routes.is_ok() && used.iter().any(missing) {
            let path = "waves[].fragments[].actions[].routeIndex";
            let rule = "SPAWN requires an existing WALK or FLY route";
            log.refuse(file, path, Data(rule));
        }
        // The motion of each route that could be read.
        let motion = |index: usize| Some(listed.get(index)?.as_ref().ok()?.as_ref()?.mode);
        let multiplier = options.as_ref().map_or(1., |options| options.1);
        let enemies =
            refs.and_then(|refs| enemy_refs(&refs, data, prefabs, &spawns, multiplier, motion));
        Ok(Self {
            stage_id: stage_id.into(),
            max_life_point: options?.0,
            random_seed: random_seed?,
            enemies: enemies?,
            routes: routes?.into_iter().collect::<Result<_>>()?,
            starts,
            tables,
            map: map?,
            waves: waves?,
            slowing: data.slowing.clone(),
            breaks: data.breaks.clone(),
        })
    }
}

/// The enemies that a level spawns, each with what its prefab says.
fn enemy_refs<'a>(
    refs: &Field<'a>,
    data: &GameData,
    prefabs: &PrefabData,
    spawns: &BTreeMap<&str, Vec<usize>>,
    multiplier: f32,
    motion: impl Fn(usize) -> Option<i32>,
) -> Result<BTreeMap<String, (EnemyData, Prefab)>> {
    let log = refs.log;
    let mut listed = Vec::new();
    let mut resolved = BTreeSet::new();
    let mut read = |entry: Field<'a>| {
        let mut reference = entry.object()?;
        let id = reference.string("id");
        listed.push(id);
        let using = id.is_ok_and(|id| spawns.contains_key(id));
        reference.verify(
            "useDb",
            Field::bool,
            |use_db| !using || use_db,
            Enemies("SPAWN requires useDb true"),
        );
        let level = reference.get("level");
        if let Ok(level) = &level {
            let rule = Enemies("SPAWN requires database level 0");
            level.verify(Field::int, |n| !using || n == 0, rule);
        }
        let overrides = reference.get("overwrittenData");
        reference.close();
        let id = id?;
        // Even unused templates participate in the pairwise distinctness rule.
        let layers = data.enemy_layers(log, id, 0).and_then(|mut layers| {
            layers.overwrite(overrides?)?;
            Ok(layers)
        });
        let key = layers.as_ref().map(|layers| layers.prefab_key(id));
        let key = key.unwrap_or_else(|_| id.to_owned());
        if !resolved.insert(key.clone()) {
            let rule = Enemies("require distinct resolved prefab keys");
            log.refuse(refs.file, "enemyDbRefs[]", rule);
        }
        if data.enemy_scripts.contains(id) || data.enemy_scripts.contains(&key) {
            let file = data.root.join(SCRIPTS);
            let rule = Levels("require enemy id and prefab key without scripts");
            log.refuse(&file, "levelScriptDataEnemyDict", rule);
        }
        let Some(indices) = spawns.get(id) else {
            return Ok(None);
        };
        let enemy = layers.and_then(|layers| {
            let row = layers.database(0);
            let row = row.ok_or_else(|| match &level {
                Ok(level) => level.reject(Data("require database entry at level 0")),
                Err(reported) => *reported,
            })?;
            spawned(id, row, &layers, multiplier, indices, &motion)
        });
        let prefab = prefabs.enemy(log, &key);
        if prefabs.enemy_record(&key).is_some() {
            prefabs.check_combat(log, &key, 0)?;
        }
        Ok(Some((key, (enemy?, prefab?))))
    };
    let enemies: Vec<Result<_>> = refs.indexed()?.map(&mut read).collect();
    let listed: Result<Vec<_>> = listed.into_iter().collect();
    if listed.is_ok_and(|listed| spawns.keys().any(|key| !listed.contains(key))) {
        let path = "waves[].fragments[].actions[].key";
        let rule = Data("SPAWN requires a referenced enemy id");
        log.refuse(refs.file, path, rule);
    }
    let enemies: Result<Vec<_>> = enemies.into_iter().collect();
    Ok(enemies?.into_iter().flatten().collect())
}

/// An enemy that comes on the routes with these `indices`.
fn spawned(
    id: &str,
    row: &EnemyRow<'_>,
    layers: &EnemyLayers<'_>,
    multiplier: f32,
    indices: &[usize],
    motion: &impl Fn(usize) -> Option<i32>,
) -> Result<EnemyData> {
    let mut enemy = admit(id, row, layers)?;
    // Entity.moveSpeed 27B4430.
    let speed = Attribute::MoveSpeed.clamp(Fp::from_float(enemy.move_speed));
    enemy.move_speed = (speed * Fp::from_float(multiplier)).as_float();
    if enemy.move_speed * FIXED_DELTA_TIME_FP.as_float() > 0.05 {
        let rule = "require movement per tick of at most 0.05";
        row.reject("attributes.moveSpeed", Enemies(rule));
    }
    let mut motions = indices.iter().filter_map(|&index| motion(index));
    if motions.any(|motion| motion != enemy.motion) {
        let rule = "require motion matching every SPAWN route";
        row.reject("motion", Enemies(rule));
    }
    Ok(enemy)
}

fn options(f: Field<'_>) -> Result<(i32, f32)> {
    let mut o = f.object()?;
    let life = o.get("maxLifePoint").and_then(|life| {
        let points = life.int()?;
        life.check(points >= 1, Data("require at least one life point"));
        Ok(points)
    });
    let multiplier = o.get("moveMultiplier").and_then(|m| {
        let multiplier = m.float()?;
        m.check(multiplier == 0.5, Enemies("require moveMultiplier 0.5"));
        Ok(multiplier)
    });
    o.neutral(&["steeringEnabled"], Neutral::True, Enemies);
    if let Some(limit) = o.optional("maxPlayTime") {
        let rule = Levels("require a non-positive time limit");
        limit.verify(Field::float, |time| time <= 0., rule);
    }
    o.allow(&["configBlackBoard"], Neutral::Null, Levels);
    o.allow(
        &[
            "functionDisableMask",
            "enemyTauntLevelPow",
            "deployCostPostDelta",
            "deployCostPostDeltaMinCost",
        ],
        Neutral::Zero,
        Levels,
    );
    o.allow(
        &[
            "isTrainingLevel",
            "isHardTrainingLevel",
            "isPredefinedCardsSelectable",
            "displayRestTime",
            "reachableCheckIgnoreStartTile",
        ],
        Neutral::False,
        Levels,
    );
    // The settings of a run read the economy.
    o.leave(&[
        "characterLimit",
        "initialCost",
        "maxCost",
        "costIncreaseTime",
    ]);
    o.close();
    Ok((life?, multiplier?))
}

fn level_rules(level: &mut Object<'_>) {
    let runes = level
        .get("runes")
        .ok()
        .filter(|runes| !runes.value.is_null());
    let runes = runes
        .and_then(|runes| runes.items().ok())
        .into_iter()
        .flatten();
    for mut rune in runes.flat_map(Field::object) {
        // The body of a rune outside NORMAL is opaque.
        let rule = Levels("require NORMAL bit clear");
        rune.verify("difficultyMask", Field::int, |bits| bits & 1 == 0, rule);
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
        Levels,
    );
    level.allow(
        &["optionalRunes", "branches", "runtimeData"],
        Neutral::EmptyObject,
        Levels,
    );
    level.allow(&["operaConfig"], Neutral::Null, Levels);
    level.allow(&["mapId", "cameraPlugin"], Neutral::EmptyString, Levels);
    for key in ["predefines", "hardPredefines"] {
        let presets = level.optional(key).filter(|f| !f.value.is_null());
        let Some(Ok(mut lists)) = presets.map(Field::object) else {
            continue;
        };
        for name in [
            "characterInsts",
            "tokenInsts",
            "characterCards",
            "tokenCards",
        ] {
            let list = lists.get(name).and_then(|list| Ok((list.items()?, list)));
            let Ok((units, list)) = list else { continue };
            for unit in units {
                let unit = unit
                    .object()
                    .and_then(|mut unit| unit.get("inst")?.object());
                let Ok(key) = unit.and_then(|mut unit| unit.string("characterKey")) else {
                    continue;
                };
                let rule = "require an empty preset list; no preset unit is supported";
                let field = format!("{} {key}", list.path);
                list.log.refuse(list.file, field, Levels(rule));
            }
        }
        lists.close();
    }
    // The stage row identifies the level.
    level.ignore(Unused::Battle, &["levelId", "bgmEvent", "environmentSe"]);
}

fn read_tile(t: Field<'_>, prefabs: &PrefabData, kinds: &BTreeMap<String, i32>) -> Result<Tile> {
    let mut tile = t.object()?;
    let key = tile.string("tileKey");
    if let Ok(name) = key {
        let missing = Err(vec![(String::new(), Some(Data("require a tile prefab")))]);
        if let Err(broken) = prefabs.tile(name).unwrap_or(&missing) {
            tile.broken(&format!("tileKey {name}"), broken);
        }
    }
    tile.neutral(&["blackboard", "effects"], Neutral::Null, Levels);
    tile.allow(&["playerSideMask"], Neutral::Zero, Levels);
    let passable = tile.get("passableMask").and_then(|f| {
        let mask = f.int()?;
        f.require(
            (0..=3).contains(&mask),
            Data("require passable mask 0 through 3"),
        )?;
        Ok(mask as u8)
    });
    let highland = tile.get("heightType").and_then(|f| {
        let height = f.int()?;
        f.require(
            (0..=1).contains(&height),
            Data("require ground (0) or highland (1)"),
        )?;
        Ok(height == 1)
    });
    let conditions = tile.optional("advancedBuildableMask");
    let conditions = conditions.map_or(Ok(0), |f| f.int());
    let buildable = tile.optional("buildableType");
    let buildable = buildable.map_or(Ok(0), |f| f.int());
    tile.close();
    Ok(Tile {
        passable: passable?,
        highland: highland?,
        conditions: conditions?,
        buildable: buildable?,
        kinds: kinds.get(key?).copied().unwrap_or(Tile::DEFAULT),
        key: key?.into(),
    })
}

fn tile_map(
    field: Field<'_>,
    prefabs: &PrefabData,
    kinds: &BTreeMap<String, i32>,
) -> Result<TileMap> {
    let mut o = field.object()?;
    let tiles = o.get("tiles").and_then(|tiles| {
        let tiles = tiles.items()?;
        Ok(tiles
            .map(|t| read_tile(t, prefabs, kinds))
            .collect::<Vec<_>>())
    });
    let grid = o.get("map").and_then(|grid| {
        let rows = every(
            grid.nonempty()?
                .map(|row| Ok(row.nonempty()?.collect::<Vec<_>>())),
        )?;
        let width = rows[0].len();
        grid.require(
            rows.iter().all(|row| row.len() == width),
            Data("require a rectangular tile map"),
        )?;
        Ok((width, rows))
    });
    for (name, expected) in [
        ("width", grid.as_ref().map(|(width, _)| *width)),
        ("height", grid.as_ref().map(|(_, rows)| rows.len())),
    ] {
        if let (Some(f), Ok(expected)) = (o.optional(name), expected) {
            let rule = Data("require matching map dimension");
            f.verify(Field::int, |size| size as usize == expected, rule);
        }
    }
    o.allow(
        &["blockEdges", "tags", "effects", "layerRects"],
        Neutral::EmptyArray,
        Levels,
    );
    o.close();
    let ((width, rows), tiles) = (grid?, tiles?);
    let height = rows.len();
    let cells = every(rows.into_iter().flatten().map(|cell| {
        let tile = tiles.get(cell.int()? as usize);
        tile.ok_or_else(|| cell.reject(Data("require an index into tiles")))?
            .clone()
    }));
    Ok(TileMap::new(width, height, cells?))
}

/// Those that can be read, with those of their fragments and actions that can.
fn waves(f: Field<'_>, data: &GameData, stage_id: &str) -> Result<Vec<Vec<Fragment>>> {
    let rows = f.nonempty()?;
    let count = rows.len();
    let wave = |(i, wave): (usize, Field<'_>)| {
        let mut wave = wave.object()?;
        wave.neutral(&["preDelay", "postDelay"], Neutral::Zero, Waves);
        wave.verify(
            "maxTimeWaitingForNextWave",
            Field::float,
            |time| i + 1 == count || time < -1e-5,
            Waves("non-final waves require an untimed release (< -1e-5)"),
        );
        wave.allow(&["advancedWaveTag"], Neutral::Null, Waves);
        wave.ignore(Unused::Battle, &["name"]); // Editor label.
        let rows = wave.get("fragments").and_then(|f| f.nonempty());
        wave.close();
        let fragments = rows?.map(|row| fragment(row, data, stage_id));
        Ok(fragments
            .collect::<Vec<_>>()
            .into_iter()
            .flatten()
            .collect())
    };
    let waves: Vec<Result<_>> = rows.enumerate().map(wave).collect();
    Ok(waves.into_iter().flatten().collect())
}

fn fragment(row: Field<'_>, data: &GameData, stage_id: &str) -> Result<Fragment> {
    let mut row = row.object()?;
    let pre_delay = row.get("preDelay").and_then(|delay| {
        let time = delay.float()?;
        delay.check(time >= 0., Waves("require non-negative fragment delay"));
        Ok(time)
    });
    row.ignore(Unused::Battle, &["name"]); // Editor label.
    let actions = row.get("actions").and_then(|f| f.nonempty());
    row.close();
    let actions = actions?.map(|field| action(field, data, stage_id, pre_delay));
    let actions: Vec<_> = actions.collect();
    Ok(Fragment {
        // Nothing runs what follows a delay that cannot be read.
        pre_delay: pre_delay.unwrap_or(0.),
        actions: actions.into_iter().flatten().collect(),
    })
}

fn spawn(
    o: &mut Object<'_>,
    delay: Result<(Field<'_>, f32)>,
    fragment_delay: Result<f32>,
) -> Result<ActionKind> {
    o.allow(&["autoDisplayEnemyInfo"], Neutral::False, Waves);
    let route_index = o.get("routeIndex").and_then(|route| {
        let index = usize::try_from(route.int()?);
        index.map_err(|_| route.reject(Data("require non-negative route index")))
    });
    let key = o.string("key");
    let count = o.get("count").and_then(|count| {
        let n = count.int()?;
        count.check(n >= 1, Waves("require at least one spawn"));
        Ok(n)
    });
    let interval = o.get("interval").and_then(|interval| {
        let time = interval.float()?;
        interval.check(time >= 0., Waves("require non-negative spawn interval"));
        Ok(time)
    });
    let auto_preview_route = o.bool("autoPreviewRoute");
    if let (Ok(true), Ok((delay, time)), Ok(before)) = (auto_preview_route, delay, fragment_delay) {
        let rule = "preview requires at least three seconds of combined delay";
        delay.check((time + before) - 3. >= 0., Waves(rule));
    }
    Ok(ActionKind::Spawn {
        key: key?.into(),
        route_index: route_index?,
        count: count?,
        interval: interval?,
        auto_preview_route: auto_preview_route?,
    })
}

fn action(
    f: Field<'_>,
    data: &GameData,
    stage_id: &str,
    fragment_delay: Result<f32>,
) -> Result<Action> {
    let mut o = f.object()?;
    let delay = o.get("preDelay").and_then(|delay| {
        let time = delay.float()?;
        delay.require(time >= 0., Waves("require non-negative action delay"))?;
        Ok((delay, time))
    });
    let pre_delay = delay.as_ref().map(|(_, time)| *time).map_err(|&e| e);
    let ty = o.get("actionType").and_then(|ty| Ok((ty.int()?, ty)));
    let kind = ty.and_then(|(number, ty)| match number {
        0 => spawn(&mut o, delay, fragment_delay),
        2 => {
            let key = o.get("key");
            key.and_then(|key| data.story(key, stage_id))?;
            Ok(ActionKind::Story)
        }
        5 => {
            o.ignore(Unused::Battle, &["key"]);
            Ok(ActionKind::DisplayEnemyInfo)
        }
        _ => {
            o.leave(&["key"]);
            let rule = "require SPAWN (0), STORY (2) or DISPLAY_ENEMY_INFO (5)";
            Err(ty.reject(Waves(rule)))
        }
    });
    if !matches!(kind, Ok(ActionKind::Spawn { .. })) {
        // These fields only affect generated SPAWN items.
        o.ignore(
            Unused::Native,
            &[
                "count",
                "interval",
                "routeIndex",
                "autoPreviewRoute",
                "autoDisplayEnemyInfo",
            ],
        );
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
        Waves,
    );
    o.allow(
        &["randomType", "refreshType", "weight"],
        Neutral::Zero,
        Waves,
    );
    o.allow(&["managedByScheduler"], Neutral::True, Waves);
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
        Waves,
    );
    o.ignore(Unused::Native, &["isValid"]); // Recomputed on the client.
    o.close();
    Ok(Action {
        pre_delay: pre_delay?,
        kind: kind?,
    })
}

impl GameData {
    /// The conditions with which a story plays once at its action and changes nothing.
    fn story(&self, key: Field<'_>, stage_id: &str) -> Result<()> {
        let name = key.string()?;
        let value = self.stories.get(name).ok_or_else(|| {
            let rule = "require an existing story row; missing rows play unconditionally";
            key.reject(Levels(rule))
        })?;
        let file = self.root.join(STORIES);
        let mut row = Field {
            path: format!("[{name}]"),
            ..Field::root(key.log, &file, value)
        }
        .object()?;
        for (name, expected, rule) in [
            ("disabled", false, "require enabled story"),
            ("repeatable", true, "require repeatable story"),
        ] {
            row.verify(name, Field::bool, |value| value == expected, Levels(rule));
        }
        let condition = row.get("condition").and_then(Field::object);
        // The trigger is bypassed; a cleared stage fails this condition before playback.
        row.ignore(
            Unused::Battle,
            &[
                "id",
                "needCommit",
                "videoResource",
                "trigger",
                "setProgress",
                "setFlags",
                "completedRewards",
            ],
        );
        row.close();
        let mut condition = condition?;
        let number = |o: &mut Object<'_>, name, expected, rule| {
            o.verify(name, Field::int, |value| value == expected, Levels(rule));
        };
        for (name, value, rule) in [
            ("minProgress", 0, "require minimum progress 0"),
            ("maxProgress", -1, "require maximum progress -1"),
            ("minPlayerLevel", 1, "require minimum player level 1"),
        ] {
            number(&mut condition, name, value, rule);
        }
        for name in ["requiredFlags", "excludedFlags"] {
            condition.verify(
                name,
                Field::array,
                |flags| flags.is_empty(),
                Levels("require an empty flag list"),
            );
        }
        let stages = condition.get("requiredStages");
        condition.close();
        let stages = stages?;
        let mut items = stages.items()?;
        let rule = "require exactly this stage with state range 0..1";
        stages.require(items.len() == 1, Levels(rule))?;
        let mut stage = items.next().expect("one stage").object()?;
        stage.verify(
            "stageId",
            Field::string,
            |name| name == stage_id,
            Levels("require the current stage id"),
        );
        number(&mut stage, "minState", 0, "require minState 0");
        number(&mut stage, "maxState", 1, "require maxState 1");
        stage.close();
        Ok(())
    }
}

fn grid(f: Field<'_>) -> Result<GridPosition> {
    let mut o = f.object()?;
    let (row, col) = (o.int("row"), o.int("col"));
    o.close();
    Ok(GridPosition {
        row: row?,
        col: col?,
    })
}

fn vector(f: Field<'_>) -> Result<(f32, f32)> {
    let mut o = f.object()?;
    let (x, y) = (o.float("x"), o.float("y"));
    o.close();
    Ok((x?, y?))
}

/// What only a `used` route is asked for does not keep another one from loading. Without a `map` its
/// positions are not checked.
fn read_route(f: Field<'_>, map: Option<&TileMap>, used: bool) -> Result<Option<Route>> {
    if f.value.is_null() {
        return Ok(None);
    }
    let mut o = f.object()?;
    let mode = o.int("motionMode");
    let walks = used && matches!(mode, Ok(0 | 1));
    o.verify(
        "allowDiagonalMove",
        Field::bool,
        |allow| !used || allow,
        Enemies("require diagonal movement"),
    );
    for name in [
        "visitEveryTileCenter",
        "visitEveryNodeCenter",
        "visitEveryCheckPoint",
    ] {
        if let Some(flag) = o.optional(name) {
            let rule = Enemies("require false or absent");
            flag.verify(Field::bool, |enabled| !used || !enabled, rule);
        }
    }
    let moved = |offset| used && offset != (0., 0.);
    if o.get("spawnOffset").and_then(vector).is_ok_and(moved) {
        o.reject("spawnOffset", Enemies("require zero spawn offset"));
    }
    let position = |o: &mut Object<'_>, name| {
        let position = o.get(name).and_then(grid)?;
        if walks && map.is_some_and(|map| !map.contains(position)) {
            let rule = "require a position inside the map";
            return Err(o.reject(name, Data(rule)));
        }
        Ok(position)
    };
    let start = position(&mut o, "startPosition");
    let end = position(&mut o, "endPosition");
    let range = o.get("spawnRandomRange").and_then(vector);
    if let Some((x, y)) = range.ok().filter(|_| used) {
        let name = "spawnRandomRange";
        if x < 0. || y < 0. {
            o.reject(name, Enemies("require non-negative x and y"));
        }
        if x > 0.5 || y > 0.5 {
            o.reject(name, Enemies("require x and y at most 0.5"));
        }
    }
    let checkpoints = o.get("checkpoints");
    o.close();
    let checkpoints = checkpoints.and_then(|cps| {
        if cps.value.is_null() {
            return Ok(Vec::new());
        }
        every(
            cps.items()?
                .enumerate()
                .map(|(index, cp)| checkpoint(index, cp, map, used)),
        )
    });
    let route = Route {
        mode: mode?,
        start: start?,
        end: end?,
        spawn_random_range: range?,
        checkpoints: checkpoints?.into_iter().flatten().collect(),
    };
    // A placeholder becomes null as the client reads the level (5C7F748, called at 67EF688).
    Ok((route.mode != 2).then_some(route))
}

/// `None` on a route that nobody takes.
fn checkpoint(
    index: usize,
    item: Field<'_>,
    map: Option<&TileMap>,
    used: bool,
) -> Result<Option<Checkpoint>> {
    let mut cp = item.object()?;
    let ty = cp.get("type").and_then(|ty| Ok((ty.int()?, ty)));
    let position = cp.get("position").and_then(grid);
    let time = cp.float("time");
    let moved = |offset| used && offset != (0., 0.);
    if cp.get("reachOffset").and_then(vector).is_ok_and(moved) {
        cp.reject("reachOffset", Enemies("require zero reach offset"));
    }
    cp.verify(
        "reachDistance",
        Field::float,
        |reach| !used || reach == 0.,
        Enemies("require zero reach distance"),
    );
    cp.verify(
        "randomizeReachOffset",
        Field::bool,
        |randomize| !used || !randomize,
        Enemies("require false"),
    );
    let point = ty.and_then(|(kind, ty)| match kind {
        _ if !used => position.and(time).map(|_| None),
        0 => {
            time?;
            let target = position?;
            if map.is_some_and(|map| !map.contains(target)) {
                return Err(cp.reject("position", Data("require MOVE position inside map")));
            }
            let remaining = 0;
            Ok(Some(Checkpoint::Move { target, remaining }))
        }
        1 => {
            position?;
            let rule = "WAIT cannot be the first checkpoint";
            ty.check(index != 0, Enemies(rule));
            let time = Fp::from_float(time?);
            if time <= Fp::from(0) {
                cp.reject("time", Enemies("require positive WAIT time"));
            }
            Ok(Some(Checkpoint::WaitForSeconds { time }))
        }
        _ => {
            let rule = "require MOVE (0) or WAIT_FOR_SECONDS (1)";
            Err(ty.reject(Enemies(rule)))
        }
    });
    cp.close();
    point
}

/// Consts.ENEMY_EXTRA_EP (26860A8), by EnemyLevelType.
pub(crate) fn extra_ep(level: i32) -> Option<i32> {
    [0, 0, 1000].get(usize::try_from(level).ok()?).copied()
}

/// A spawned enemy is its database entry `row`; the stage may only change what a run reads into
/// the panel, the block volume, the search radius and the immunity to stuns.
fn admit(id: &str, row: &EnemyRow<'_>, layers: &EnemyLayers<'_>) -> Result<EnemyData> {
    for layer in layers.0.iter().rev() {
        for f in [&layer.skills, &layer.talent, &layer.sp_data] {
            Neutral::Null.check(f, Enemies);
        }
        if layer.layer != EnemyLayer::Stage {
            continue;
        }
        for (name, defined) in [
            ("prefabKey", layer.prefab_key.is_some()),
            ("motion", layer.motion.is_some()),
            ("lifePointReduce", layer.life_reduction.is_some()),
            ("notCountInTotal", layer.not_count_in_total.is_some()),
            (
                "attributes.moveSpeed",
                layer.attributes[Attribute::MoveSpeed as usize].is_some(),
            ),
        ] {
            if defined {
                layer.reject(name, Enemies("require undefined override"));
            }
        }
    }
    let life_reduction = row.life_reduction.filter(|&n| n >= 0).ok_or_else(|| {
        let rule = "require defined non-negative integer life reduction";
        row.reject("lifePointReduce", Data(rule))
    });
    // An undefined one is NORMAL.
    let extra_ep = extra_ep(layers.last(|layer| layer.level_type).unwrap_or(0));
    let extra_ep =
        extra_ep.ok_or_else(|| row.reject("levelType", Data("require NORMAL, ELITE or BOSS")));
    if row.not_count_in_total == Some(true) {
        row.reject("notCountInTotal", Waves("require false or undefined"));
    }
    let motion = row
        .motion
        .ok_or_else(|| row.reject("motion", Data("require defined motion")));
    let move_speed = row.attributes[Attribute::MoveSpeed as usize].filter(|&v| v > 0.);
    let move_speed = move_speed.ok_or_else(|| {
        let rule = "require defined positive speed";
        row.reject("attributes.moveSpeed", Data(rule))
    });
    for rate in HIT_RATES {
        let slot = rate as usize;
        let mut defined = layers
            .0
            .iter()
            .rev()
            .filter(|layer| layer.attributes[slot].is_some());
        let last = defined
            .next()
            .filter(|layer| layer.attributes[slot] != Some(1.));
        if let Some(layer) = last {
            let name = format!("attributes.{}", rate.row().field);
            layer.reject(&name, Abilities(HIT_RATE_RULE));
        }
    }
    if row.prefab_key != Some(id) {
        let rule = "require defined prefab key equal to enemy id";
        row.reject("prefabKey", Enemies(rule));
    }
    Ok(EnemyData {
        motion: motion?,
        move_speed: move_speed?,
        life_reduction: life_reduction?,
        extra_ep: extra_ep?,
        attributes: layers.attributes(),
        range_radius: layers.last(|layer| layer.range_radius),
        block_volume: layers.last(|layer| layer.block_volume),
        immunities: layers.immunities(),
        way: layers.last(|layer| layer.way).unwrap_or(0),
        tags: layers.last(|layer| layer.tags.clone()).unwrap_or_default(),
    })
}
