use super::enemy::EnemyEntries;
use super::map::{MotionMode, Tile, TileMap};
use super::parameters::MemberTables;
use super::route::{CheckpointData, RouteData, Routes};
use super::schedule::{Branches, Wave, branches, waves};
use super::{GridPosition, LoadError, PrefabData};
use crate::engine::{Blackboard, Fp, PlayerSide};
use crate::entity::{ELEMENT_NAMES, Element, ElementBreak};
use crate::parts::buff::{BuffTable, in_range};
use crate::read::Rule::{self, Abilities, Data, Enemies, Levels, Scope};
use crate::read::{
    Dict, Failure, Fault, Field, Fields, Log, Object, Result, Rows, Table, Unused, Whole, every,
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
use super::{BattleInput, Input, StoryState, effects, rune::Rules, script, story};
const BREAKS: &str = "battle/ep_breakbuff_table.json";

#[derive(Clone, Copy)]
enum Neutral {
    Array,
    Object,
    String,
}

impl Neutral {
    /// `subject` names what lacks the part that would execute another value.
    fn check(self, field: &Field<'_>, subject: fn(&'static str) -> Rule) {
        let value = field.value;
        let (neutral, rule) = match self {
            Self::Array => (
                value.is_null() || value.as_array().is_some_and(Vec::is_empty),
                "require null or empty array",
            ),
            Self::Object => (
                value.is_null() || value.as_object().is_some_and(Map::is_empty),
                "require null or empty object",
            ),
            Self::String => (
                value.is_null() || value == "",
                "require null or empty string",
            ),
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
}

pub struct GameData {
    pub(crate) root: PathBuf,
    pub(super) prd: Arc<[f32]>,
    stages: Dict,
    handbooks: super::schedule::Handbooks,
    quiet_finish: BTreeSet<String>,
    scenes: Dict,
    slowing: String,
    doze: (Arc<str>, f32),
    limited_palsy: i32,
    /// The kinds of the tiles by their keys (`tileTypeDict`).
    tile_kinds: BTreeMap<String, i32>,
    scripts: script::Index,
    pub(super) stories: Dict,
    pub(super) enemy_file: PathBuf,
    pub(super) enemies: Rows,
    pub(super) members: MemberTables,
    /// The buff templates, by name. The file has 31 MB.
    pub(super) templates: Table,
    pub(super) buffs: BuffTable,
    pub(super) breaks: BTreeMap<Element, ElementBreak>,
    pub(super) ranges: Whole,
    /// Only a load with an operator for high ground needs it.
    pub(super) cameras: Whole,
}

/// The caller can override the battle stage info (2683E34).
struct StageTable {
    stages: Dict,
    quiet_finish: BTreeSet<String>,
}

fn stage_table(log: &Log, root: &Path) -> Result<StageTable> {
    let file = root.join(STAGES);
    let mut data = log.json(&file)?;
    let mut table = Field::root(log, &file, &data).object()?;
    let stages = table.get("stages").and_then(|f| f.dict());
    for id in table.get("spNormalStageIdFor4StarList")?.items()? {
        id.string()?;
    }
    let mut quiet_finish = BTreeSet::new();
    if let Some(entries) = table.optional("specialBattleFinishStageData") {
        for (id, field) in entries.members()? {
            let mut item = field.object()?;
            if item.bool("skipAccomplishPerform")? {
                quiet_finish.insert(id.to_owned());
            }
            item.ignore(Unused::Native, &["stageId"]);
            item.close();
        }
    }
    for name in ["actCustomStageDatas", "stageStartConds", "runeStageGroups"] {
        table.get(name)?.dict()?;
    }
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
        quiet_finish,
        stages,
    })
}

fn enemy_table(log: &Log, file: &Path) -> Result<Rows> {
    let mut data = log.json(file)?;
    let mut table = Field::root(log, file, &data).object()?;
    let entries = table.get("enemies").and_then(|f| f.array());
    table.close();
    entries?;
    let Value::Array(rows) = data["enemies"].take() else {
        unreachable!()
    };
    let mut enemies = Dict::new();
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
    Ok(Rows::new(enemies.into()))
}

/// Of battle_misc_table.json.
struct Misc {
    prd: Arc<[f32]>,
    /// Case-sensitive levelScenePairs, keyed by the stage table's levelId.
    pairs: Dict,
    /// The template of the buff that slows a unit down.
    slowing: String,
    doze: (Arc<str>, f32),
    limited_palsy: i32,
    /// The kinds of the tiles by their keys.
    kinds: BTreeMap<String, i32>,
}

fn misc(log: &Log, root: &Path) -> Result<Misc> {
    let file = root.join(MISC);
    let data = log.json(&file)?;
    let mut table = Field::root(log, &file, &data).object()?;
    let pairs = table.get("levelScenePairs").and_then(|f| f.dict().cloned());
    let slowing = table.get("miscConfig").and_then(|config| {
        let mut config = config.object()?;
        let slowing = config.get("slowDownTemplateKey");
        // DOZE plays it (2B75304). A unit that attacks has no events in it (`check_replacements`).
        let doze = config.get("defaultDozeAnim").and_then(|doze| {
            let key = doze.string()?;
            doze.check(key == "Idle", Abilities("require Idle"));
            Ok(Arc::from(key))
        });
        let speed = config.float("defaultDozeAnimPlaybackSpeed");
        config.ignore(Unused::Battle, &["palsyOverflowEffect", "AUTOCHESS"]);
        let limited = config.int("palsyLimitedStackCnt");
        // 3285E08 treats a null table and an empty one alike.
        let prd = match config.optional("prdBaseProbs") {
            Some(p) if !p.value.is_null() => {
                p.items()?.map(|p| p.float()).collect::<Result<Arc<[_]>>>()
            }
            _ => Ok(Arc::default()),
        };
        config.close();
        Ok((
            slowing?.string()?.to_owned(),
            limited?,
            prd?,
            (doze?, speed?),
        ))
    });
    let kinds = table.get("tileTypeDict").and_then(tile_kinds);
    let shown = &["effectBlacklist", "particleEffectManagerConfigs"];
    table.ignore(Unused::Battle, shown);
    table.close();
    let pairs = pairs?;
    let (slowing, limited_palsy, prd, doze) = slowing?;
    Ok(Misc {
        prd,
        pairs,
        slowing,
        doze,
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
        let handbooks = super::schedule::handbooks(log, root);
        let enemy_file = root.join(ENEMIES);
        let enemies = enemy_table(log, &enemy_file);
        let file = root.join(STORIES);
        let stories = log.json(&file).and_then(|stories| match stories {
            Value::Object(stories) => Ok(stories),
            _ => Err(log.shape(&file, String::new(), "story dictionary")),
        });
        let misc = misc(log, root);
        let scripts = script::Index::read(log, root);
        let breaks = breaks(log, root);
        let members = MemberTables::open(log, root);
        let table = table?;
        let misc = misc?;
        let (scenes, slowing, limited_palsy) = (misc.pairs, misc.slowing, misc.limited_palsy);
        Ok(Self {
            root: root.into(),
            stages: table.stages,
            handbooks: handbooks?,
            quiet_finish: table.quiet_finish,
            scenes,
            slowing,
            limited_palsy,
            doze: misc.doze,
            prd: misc.prd,
            tile_kinds: misc.kinds,
            scripts: scripts?,
            stories: stories?,
            enemy_file,
            enemies: enemies?,
            members: members?,
            templates: Table::new(root.join("battle/buff_template_data.json")),
            buffs: BuffTable::new(root),
            breaks: breaks?,
            ranges: Whole::new(root.join("excel/range_table.json")),
            cameras: Whole::new(root.join("map_camera_views/summary.json")),
        })
    }

    /// Takes the operators, skills, modules, enemies, buff templates and buffs that these tables lack from
    /// `base`, whose rows are shared and not read again.
    pub fn over(mut self, base: &GameData) -> Self {
        self.enemies.over(&base.enemies);
        self.members.over(&base.members);
        self.templates.over(&base.templates);
        self.buffs.over(&base.buffs);
        self
    }

    pub fn stage_ids(&self) -> impl Iterator<Item = &str> {
        self.stages.keys().map(String::as_str)
    }

    /// 2683E34 reads the stage row only in the absence of an explicit battle input.
    pub(crate) fn opening<'a>(
        &self,
        log: &Log,
        id: &str,
        player: &'a Input,
        story: &'a StoryState,
    ) -> Result<BattleInput<'a>> {
        let mut input = BattleInput::replay(player, story);
        let Some(row) = self.stages.get(id) else {
            return Ok(input);
        };
        let file = self.root.join("excel/stage_table.json");
        let mut fields = Field {
            path: format!("stages[{id}]"),
            ..Field::root(log, &file, row)
        }
        .object()?;
        input.difficulty = fields.number(
            "difficulty",
            &[("NORMAL", 1), ("FOUR_STAR", 2), ("SIX_STAR", 8)],
        )? as u8;
        input.diff_group = fields.number(
            "diffGroup",
            &[
                ("NONE", 0),
                ("EASY", 1),
                ("NORMAL", 2),
                ("TOUGH", 4),
                ("ALL", 7),
            ],
        )?;
        input.mode = crate::parts::mode::activity_mode(row["zoneId"].as_str());
        Ok(input)
    }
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
        for name in [
            "stageType",
            "difficulty",
            "diffGroup",
            "performanceStageFlag",
        ] {
            row.string(name)?;
        }
        for name in [
            "isStoryOnly",
            "isPredefined",
            "isHardPredefined",
            "isSkillSelectablePredefined",
            "isStagePatch",
            "canBattleReplay",
        ] {
            row.bool(name)?;
        }
        row.int("maxSlot")?;
        row.ignore(
            Unused::Battle,
            &[
                "canUseTrapTool",
                "canUseFirework",
                "canUseCharm",
                "canUseBattlePerformance",
                "canUseTech",
                "sixStarBaseDesc",
                "advancedRuneIdList1",
                "advancedRuneIdList2",
                "extraInfo",
                "extraCondition",
                "battleFinishLoadingPicId",
                "useSpecialSizeMapPreview",
            ],
        );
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
        let key = level.string()?;
        let safe = |key: &str| {
            key.split('/')
                .all(|s| !matches!(s, "" | "." | "..") && !s.contains('\\'))
        };
        let relative = Data("require a relative level path beneath levels/");
        level.require(safe(key), relative)?;
        // 2A10AD0–AE0 redirects the data path once. 2BFE19C selects the scene independently.
        let misc = self.root.join(MISC);
        let (level, scene) = if let Some(pair) = self.scenes.get(key) {
            let mut pair = Field {
                path: format!("levelScenePairs.{key}"),
                ..Field::root(log, &misc, pair)
            }
            .object()?;
            let path = pair.get("levelId")?;
            path.require(safe(path.string()?), relative)?;
            let scene = pair
                .get("sceneId")?
                .nullable_string()?
                .filter(|s| !s.is_empty());
            pair.ignore(Unused::Battle, &["hookedMapPreviewId"]);
            pair.close();
            (path, scene.unwrap_or(key))
        } else {
            (level, key)
        };
        let level_id = level.string()?.to_lowercase();
        let path = self.root.join("levels").join(format!("{level_id}.json"));
        if matches!(path.try_exists(), Ok(false)) {
            let rule = "require an existing level file at levels/<levelId in lower case>.json";
            return Err(level.reject(Data(rule)));
        }
        let value = log.json(&path)?;
        Ok((path, value, scene.to_lowercase()))
    }
}

#[derive(Clone)]
pub struct Stage {
    stage_id: String,
    pub(crate) rules: Rules,
    pub(crate) effects: Arc<effects::Effects>,
    pub(crate) scripts: Vec<Arc<script::Graph>>,
    pub(crate) stories: BTreeMap<String, story::Story>,
    pub(crate) story_state: StoryState,
    pub(crate) presentation: story::Presentation,
    pub(crate) operas: Vec<story::Opera>,
    pub(super) presets: super::preset::Presets,
    pub(crate) campaign: bool,
    pub(crate) quiet_finish: bool,
    pub(crate) bgm: Option<Arc<str>>,
    pub(crate) max_life_point: i32,
    pub(crate) random_seed: i32,
    pub(crate) map: TileMap,
    pub(crate) handbooks: super::schedule::Handbooks,
    pub(crate) schedule: super::schedule::Definitions,
    pub(crate) waves: Vec<Wave>,
    pub(crate) branches: Branches,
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
    pub(crate) doze: (Arc<str>, f32),
    /// How many stacks of the palsy a unit takes, and how many under a limit (PalsyController.Reset 2BCF6F0).
    pub(crate) palsy: (i32, i32),
    /// What the break of each element brings, if it brings anything.
    pub(crate) breaks: BTreeMap<Element, ElementBreak>,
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
            let input = Input::default();
            let state = StoryState::cleared(stage_id);
            let opening = data.opening(log, stage_id, &input, &state)?;
            let stage = Self::parse(log, data, stage_id, prefabs, &file, &value, &opening)?;
            stage.check_manager_enemies(log, &file)?;
            Ok(stage)
        })
    }

    /// 2A3290C: a manager's constant is a scheduler key, not a database fallback.
    pub(super) fn check_manager_enemies(&self, log: &Log, file: &Path) -> Result<()> {
        for env in self
            .effects
            .env
            .iter()
            .chain(self.effects.on_demand.values())
        {
            for key in env.managers.iter().filter_map(|m| m.fixed_enemy()) {
                if self.enemies.position(key).is_none() {
                    return Err(log.refuse(
                        file,
                        format!("envsystem/{}: {key}", env.key),
                        Data("require a level enemy for the manager's fixed spawn"),
                    ));
                }
            }
        }
        Ok(())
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
        input: &BattleInput<'_>,
    ) -> Result<Self> {
        let mode = if input.mode > 26 { 0 } else { input.mode };
        let schedule = super::schedule::definitions(i32::from(mode)).ok_or_else(|| {
            log.refuse(
                file,
                format!(
                    "input.mode {mode} ({})",
                    super::rune::MODES[mode as usize].0
                ),
                Scope("require an implemented battle mode"),
            )
        })?;
        let selected = &schedule.mode;
        let mut level_data = std::borrow::Cow::Borrowed(value);
        selected.preprocess_level_data(&mut level_data, input);
        let mut level = Field::root(log, file, &level_data).object()?;
        let mut rules = Rules::default();
        let parsed = rules.load(&mut level, input, selected.as_ref());
        let bgm = level
            .get("bgmEvent")
            .and_then(|f| f.nullable_string().map(|s| s.map(Arc::from)));
        let mut options = level.get("options").and_then(|o| options(o, &mut rules));
        rules.skills = data.stages[stage_id]["isSkillSelectablePredefined"].as_bool() == Some(true);
        let mut life = 0;
        let mut effects = rules.apply(
            log,
            file,
            data,
            prefabs,
            &mut level,
            options.as_mut().map_or(&mut life, |o| &mut o.life),
        );
        let presentation = effects
            .as_mut()
            .map_err(|e| *e)
            .and_then(|e| input.story.commands(log, file, data, prefabs, e));
        if let Ok(o) = &mut options {
            selected.postprocess_level_options(&mut rules, &mut o.life);
        }
        let presets = super::preset::Presets::read(&mut level, &rules, prefabs, &data.members);
        let operas = level
            .optional("operaConfig")
            .filter(|f| !f.value.is_null())
            .map_or(Ok(vec![]), |f| {
                story::read_opera(data, prefabs, f, effects.as_mut().map_err(|e| *e)?)
            });
        let random_seed = level.get("randomSeed").and_then(|seed| {
            let value = seed.int()?;
            seed.check(
                value >= 0,
                Levels("negative randomSeed requires the original Environment.TickCount"),
            );
            Ok(value)
        });
        if let Some(cells) = level
            .optional("tilesDisallowToLocate")
            .filter(|f| !f.value.is_null())
        {
            rules.forbidden.extend(every(cells.indexed()?.map(grid))?);
        }
        level.allow(&["excludeCharIdList"], Neutral::Array, Levels);
        level.allow(&["runtimeData"], Neutral::Object, Levels);
        if let Ok(extra) = &mut effects {
            selected.postprocess_rune_extra_data(&mut rules, extra);
        }
        level.allow(&["mapId"], Neutral::String, Levels);
        level.ignore(Unused::Battle, &["cameraPlugin"]);
        level.ignore(Unused::Battle, &["levelId", "environmentSe"]);
        let mut map = level
            .get("mapData")
            .and_then(|f| tile_map(f, prefabs, data, effects.as_mut().map_err(|e| *e)?));
        let mut waves = level.get("waves").and_then(waves);
        if let (Ok(map), Ok(waves)) = (&mut map, &mut waves) {
            rules.map(map, waves);
            for row in 0..map.height as i32 {
                for col in 0..map.width as i32 {
                    let tile = map.tile_mut(GridPosition { row, col });
                    let behaviours = tile.behaviours.clone();
                    for part in behaviours.iter() {
                        part.preprocess(tile);
                    }
                    tile.blockable = tile.board.truth("tile_blockable");
                }
            }
            selected.postprocess_map(map);
        }
        let routes = level.get("routes").and_then(|f| f.items());
        let bosses = mode == 5
            && waves.as_ref().is_ok_and(|rows| {
                rows.iter()
                    .any(|w| w.advanced_wave_tag.as_deref() == Some("bosswave"))
            });
        if mode == 5 && !bosses {
            log.refuse(
                file,
                "waves[].advancedWaveTag",
                Levels("BossRush requires a bosswave"),
            );
        }
        let branches = branches(level.optional("branches"));
        let extra = level
            .optional("extraRoutes")
            .filter(|v| !v.value.is_null())
            .map_or(Ok(Vec::new()), |f| {
                every(
                    f.items()?
                        .map(|r| read_route(r, map.as_ref().ok(), true, bosses)),
                )
            });
        let refs = level.get("enemyDbRefs");
        let own = level.optional("enemies");
        level.close();

        let mut spawns = BTreeSet::<&str>::new();
        let mut required = BTreeSet::new();
        let mut used = BTreeSet::new();
        for action in waves
            .iter()
            .flatten()
            .flat_map(|w| &w.fragments)
            .flat_map(|f| &f.actions)
        {
            if matches!(action.action_type, 0 | 1) {
                used.insert(action.route_index as usize);
            }
            if action.action_type == 0 {
                if let Some(key) = action.key.as_deref().filter(|k| !k.is_empty()) {
                    spawns.insert(key);
                    required.insert(action.route_index as usize);
                }
            }
        }
        let routes: Result<Vec<_>> = routes.map(|routes| {
            let read = |(index, route)| {
                read_route(route, map.as_ref().ok(), used.contains(&index), bosses)
            };
            routes.enumerate().map(read).collect()
        });
        let listed = routes.as_ref().map_or(&[][..], |routes| routes);
        let missing = |&i: &usize| matches!(listed.get(i), None | Some(Ok(None)));
        if routes.is_ok() && required.iter().any(missing) {
            let path = "waves[].fragments[].actions[].routeIndex";
            let rule = "SPAWN requires an existing WALK or FLY route";
            log.refuse(file, path, Data(rule));
        }
        // A branch can supply a route alone (3362538); only dispatch resolves its spawn key.
        // Collect script names even if one of the corresponding bodies cannot be assembled.
        let enemy_keys = refs
            .as_ref()
            .ok()
            .and_then(|f| f.value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v["id"].as_str())
            .chain(
                own.as_ref()
                    .and_then(|f| f.value.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["key"].as_str()),
            )
            .collect();
        let enemies = refs.and_then(|refs| {
            let enemies = data.enemy_entries(prefabs, &refs, own)?;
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
        let mut stories = BTreeMap::new();
        let keys = waves
            .iter()
            .flatten()
            .flat_map(|w| &w.fragments)
            .chain(branches.iter().flat_map(|b| b.values()).flatten())
            .flat_map(|f| &f.actions);
        for a in keys {
            let Some(k) = a.key.as_deref() else { continue };
            let plays = match a.action_type {
                2 | 3 => {
                    let story = data.story(log, k)?;
                    let plays = story.as_ref().is_none_or(|s| s.allows(input.story));
                    if let Some(row) = story {
                        stories.insert(k.to_owned(), row);
                    }
                    plays
                }
                11 => !input.auto_replay,
                _ => false,
            };
            if plays && presentation.as_ref().is_ok_and(|p| !p.contains_key(k)) {
                log.refuse(
                    file,
                    format!("playback.{k}"),
                    Levels("require observed playback commands and completion frame"),
                );
            }
        }
        if !input.auto_replay {
            for k in ["dialog_before_battle", "dialog_after_battle"]
                .into_iter()
                .filter_map(|k| rules.config.text(k))
                .filter(|k| !k.is_empty())
            {
                if presentation.as_ref().is_ok_and(|p| !p.contains_key(k)) {
                    log.refuse(
                        file,
                        format!("playback.{k}"),
                        Levels("require observed playback commands and completion frame"),
                    );
                }
            }
        }
        let scripts = data.scripts.gather(
            log,
            &data.root,
            script::Sources {
                characters: input
                    .player
                    .squad
                    .iter()
                    .map(|m| m.character.as_str())
                    .collect(),
                enemies: enemy_keys,
                level: data.stages[stage_id]["levelId"]
                    .as_str()
                    .unwrap()
                    .to_lowercase()
                    .as_str(),
                mode: super::rune::MODES[mode as usize].0,
                extra: &rules.extra_scripts,
            },
        );
        parsed?;
        let options = options?;
        let map = map?;
        let presets = presets?;
        for p in &presets.placed {
            if p.placed.as_ref().is_some_and(|v| !map.contains(v.tile)) {
                log.refuse(
                    file,
                    format!("predefines.{}.position", p.alias),
                    Data("require a preset on the map"),
                );
            }
        }
        let mut own = Routes::default();
        for route in routes? {
            let route = route?.map(|data| own.generate(&map, data));
            own.level.push(route);
        }
        for route in extra? {
            let route = route.map(|data| own.generate(&map, data));
            own.extra.push(route);
        }
        let effects = effects?;
        let enemies = enemies?;
        // CheckStoryWithoutConsiderTrigger, which an auto replay skips (283B564-61C, 283CEF8-CFAC, 283CBC4-CC88).
        for key in effects.stories.iter().filter(|_| !input.auto_replay) {
            let story = data.story(log, key)?;
            if story.is_none_or(|story| story.allows(input.story)) {
                let rule = Levels("require no interactive carnival story");
                log.refuse(file, format!("story.{key}"), rule);
            }
        }
        for env in effects.env.iter().chain(effects.on_demand.values()) {
            // 2935954: Mainline16Manager indexes the escape timer with [row][row].
            if env.key == crate::parts::env::shadow::KEY && map.height > map.width {
                return Err(log.refuse(
                    file,
                    "mapData.map",
                    Levels("require a shadow timer column for every row"),
                ));
            }
            for key in env.managers.iter().filter_map(|m| m.unsupported_enemy()) {
                if enemies.position(key).is_some() {
                    return Err(log.refuse(
                        file,
                        format!("envsystem/{}: {key}", env.key),
                        Levels("require the enemy action controller"),
                    ));
                }
            }
        }
        Ok(Self {
            stage_id: stage_id.into(),
            rules,
            effects: Arc::new(effects),
            scripts: scripts?,
            stories,
            story_state: input.story.clone(),
            presentation: presentation?,
            operas: operas?,
            presets,
            schedule,
            campaign: data.stages[stage_id]["stageType"] == "CAMPAIGN",
            quiet_finish: data.quiet_finish.contains(stage_id),
            bgm: bgm?,
            max_life_point: options.life,
            move_multiplier: options.multiplier,
            steering: options.steering,
            ignore_start: options.ignore_start,
            random_seed: random_seed?,
            enemies,
            routes: own,
            map,
            handbooks: data.handbooks.clone(),
            waves: waves?,
            branches: branches?,
            slowing: data.slowing.clone(),
            doze: data.doze.clone(),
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

fn options(f: Field<'_>, rules: &mut Rules) -> Result<Options> {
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
    if let Some(time) = o.optional("maxPlayTime") {
        let value = time.float()?;
        time.require(
            value <= 0. || crate::parts::buff::in_range(value),
            Data("require a play time representable in FP"),
        )?;
        rules.max_play_time = value;
    }
    rules.config = o
        .optional("configBlackBoard")
        .map(effects::board)
        .transpose()?
        .unwrap_or_default();
    o.ignore(Unused::Battle, &["functionDisableMask"]);
    rules.training = o.bool("isTrainingLevel")?;
    rules.hard = o
        .optional("isHardTrainingLevel")
        .map(|v| v.bool())
        .transpose()?
        .unwrap_or(false);
    rules.selectable = o
        .optional("isPredefinedCardsSelectable")
        .map(|v| v.bool())
        .transpose()?
        .unwrap_or(false);
    rules.initial = o.int("initialCost")?;
    rules.limit = o.int("characterLimit")?;
    rules.cap = o.int("maxCost")?;
    rules.period = o.float("costIncreaseTime")?;
    rules.deploy_min = i32::MIN;
    o.ignore(
        Unused::Native,
        &[
            "enemyTauntLevelPow",
            "deployCostPostDelta",
            "deployCostPostDeltaMinCost",
        ],
    );
    o.ignore(Unused::Battle, &["displayRestTime"]);
    o.close();
    Ok(Options {
        life: life?,
        multiplier: multiplier?,
        steering: steering?,
        ignore_start: ignore_start?,
    })
}

// TileData.ctor 4437478 initializes DEFAULT before any explicit mask is read.
fn advanced_buildable_mask(tile: &mut Object<'_>) -> Result<i32> {
    tile.optional("advancedBuildableMask")
        .map_or(Ok(1), |f| f.int())
}

fn read_tile(
    t: Field<'_>,
    prefabs: &PrefabData,
    data: &GameData,
    effects: &mut effects::Effects,
) -> Result<Tile> {
    let (log, file) = (t.log, t.file);
    let kinds = &data.tile_kinds;
    let mut tile = t.object()?;
    let key = tile.string("tileKey");
    let class = key.and_then(|name| {
        let missing = [(String::new(), Fault::Rule(Data("require a tile prefab")))];
        let class = prefabs.tile(log, name)?.map_or(Err(&missing[..]), |class| {
            class.as_ref().map_err(Vec::as_slice)
        });
        class.map_err(|broken| tile.broken(&format!("tileKey {name}"), broken))
    });
    tile.ignore(Unused::Battle, &["effects"]);
    let board = tile
        .optional("blackboard")
        .map_or_else(|| Ok(Blackboard::default()), effects::board);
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
    let conditions = advanced_buildable_mask(&mut tile);
    let buildable = tile.optional("buildableType");
    let buildable = buildable.map_or(Ok(0), |f| f.int());
    tile.close();
    let def = class?;
    let class = def.class.clone();
    let mut board = board?;
    if def.inject {
        board.put("environment_dmage_flag", super::BlackboardValue::Number(1.));
    }
    let terrain = def
        .grants
        .as_ref()
        .map(|g| {
            effects.terrain(
                data,
                prefabs,
                crate::parts::node::User {
                    log,
                    file,
                    path: key.unwrap(),
                },
                g,
                &board,
            )
        })
        .transpose()?;
    let mut tile = Tile {
        blockable: board.truth("tile_blockable"),
        board,
        terrain,
        // The class can override the default obstacle cost during preprocessing.
        behaviours: def.behaviours.clone(),
        cost: class.move_cost(false),
        class,
        passable: passable?,
        goes: [15; 2],
        layer: PlayerSide::Default,
        overlap_height: None,
        highland: highland?,
        wall: highland? || def.forced_collider,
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
        key: def.key.clone(),
    };
    def.class.preprocess(&mut tile);
    Ok(tile)
}

fn tile_map(
    field: Field<'_>,
    prefabs: &PrefabData,
    data: &GameData,
    effects: &mut effects::Effects,
) -> Result<TileMap> {
    let mut o = field.object()?;
    let tiles = o.get("tiles").and_then(|tiles| {
        let tiles = tiles.items()?;
        Ok(tiles
            .map(|t| read_tile(t, prefabs, data, effects))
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
    // 2967700, 296C8BC: map tag matching ignores case.
    let mut night = false;
    if let Some(tags) = o.optional("tags").filter(|v| !v.value.is_null()) {
        for tag in tags.items()? {
            night |= tag.string()?.eq_ignore_ascii_case("NIGHT");
        }
    }
    o.allow(&["effects", "layerRects"], Neutral::Array, Levels);
    let edges = o.optional("blockEdges").filter(|f| !f.value.is_null());
    let edges = edges.map_or(Ok(Vec::new()), |edges| {
        every(edges.items()?.map(block_edge))
    });
    o.close();
    let ((width, rows), mut tiles, edges) = (grid?, tiles?, edges?);
    if night {
        for tile in tiles.iter_mut().flatten() {
            let mut parts = tile.behaviours.to_vec();
            parts.push(Arc::new(crate::parts::tile::Night));
            tile.behaviours = parts.into();
        }
    }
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

pub(crate) fn grid(f: Field<'_>) -> Result<GridPosition> {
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
fn read_route(
    f: Field<'_>,
    map: Option<&TileMap>,
    used: bool,
    bosses: bool,
) -> Result<Option<RouteData>> {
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
        every(cps.items()?.map(|cp| checkpoint(cp, map, used, bosses)))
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

fn checkpoint(
    item: Field<'_>,
    map: Option<&TileMap>,
    used: bool,
    bosses: bool,
) -> Result<CheckpointData> {
    let mut cp = item.object()?;
    let kind = cp.get("type").and_then(|ty| {
        let kind = ty.int()?;
        let rule = "require a registered checkpoint";
        if used && kind == 9 {
            ty.check(
                bosses,
                Levels("require BossRush mode and a bosswave source"),
            );
        }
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

/// The same reader as routes. A boss checkpoint is registered even before its mode can load.
#[test]
fn a_managers_fixed_spawn_needs_a_scheduler_entry() {
    use crate::engine::env::{Component, Manager};
    struct Spawn(Arc<str>);
    impl Component for Spawn {}
    impl Manager for Spawn {
        fn fixed_enemy(&self) -> Option<&str> {
            Some(&self.0)
        }
    }
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let mut stage = Stage::load(
        &data,
        "main_00-01",
        &crate::stage::prefab::shipped::LEVEL_INPUTS,
    )
    .unwrap();
    let key = stage.enemies.0[0].level_key.clone();
    Arc::make_mut(&mut stage.effects).on_demand.insert(
        "summon".into(),
        Arc::new(effects::Env {
            key: "summon".into(),
            side: crate::entity::BattleSide::Neutral,
            defaults: Default::default(),
            input: Default::default(),
            managers: vec![Arc::new(Spawn(key.clone()))],
            executors: vec![],
            release: None,
        }),
    );
    let check = |s: &Stage| Log::load(|log| s.check_manager_enemies(log, Path::new("level")));
    check(&stage).unwrap();
    stage.enemies.0.clear();
    let message = check(&stage).unwrap_err().to_string();
    assert!(
        message.contains("envsystem/summon") && message.contains(&*key),
        "{message}"
    );
}

#[test]
fn shipped_scheduler_checkpoints_select_their_classes() {
    for (folder, name, r, i, kind) in [
        ("act53side", "act53side_06", 13, 1, 3),
        ("act13side", "act13side_ex06", 21, 1, 4),
        ("act6bossrush", "bossrush6_02", 1, 2, 9),
    ] {
        let file = Path::new("data/gamedata/levels/activities")
            .join(folder)
            .join(format!("level_{name}.json"));
        let point = Log::load(|log| {
            let data = log.json(&file)?;
            checkpoint(
                Field::root(log, &file, &data["routes"][r]["checkpoints"][i]),
                None,
                true,
                kind == 9,
            )
        })
        .unwrap();
        assert_eq!(point.kind, kind);
        assert!(crate::parts::checkpoint::class(kind).is_some());
    }
}

#[test]
fn burning_reed_defaults_the_build_mask_only_when_omitted() {
    let file = Path::new("data/gamedata/levels/activities/act22side/level_act22side_06.json");
    let level = Log::load(|log| log.json(file)).unwrap();
    // Read before terrain grants: buff_reed_flaming[ally] requires ApplyElementDamage.
    let mut tile = level["mapData"]["tiles"][36].clone();
    assert_eq!(tile["tileKey"], "tile_reed");
    assert!(tile.get("advancedBuildableMask").is_none());
    let mask = |tile: &Value| {
        Log::load(|log| advanced_buildable_mask(&mut Field::root(log, file, tile).object()?))
            .unwrap()
    };
    let default = mask(&tile);
    tile["advancedBuildableMask"] = 0.into();
    assert_eq!((default, mask(&tile)), (1, 0));
}

#[test]
fn napkgt_starts_on_a_tile_with_the_default_build_mask() {
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let file = Path::new("data/gamedata/levels/obt/roguelike/ro2/level_rogue2_t-5.json");
    let (map, start) = Log::load(|log| {
        let level = log.json(file)?;
        let start = grid(Field::root(log, file, &level["routes"][3]["startPosition"]))?;
        let map = tile_map(
            Field::root(log, file, &level["mapData"]),
            &crate::stage::prefab::shipped::LEVEL_INPUTS,
            &data,
            &mut Default::default(),
        )?;
        Ok((map, start))
    })
    .unwrap();
    let tile = map.tile(start);
    assert_eq!(&*tile.key, "tile_start");
    assert_eq!(tile.conditions, 1);
}

/// 2C07F10: DEFAULT is a bit of every tile, also of one that `tileTypeDict` names.
#[test]
fn every_tile_is_of_the_default_kind_too() {
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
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
    let map = tile_map(
        Field::root(&log, &file, own),
        &prefabs,
        &data,
        &mut Default::default(),
    )
    .unwrap();
    // The first row of the file is the highest.
    let row = map.height as i32 - 1;
    let kinds = [0, 1, 2].map(|col| map.tile(GridPosition { row, col }).kinds);
    assert_eq!(kinds, [3, 9, 1]);
}

/// What a level asks of a route is what its enemies walk by.
#[test]
fn a_route_is_what_its_level_says() {
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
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
    let route = read_route(Field::root(&log, &file, &own), None, true, false)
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
