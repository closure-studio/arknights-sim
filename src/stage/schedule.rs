//! LevelData.WaveData, FragmentData and ActionData. Objects created by the scheduler are not deserialized.
use super::GameData;
use crate::engine::{
    GameMode,
    scheduler::{Execute, Preprocess, WaveHandler, WavePlugin},
};
use crate::parts::{HANDLERS, MODES, PLUGINS, PREPROCESSORS, find, schedule::EXECUTORS};
use crate::read::Log;
use crate::read::{
    Field, Object, Result,
    Rule::{Levels, Waves},
    Unused, every,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Definitions {
    pub mode: Arc<dyn GameMode>,
    pub pre: Preprocess,
    pub handler: &'static dyn WaveHandler,
    pub plugins: Vec<Arc<dyn WavePlugin>>,
    pub executors: &'static [Execute],
}
pub(super) fn definitions() -> Definitions {
    let (_, make) = MODES.iter().find(|r| r.0 == 0).expect("default game mode");
    Definitions {
        mode: make(),
        pre: find(PREPROCESSORS, "DefaultSchedulerPreprocessor").unwrap(),
        handler: find(HANDLERS, "DefaultWaveHandler").unwrap(),
        plugins: vec![find(PLUGINS, "DialogController").unwrap()()],
        executors: EXECUTORS,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Handbook {
    invalid: bool,
    overrides: BTreeMap<String, i32>,
}
impl Handbook {
    /// Enemy._AssignData 2B86780. A stage override supersedes the invalid flag.
    pub(crate) fn valid_count(&self, stage: &str) -> Option<i32> {
        (!stage.is_empty())
            .then(|| self.overrides.get(stage))
            .flatten()
            .copied()
            .map(|n| n.clamp(-1, 1))
            .or_else(|| (!self.invalid).then_some(1))
    }
}
pub(crate) type Handbooks = Arc<BTreeMap<String, Handbook>>;
pub(super) fn handbooks(log: &Log, root: &Path) -> Result<Handbooks> {
    let file = root.join("excel/enemy_handbook_table.json");
    let json = log.json(&file)?;
    let mut table = Field::root(log, &file, &json).object()?;
    let mut known = BTreeMap::new();
    for (key, row) in table.get("enemyData")?.members()? {
        let mut row = row.object()?;
        let invalid = row.bool("isInvalidKilled")?;
        let counts = row.get("overrideKillCntInfos")?;
        let mut overrides = BTreeMap::new();
        if !counts.value.is_null() {
            for (stage, v) in counts.members()? {
                overrides.insert(stage.to_owned(), v.int()?);
            }
        }
        row.ignore(
            Unused::Battle,
            &[
                "enemyId",
                "enemyIndex",
                "enemyTags",
                "sortId",
                "name",
                "enemyLevel",
                "description",
                "attackType",
                "ability",
                "hideInHandbook",
                "hideInStage",
                "abilityList",
                "linkEnemies",
                "damageType",
                "invisibleDetail",
            ],
        );
        row.close();
        known.insert(key.into(), Handbook { invalid, overrides });
    }
    table.ignore(Unused::Battle, &["levelInfoList", "raceData"]);
    table.close();
    Ok(Arc::new(known))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Wave<A = Action> {
    pub pre_delay: f32,
    pub post_delay: f32,
    pub max_time_waiting_for_next_wave: f32,
    pub advanced_wave_tag: Option<Arc<str>>,
    pub fragments: Vec<Fragment<A>>,
}
#[derive(Clone, Debug)]
pub(crate) struct Fragment<A = Action> {
    pub pre_delay: f32,
    pub actions: Vec<A>,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Action {
    pub action_type: i32,
    pub key: Option<Arc<str>>,
    pub managed_by_scheduler: bool,
    pub count: i32,
    pub pre_delay: f32,
    pub interval: f32,
    pub route_index: i32,
    pub block_fragment: bool,
    pub auto_preview_route: bool,
    pub auto_display_enemy_info: bool,
    pub unharmful_and_killed: bool,
    pub hidden_group: Option<Arc<str>>,
    pub random_group: Option<Arc<str>>,
    pub random_pack: Option<Arc<str>>,
    pub weight: i32,
    pub dont_block_wave: bool,
    pub force_block_wave_in_branch: bool,
    pub valid: bool,
    pub not_count_in_total: bool,
    pub use_extra_route: bool,
    pub extra_meta: Option<crate::engine::heap::Handle<Box<dyn crate::entity::PartState>>>,
}

/// The constructor 4435C14. The reader below overwrites even absent serialized fields (5B6792C).
impl Default for Action {
    fn default() -> Self {
        Self {
            action_type: 0,
            key: None,
            managed_by_scheduler: true,
            count: 1,
            pre_delay: 0.,
            interval: 0.,
            route_index: 0,
            block_fragment: false,
            auto_preview_route: false,
            auto_display_enemy_info: false,
            unharmful_and_killed: false,
            hidden_group: None,
            random_group: None,
            random_pack: None,
            weight: 0,
            dont_block_wave: false,
            force_block_wave_in_branch: false,
            valid: true,
            not_count_in_total: false,
            use_extra_route: false,
            extra_meta: None,
        }
    }
}

fn text(o: &mut Object<'_>, name: &str) -> Result<Option<Arc<str>>> {
    o.optional(name)
        .map_or(Ok(None), |f| Ok(f.nullable_string()?.map(Arc::from)))
}
fn time(o: &mut Object<'_>, name: &str) -> Result<f32> {
    o.optional(name).map_or(Ok(0.), |f| f.float())
}
fn flag(o: &mut Object<'_>, name: &str) -> Result<bool> {
    o.optional(name).map_or(Ok(false), |f| f.bool())
}
fn int(o: &mut Object<'_>, name: &str) -> Result<i32> {
    o.optional(name).map_or(Ok(0), |f| f.int())
}

pub(crate) fn read_action(f: Field<'_>) -> Result<Action> {
    let mut o = f.object()?;
    let ty = int(&mut o, "actionType");
    let key = text(&mut o, "key");
    let managed = flag(&mut o, "managedByScheduler");
    let count = int(&mut o, "count");
    let delay = time(&mut o, "preDelay");
    let interval = time(&mut o, "interval");
    let route = int(&mut o, "routeIndex");
    let block = flag(&mut o, "blockFragment");
    let preview = flag(&mut o, "autoPreviewRoute");
    let info = flag(&mut o, "autoDisplayEnemyInfo");
    let harmless = flag(&mut o, "isUnharmfulAndAlwaysCountAsKilled");
    let hidden = text(&mut o, "hiddenGroup");
    let group = text(&mut o, "randomSpawnGroupKey");
    let pack = text(&mut o, "randomSpawnGroupPackKey");
    o.ignore(Unused::Battle, &["randomType", "refreshType"]);
    let weight = int(&mut o, "weight");
    let dont = flag(&mut o, "dontBlockWave");
    let force = flag(&mut o, "forceBlockWaveInBranch");
    o.ignore(
        Unused::Native,
        &[
            "isValid",
            "notCountInTotal",
            "useExtraRoute",
            "extraMeta",
            "actionId",
        ],
    );
    o.close();
    Ok(Action {
        action_type: ty?,
        key: key?,
        managed_by_scheduler: managed?,
        count: count?,
        pre_delay: delay?,
        interval: interval?,
        route_index: route?,
        block_fragment: block?,
        auto_preview_route: preview?,
        auto_display_enemy_info: info?,
        unharmful_and_killed: harmless?,
        hidden_group: hidden?,
        random_group: group?,
        random_pack: pack?,
        weight: weight?,
        dont_block_wave: dont?,
        force_block_wave_in_branch: force?,
        ..Action::default()
    })
}

pub(crate) type Branches = BTreeMap<Arc<str>, Vec<Fragment>>;

pub(super) fn branches(f: Option<Field<'_>>, data: &GameData, id: &str) -> Result<Branches> {
    let Some(table) = f.filter(|v| !v.value.is_null()) else {
        return Ok(Branches::new());
    };
    let rows = every(table.members()?.map(|(key, row)| {
        let mut branch = row.object()?;
        let phases = every(
            branch
                .get("phases")?
                .items()?
                .map(|p| fragment(p, data, id, true)),
        )?;
        branch.close();
        // 44361CC uses Unity's global stream, not either seeded battle stream.
        if phases
            .iter()
            .flat_map(|p| &p.actions)
            .any(|a| a.random_group.as_deref().is_some_and(|k| !k.is_empty()))
        {
            return Err(table.log.refuse(
                table.file,
                format!("{}.{}", table.path, key),
                Waves("require UnityEngine.Random for branch action groups"),
            ));
        }
        Ok((Arc::from(key), phases))
    }))?;
    Ok(rows.into_iter().collect())
}

#[test]
fn a_branch_with_unseeded_random_groups_is_refused_by_name() {
    let data = GameData::open(Path::new("data")).unwrap();
    let path = Path::new("data/levels/obt/roguelike/ro5/level_rogue5_b-9-c.json");
    let result = Log::load(|log| {
        let level = log.json(path)?;
        let f = Field::root(log, path, &level["branches"]);
        branches(Some(f), &data, "rogue5_b-9-c")
    });
    let error = result.unwrap_err().to_string();
    assert!(
        error.contains("dysuib_relic_branch") && error.contains("UnityEngine.Random"),
        "{error}"
    );
}

pub(super) fn fragment(
    row: Field<'_>,
    data: &GameData,
    stage_id: &str,
    branch: bool,
) -> Result<Fragment> {
    let mut row = row.object()?;
    let delay = time(&mut row, "preDelay");
    if branch {
        row.ignore(
            Unused::Native,
            &[
                "m_randomActionGroups",
                "m_actionWithRandomSpawn",
                "m_validActionPackKeys",
            ],
        );
    } else {
        row.ignore(Unused::Battle, &["name"]);
    }
    let actions = row.get("actions").and_then(|f| {
        every(f.items()?.map(|field| {
            let a = read_action(field.clone())?;
            let mut raw = field.object()?;
            let kind = a.action_type;
            // EMPTY is an intentional hole, not an unregistered component (2A37348).
            if kind != 13 && EXECUTORS.get(kind as usize).is_none() {
                return Err(raw.reject(
                    "actionType",
                    Waves("require a registered level action executor"),
                ));
            }
            match kind {
                2 => data.story(raw.get("key")?, stage_id)?,
                3 => {
                    return Err(raw.reject(
                        "actionType",
                        Levels("require the story playback completion source (T14)"),
                    ));
                }
                7 => {
                    return Err(
                        raw.reject("actionType", Levels("require the opera controller (T14)"))
                    );
                }
                11 => {
                    return Err(
                        raw.reject("actionType", Levels("require the dialogue player (T14)"))
                    );
                }
                6 | 8 | 10 | 12 => {
                    return Err(raw.reject(
                        "actionType",
                        Levels("require predefined units and cards (T14)"),
                    ));
                }
                9 => {
                    return Err(
                        raw.reject("actionType", Levels("require the battle event mode (T14)"))
                    );
                }
                _ => {}
            }
            Ok(a)
        }))
    });
    row.close();
    Ok(Fragment {
        pre_delay: delay?,
        actions: actions?,
    })
}

pub(super) fn waves(f: Field<'_>, data: &GameData, stage_id: &str) -> Result<Vec<Wave>> {
    every(f.items()?.map(|row| {
        let mut row = row.object()?;
        let pre = time(&mut row, "preDelay");
        let post = time(&mut row, "postDelay");
        let wait = time(&mut row, "maxTimeWaitingForNextWave");
        let tag = text(&mut row, "advancedWaveTag");
        row.ignore(Unused::Battle, &["name"]);
        let fragments = row
            .get("fragments")
            .and_then(|f| every(f.items()?.map(|q| fragment(q, data, stage_id, false))));
        row.close();
        Ok(Wave {
            pre_delay: pre?,
            post_delay: post?,
            max_time_waiting_for_next_wave: wait?,
            advanced_wave_tag: tag?,
            fragments: fragments?,
        })
    }))
}
