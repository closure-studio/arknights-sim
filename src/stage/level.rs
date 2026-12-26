use super::enemy::EnemyEntries;
use super::map::{MotionMode, Tile, TileMap};
use super::parameters::MemberTables;
use super::route::{CheckpointData, RouteData, Routes};
use super::{GridPosition, LoadError, PrefabData};
use crate::engine::{Blackboard, Fp, PlayerSide};
use crate::entity::{ELEMENT_NAMES, Element, ElementBreak};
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
pub(super) const SCRIPTS: &str = "battle/level_script_table.json";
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
    limited_palsy: i32,
    /// The kinds of the tiles by their keys (`tileTypeDict`).
    tile_kinds: BTreeMap<String, i32>,
    level_scripts: BTreeSet<String>,
    pub(super) enemy_scripts: BTreeSet<String>,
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
    limited_palsy: i32,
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
        let limited = config.int("palsyLimitedStackCnt");
        config.ignore(Unused::P6, &["prdBaseProbs"]); // Of DicePRD (3285E08).
        config.close();
        doze?;
        Ok((slowing?.string()?.to_owned(), limited?))
    });
    let kinds = table.get("tileTypeDict").and_then(tile_kinds);
    let shown = &["effectBlacklist", "particleEffectManagerConfigs"];
    table.ignore(Unused::Battle, shown);
    table.close();
    let pairs = pairs?.iter().map(|key| key.to_lowercase()).collect();
    let (slowing, limited_palsy) = slowing?;
    Ok(Misc {
        pairs,
        slowing,
        limited_palsy,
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
        let (scenes, slowing, limited_palsy) = (misc.pairs, misc.slowing, misc.limited_palsy);
        Ok(Self {
            root: root.into(),
            stages: table.stages,
            four_star: table.four_star,
            custom: table.custom,
            conditions: table.conditions,
            scenes,
            slowing,
            limited_palsy,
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
    pub(crate) routes: Routes,
    pub(crate) enemies: EnemyEntries,
    /// BattleOptions.MOVE_MULTIPLIER and STEERING_ENABLED (2685334).
    pub(crate) move_multiplier: Fp,
    pub(crate) steering: bool,
    /// BattleOptions.REACHABLE_CHECK_IGNORE_START_TILE.
    pub(crate) ignore_start: bool,
    /// `slowDownTemplateKey`: the buff with this template lasts as long as it says on a unit that is slowed
    /// down.
    pub(crate) slowing: String,
    /// How many stacks of the palsy a unit takes, and how many under a limit (PalsyController.Reset 2BCF6F0).
    pub(crate) palsy: (i32, i32),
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
        let own = level.optional("enemies");
        level.close();

        let mut spawns = BTreeSet::<&str>::new();
        let mut used = BTreeSet::new();
        for action in waves.iter().flatten().flatten().flat_map(|f| &f.actions) {
            if let ActionKind::Spawn {
                key, route_index, ..
            } = &action.kind
            {
                used.insert(*route_index);
                spawns.insert(key);
            }
        }
        let routes: Result<Vec<_>> = routes.map(|routes| {
            let read = |(index, route)| read_route(route, map.as_ref().ok(), used.contains(&index));
            routes.enumerate().map(read).collect()
        });
        let listed = routes.as_ref().map_or(&[][..], |routes| routes);
        let missing = |&i: &usize| matches!(listed.get(i), None | Some(Ok(None)));
        if routes.is_ok() && used.iter().any(missing) {
            let path = "waves[].fragments[].actions[].routeIndex";
            let rule = "SPAWN requires an existing WALK or FLY route";
            log.refuse(file, path, Data(rule));
        }
        let known = |key: &str| spawns.contains(key);
        let enemies = refs.and_then(|refs| {
            let enemies = data.enemy_entries(prefabs, &refs, own, known)?;
            for key in &spawns {
                if enemies.position(key).is_none() {
                    let path = "waves[].fragments[].actions[].key";
                    let rule = Data("SPAWN requires a referenced enemy id");
                    log.refuse(file, path, rule);
                }
            }
            Ok(enemies)
        });
        // PalsyController.Reset 2BCF7F0.
        let palsy = data.buffs.raw(log, "palsy[stack]").map(|entry| {
            let most = entry.and_then(|entry| entry["maxStackCnt"].as_i64());
            most.map_or(0, |most| most as i32)
        });
        let options = options?;
        let map = map?;
        let mut own = Routes::default();
        for route in routes? {
            let route = route?.map(|data| own.generate(&map, data));
            own.level.push(route);
        }
        Ok(Self {
            stage_id: stage_id.into(),
            max_life_point: options.life,
            move_multiplier: options.multiplier,
            steering: options.steering,
            ignore_start: options.ignore_start,
            random_seed: random_seed?,
            enemies: enemies?,
            routes: own,
            map,
            waves: waves?,
            slowing: data.slowing.clone(),
            palsy: (palsy?, data.limited_palsy),
            breaks: data.breaks.clone(),
        })
    }
}

struct Options {
    life: i32,
    multiplier: Fp,
    steering: bool,
    ignore_start: bool,
}

fn options(f: Field<'_>) -> Result<Options> {
    let mut o = f.object()?;
    let life = o.get("maxLifePoint").and_then(|life| {
        let points = life.int()?;
        life.check(points >= 1, Data("require at least one life point"));
        Ok(points)
    });
    let multiplier = o.float("moveMultiplier").map(Fp::from_float);
    let steering = o.bool("steeringEnabled");
    let ignore_start = o.optional("reachableCheckIgnoreStartTile");
    let ignore_start = ignore_start.map_or(Ok(false), |f| f.bool());
    if let Some(limit) = o.optional("maxPlayTime") {
        let rule = Levels("require a non-positive time limit");
        limit.verify(Field::float, |time| time <= 0., rule);
    }
    o.allow(&["configBlackBoard"], Neutral::Null, Levels);
    o.allow(
        &["functionDisableMask", "enemyTauntLevelPow"],
        Neutral::Zero,
        Levels,
    );
    o.allow(
        &[
            "isTrainingLevel",
            "isHardTrainingLevel",
            "isPredefinedCardsSelectable",
            "displayRestTime",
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
        "deployCostPostDelta",
        "deployCostPostDeltaMinCost",
    ]);
    o.close();
    Ok(Options {
        life: life?,
        multiplier: multiplier?,
        steering: steering?,
        ignore_start: ignore_start?,
    })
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
    let class = key.and_then(|name| {
        let missing = [(String::new(), Some(Data("require a tile prefab")))];
        let class = prefabs.tile(name).map_or(Err(&missing[..]), |class| {
            class.as_ref().map_err(Vec::as_slice)
        });
        class.map_err(|broken| tile.broken(&format!("tileKey {name}"), broken))
    });
    tile.neutral(&["effects"], Neutral::Null, Levels);
    let board = tile.optional("blackboard").filter(|f| !f.value.is_null());
    let blockable = board.map_or(Ok(None), |field| {
        let board = Blackboard::read(&field)?;
        // Each other one needs whoever reads it.
        for (key, _) in board.entries() {
            let rule = Levels("no reader of this parameter of a tile");
            field.check(key == "tile_blockable", rule);
        }
        Ok(board.truth("tile_blockable"))
    });
    let players = tile.optional("playerSideMask").map_or(Ok(0), |field| {
        let mask = field.int()?;
        field.require(
            (0..=255).contains(&mask),
            Data("require player side mask 0 through 255"),
        )?;
        Ok(mask)
    });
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
    let class = Arc::clone(class?);
    Ok(Tile {
        // No option says that it is an obstacle, which only a token brings (`overrideObstacleLikeMoveCost`).
        cost: class.move_cost(false),
        class,
        passable: passable?,
        goes: [15; 2],
        layer: PlayerSide::Default,
        overlap_height: None,
        highland: highland?,
        blockable: blockable?,
        wall: highland?,
        conditions: conditions?,
        players: players?,
        // Tile.ctor 2988BA0–BB4 initializes +E0 after the store with writeback.
        overlap: true,
        manual_overlap: false,
        buildable: buildable?,
        // 2C07DB4 starts with the default kind and adds those that the table has.
        kinds: Tile::DEFAULT | kinds.get(key?).copied().unwrap_or(0),
        // pathCostCategory 29959D8 of the classes that are read.
        trench: false,
        starts: matches!(key?, "tile_start" | "tile_flystart"),
        height: 0.,
        rise: 0.,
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
        &["tags", "effects", "layerRects"],
        Neutral::EmptyArray,
        Levels,
    );
    let edges = o.optional("blockEdges").filter(|f| !f.value.is_null());
    let edges = edges.map_or(Ok(Vec::new()), |edges| {
        every(edges.items()?.map(block_edge))
    });
    o.close();
    let ((width, rows), tiles, edges) = (grid?, tiles?, edges?);
    let height = rows.len();
    let cells = every(rows.into_iter().flatten().map(|cell| {
        let tile = tiles.get(cell.int()? as usize);
        tile.ok_or_else(|| cell.reject(Data("require an index into tiles")))?
            .clone()
    }));
    let mut map = TileMap::new(width, height, cells?);
    for (at, to, modes) in edges {
        map.close_edge(at, to, modes);
    }
    Ok(map)
}

/// MapData.Edge: where, in which direction and for whom (blockMask).
fn block_edge(f: Field<'_>) -> Result<(GridPosition, usize, u8)> {
    let mut edge = f.object()?;
    let at = edge.get("pos").and_then(grid);
    let mut within = |name, most: i32, rule| {
        edge.get(name).and_then(|f| {
            let value = f.int()?;
            f.require((0..=most).contains(&value), Data(rule))?;
            Ok(value)
        })
    };
    let to = within("direction", 3, "require one of four directions");
    let modes = within("blockMask", 3, "require motion mask 0 through 3");
    edge.close();
    Ok((at?, to? as usize, modes? as u8))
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
fn read_route(f: Field<'_>, map: Option<&TileMap>, used: bool) -> Result<Option<RouteData>> {
    if f.value.is_null() {
        return Ok(None);
    }
    let mut o = f.object()?;
    let mode = o.get("motionMode").and_then(|mode| match mode.int()? {
        0 => Ok(Some(MotionMode::Walk)),
        1 => Ok(Some(MotionMode::Fly)),
        // A placeholder becomes null as the client reads the level (5C7F748, called at 67EF688).
        2 => Ok(None),
        _ => Err(mode.shape("WALK (0), FLY (1) or E_NUM (2)")),
    });
    let map = map.filter(|_| matches!(mode, Ok(Some(_))));
    let diagonal = o.bool("allowDiagonalMove");
    let mut flag = |name| o.optional(name).map_or(Ok(false), |flag| flag.bool());
    let every_tile_center = flag("visitEveryTileCenter");
    let every_node_center = flag("visitEveryNodeCenter");
    let every_checkpoint = flag("visitEveryCheckPoint");
    let spawn_offset = o.get("spawnOffset").and_then(vector);
    let spawn_random_range = o.get("spawnRandomRange").and_then(vector);
    let start = position(&mut o, "startPosition", map);
    let end = position(&mut o, "endPosition", map);
    let checkpoints = o.get("checkpoints");
    o.close();
    let checkpoints = checkpoints.and_then(|cps| {
        if cps.value.is_null() {
            return Ok(Vec::new());
        }
        every(cps.items()?.map(|cp| checkpoint(cp, map, used)))
    });
    let Some(mode) = mode? else {
        return Ok(None);
    };
    Ok(Some(RouteData {
        mode,
        start: start?,
        end: end?,
        spawn_offset: spawn_offset?,
        spawn_random_range: spawn_random_range?,
        diagonal: diagonal?,
        every_tile_center: every_tile_center?,
        every_node_center: every_node_center?,
        every_checkpoint: every_checkpoint?,
        checkpoints: checkpoints?,
    }))
}

fn position(o: &mut Object<'_>, name: &str, map: Option<&TileMap>) -> Result<GridPosition> {
    let position = o.get(name).and_then(grid)?;
    if map.is_some_and(|map| !map.contains(position)) {
        return Err(o.reject(name, Data("require a position inside the map")));
    }
    Ok(position)
}

fn checkpoint(item: Field<'_>, map: Option<&TileMap>, used: bool) -> Result<CheckpointData> {
    let mut cp = item.object()?;
    let kind = cp.get("type").and_then(|ty| {
        let kind = ty.int()?;
        let rule = "require a checkpoint that reads no wave and no mode";
        let known = !used || crate::parts::checkpoint::class(kind).is_some();
        ty.require(known, Enemies(rule))?;
        Ok(kind)
    });
    // Nothing reads the place of a point that has none.
    let placed = kind.is_ok_and(|kind| matches!(kind, 0 | 6 | 8 | 10));
    let position = position(&mut cp, "position", map.filter(|_| placed));
    let time = cp.float("time");
    let reach_offset = cp.get("reachOffset").and_then(vector);
    let random_offset = cp.bool("randomizeReachOffset");
    let reach_distance = cp.float("reachDistance");
    cp.close();
    Ok(CheckpointData {
        kind: kind?,
        time: time?,
        position: position?,
        reach_offset: reach_offset?,
        random_offset: random_offset?,
        reach_distance: reach_distance?,
    })
}

/// 2C07F10: DEFAULT is a bit of every tile, also of one that `tileTypeDict` names.
#[test]
fn every_tile_is_of_the_default_kind_too() {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let log = Log::default();
    let (file, mut level, _) = data.read_level(&log, "main_00-01").unwrap();
    let own = &mut level["mapData"];
    let cells = [0, 1, 2].map(|i| own["map"][0][i].as_u64().unwrap() as usize);
    let first = own["tiles"].as_array().unwrap().len();
    for (i, key) in ["tile_hole", "tile_start", "tile_road"].iter().enumerate() {
        let mut tile = own["tiles"][cells[i]].clone();
        tile["tileKey"] = (*key).into();
        own["tiles"].as_array_mut().unwrap().push(tile);
        own["map"][0][i] = (first + i).into();
    }
    let map = tile_map(Field::root(&log, &file, own), &prefabs, &data.tile_kinds).unwrap();
    // The first row of the file is the highest.
    let row = map.height as i32 - 1;
    let kinds = [0, 1, 2].map(|col| map.tile(GridPosition { row, col }).kinds);
    assert_eq!(kinds, [3, 9, 1]);
}

/// What a level asks of a route is what its enemies walk by.
#[test]
fn a_route_is_what_its_level_says() {
    let data = GameData::open(Path::new("data")).unwrap();
    let log = Log::default();
    let (file, level, _) = data.read_level(&log, "main_00-01").unwrap();
    let mut own = level["routes"][2].clone();
    let point = |edit: Value| {
        let mut point = own["checkpoints"][0].clone();
        let own = point.as_object_mut().unwrap();
        own.extend(edit.as_object().unwrap().clone());
        point
    };
    let vector = |x: f32, y: f32| serde_json::json!({"x": x, "y": y});
    let points = serde_json::json!([
        point(serde_json::json!({"type": 1, "time": 0})),
        point(serde_json::json!({"type": 2, "time": 1.5})),
        point(
            serde_json::json!({"position": {"row": 3, "col": 2}, "reachOffset": vector(1., 0.25),
            "reachDistance": 1, "randomizeReachOffset": true})
        ),
    ]);
    own["checkpoints"] = points;
    own["allowDiagonalMove"] = false.into();
    own["visitEveryTileCenter"] = true.into();
    own["spawnOffset"] = vector(0., 1.);
    own["spawnRandomRange"] = vector(-1., 0.5);
    let route = read_route(Field::root(&log, &file, &own), None, true)
        .unwrap()
        .unwrap();
    assert_eq!((route.diagonal, route.every_tile_center), (false, true));
    assert_eq!(
        (route.spawn_offset, route.spawn_random_range),
        ((0., 1.), (-1., 0.5))
    );
    let [first, second, third] = &route.checkpoints[..] else {
        panic!("three points");
    };
    assert_eq!((first.kind, first.time), (1, 0.));
    assert_eq!((second.kind, second.time), (2, 1.5));
    assert_eq!(
        (third.kind, third.position),
        (0, GridPosition { row: 3, col: 2 })
    );
    let reach = (
        third.random_offset,
        third.reach_offset,
        third.reach_distance,
    );
    assert_eq!(reach, (true, (1., 0.25), 1.));
}
