//! Battle input not present in the old replay header. A story trigger bypasses the
//! navigation trigger but not StoryData.Condition (414F0A4, 46216FC).
use super::{GameData, Input};
use crate::read::{Field, Fields, Log, Result, Unused, every};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) struct BattleInput<'a> {
    pub assignments: BTreeMap<u32, Arc<crate::entity::card::CardAssignment>>,
    pub slots: BTreeMap<u32, (i32, crate::engine::PlayerSide, bool)>,
    pub memory: bool,
    pub player: &'a Input,
    pub inputs: crate::parts::mode::Inputs,
    pub mode: u8,
    pub game_tag: Option<&'a str>,
    pub difficulty: u8,
    pub diff_group: i32,
    pub runes: &'a [Value],
    pub crisis_v2: &'a [Value],
    pub story: &'a StoryState,
    pub auto_replay: bool,
}
#[derive(Default, Clone)]
pub(crate) struct StoryState {
    // Commands are observations on the fixed clock, including the actual completion edge.
    pub action_commands: BTreeMap<String, Value>,
    pub action_board: crate::engine::Blackboard,
    pub playback: BTreeMap<String, Vec<(u32, String, crate::engine::Blackboard)>>,
    pub progress: i32,
    pub level: i32,
    pub flags: BTreeSet<String>,
    pub stages: BTreeMap<String, i32>,
    pub act_fun: BTreeMap<String, i32>,
}
impl<'a> BattleInput<'a> {
    pub(crate) fn replay(player: &'a Input, story: &'a StoryState) -> Self {
        Self {
            player,
            story,
            assignments: BTreeMap::new(),
            slots: BTreeMap::new(),
            memory: false,
            inputs: Default::default(),
            mode: 0,
            game_tag: None,
            difficulty: 1,
            diff_group: 0,
            runes: &[],
            crisis_v2: &[],
            auto_replay: true,
        }
    }
}
impl StoryState {
    pub fn cleared(stage: &str) -> Self {
        Self {
            level: 1,
            stages: BTreeMap::from([(stage.into(), 3)]),
            ..Default::default()
        }
    }
}
#[derive(Clone)]
pub(crate) struct Story {
    id: String,
    disabled: bool,
    repeatable: bool,
    condition: Option<Condition>,
}
#[derive(Clone)]
struct Condition {
    min: i32,
    max: i32,
    level: i32,
    required: Vec<String>,
    excluded: Vec<String>,
    stages: Vec<(String, i32, i32)>,
}
impl Story {
    pub fn allows(&self, state: &StoryState) -> bool {
        if self.disabled || !self.repeatable && state.flags.contains(&self.id) {
            return false;
        }
        let Some(c) = &self.condition else {
            return true;
        };
        let inside = |n, min, max| (min < 0 || n >= min) && (max < 0 || n <= max);
        inside(state.progress, c.min, c.max)
            && (c.level < 0 || state.level >= c.level)
            && c.required.iter().all(|k| state.flags.contains(k))
            && !c.excluded.iter().any(|k| state.flags.contains(k))
            && c.stages.iter().all(|(key, min, max)| {
                state
                    .stages
                    .get(key)
                    .or_else(|| state.act_fun.get(key))
                    .is_some_and(|&n| inside(n, *min, *max))
            })
    }
}
impl GameData {
    pub(super) fn story(&self, log: &Log, name: &str) -> Result<Option<Story>> {
        let Some(value) = self.stories.get(name) else {
            return Ok(None);
        };
        let file = self.root.join("excel/story_table.json");
        let mut o = Field {
            path: format!("[{name}]"),
            ..Field::root(log, &file, value)
        }
        .object()?;
        let id = o.string("id")?.to_owned();
        let disabled = o.bool("disabled")?;
        let repeatable = o.bool("repeatable")?;
        let f = o.get("condition")?;
        o.ignore(
            Unused::Battle,
            &[
                "needCommit",
                "videoResource",
                "trigger",
                "setProgress",
                "setFlags",
                "completedRewards",
            ],
        );
        o.close();
        let condition = if f.value.is_null() {
            None
        } else {
            let mut c = f.object()?;
            let rows = c.get("requiredStages")?;
            let stages = if rows.value.is_null() {
                vec![]
            } else {
                every(rows.items()?.map(|f| {
                    let mut o = f.object()?;
                    let item = (
                        o.string("stageId")?.into(),
                        o.int("minState")?,
                        o.int("maxState")?,
                    );
                    o.close();
                    Ok(item)
                }))?
            };
            let cond = Condition {
                min: c.int("minProgress")?,
                max: c.int("maxProgress")?,
                level: c.int("minPlayerLevel")?,
                required: c.words("requiredFlags")?,
                excluded: c.words("excludedFlags")?,
                stages,
            };
            c.close();
            Some(cond)
        };
        Ok(Some(Story {
            id,
            disabled,
            repeatable,
            condition,
        }))
    }
}
use super::GridPosition as Grid;
use crate::engine::{Blackboard as Board, BlackboardValue, Fp, event_pool::AnimBundle};
use crate::entity::BattleSide;
use crate::read::{
    Object,
    Rule::{Data, Levels},
};
#[derive(Clone)]
pub(crate) enum Command {
    End,
    Pause(bool),
    Ui,
    Actions(String, Option<String>, crate::engine::action::ActionList),
    Cost(i32),
    Sp(String, Fp),
    Withdraw(String, bool, Option<Grid>),
    Trap(String, Grid, u8, bool, i32),
    Enemy(String, Option<String>, Grid, Grid),
    Move(Actor, Grid),
    Position(Actor, Grid),
    Animation(Actor, Arc<AnimBundle>),
}
#[derive(Clone)]
pub(crate) enum Actor {
    Alias(String),
    Enemy(String),
    Unit(String),
}
fn enemy(b: &Board) -> Option<Actor> {
    alias(b)
        .map(Actor::Alias)
        .or_else(|| Some(Actor::Enemy(b.text("enemyId")?.into())))
}
fn direction(b: &Board) -> Option<u8> {
    if let Some(s) = b.text("dir") {
        return ["UP", "RIGHT", "DOWN", "LEFT"]
            .iter()
            .position(|k| s.eq_ignore_ascii_case(k))
            .map(|n| n as u8);
    }
    u8::try_from(b.int("dir").unwrap_or(0))
        .ok()
        .filter(|n| *n < 4)
}
fn tile(b: &Board) -> Grid {
    Grid {
        row: b.int("y").unwrap_or(0),
        col: b.int("x").unwrap_or(0),
    }
}
fn alias(b: &Board) -> Option<String> {
    b.text("enemyAliasId").map(str::to_owned)
}
fn actor(b: &Board) -> Option<String> {
    b.text("charId").map(str::to_owned)
}
type CommandReader = fn(&Board) -> Option<Command>;
const COMMANDS: &[(&str, CommandReader)] = &[
    ("end", |_| Some(Command::End)),
    ("battle.pause", |b| {
        Some(Command::Pause(b.truth("pause").unwrap_or(true)))
    }),
    ("battle.lockfunction", |_| Some(Command::Ui)),
    ("battle.unlockfunction", |_| Some(Command::Ui)),
    ("executeactionarray", |b| {
        Some(Command::Actions(
            b.text("key")?.into(),
            b.text("target").map(Into::into),
            Default::default(),
        ))
    }),
    ("battle.ensuremincost", |b| {
        Some(Command::Cost(b.int("cost").unwrap_or(0)))
    }),
    ("battle.ensureminsp", |b| {
        Some(Command::Sp(
            actor(b)?,
            Fp::from_float(b.number("sp").unwrap_or(0.)),
        ))
    }),
    ("summontrap", |b| {
        Some(Command::Trap(
            actor(b)?,
            tile(b),
            direction(b)?,
            !b.truth("isChar").unwrap_or(false),
            b.int("skillIndex").unwrap_or(-1),
        ))
    }),
    ("summonenemy", |b| {
        Some(Command::Enemy(
            b.text("enemyId")?.into(),
            alias(b),
            tile(b),
            Grid {
                row: b.int("endRow").unwrap_or(0),
                col: b.int("endCol").unwrap_or(0),
            },
        ))
    }),
    ("withdraw", |b| {
        let row = b.int("row").unwrap_or(-1);
        let col = b.int("col").unwrap_or(-1);
        Some(Command::Withdraw(
            b.text("id")?.into(),
            b.truth("withoutAnim").unwrap_or(false),
            (row >= 0 && col >= 0).then_some(Grid { row, col }),
        ))
    }),
    ("move", |b| Some(Command::Move(enemy(b)?, tile(b)))),
    ("setposition", |b| {
        Some(Command::Position(enemy(b)?, tile(b)))
    }),
    ("playanim", |b| {
        let who = enemy(b).or_else(|| {
            Some(Actor::Unit(
                b.text("charId").or_else(|| b.text("id"))?.into(),
            ))
        })?;
        // 2DEAD4C/68 → 99D1F58/99D2108: Convert.ToString and ToBoolean, not Blackboard.Truth.
        let loop_idle = match b.get("looporidle") {
            None => Arc::default(),
            Some(BlackboardValue::String(key)) => key.as_str().into(),
            Some(BlackboardValue::Number(n)) => n.to_string().into(),
        };
        let no_idle = match b.get("noIdleWhenFinish") {
            None => false,
            Some(BlackboardValue::Number(n)) => *n != 0.,
            // Boolean.TryParse 917B470, TrimWhiteSpaceAndNull 917B820.
            Some(BlackboardValue::String(s)) => s
                .trim_matches(|c: char| c.is_whitespace() || c == '\0')
                .to_ascii_lowercase()
                .parse()
                .ok()?,
        };
        let speed = b.number("speed").unwrap_or(1.);
        (speed > 0.).then_some(Command::Animation(
            who,
            Arc::new(AnimBundle {
                key: b.text("anim")?.into(),
                loop_idle,
                no_idle,
                speed,
                direction: direction(b)?,
            }),
        ))
    }),
];
pub(crate) type Presentation = BTreeMap<String, Vec<(u32, Command)>>;
impl StoryState {
    pub(super) fn commands(
        &self,
        log: &Log,
        file: &std::path::Path,
        data: &GameData,
        p: &super::PrefabData,
        effects: &mut super::effects::Effects,
    ) -> Result<Presentation> {
        let mut out = Presentation::new();
        for (key, events) in &self.playback {
            let mut rows = Vec::new();
            for (at, name, board) in events {
                let field = format!("playback.{key}.{name}");
                let read = COMMANDS
                    .iter()
                    .find(|(k, _)| name.eq_ignore_ascii_case(k))
                    .ok_or_else(|| {
                        log.refuse(
                            file,
                            &field,
                            Levels("require a registered playback command"),
                        )
                    })?
                    .1;
                let mut cmd = read(board).ok_or_else(|| {
                    let reason = if name.eq_ignore_ascii_case("playanim") {
                        "require actor, anim, valid dir, positive speed and boolean noIdleWhenFinish"
                    } else {
                        "require the command's typed parameters"
                    };
                    log.refuse(file, &field, Data(reason))
                })?;
                if let Command::Actions(k, _, list) = &mut cmd {
                    let value = self.action_commands.get(k).ok_or_else(|| {
                        log.refuse(
                            file,
                            format!("actionCommands.{k}"),
                            Levels("require the dialogue action array"),
                        )
                    })?;
                    *list = effects.actions(
                        data,
                        p,
                        crate::read::Field::root(log, file, value),
                        &self.action_board,
                    )?;
                }
                if rows
                    .last()
                    .is_some_and(|(prev, cmd)| prev > at || matches!(cmd, Command::End))
                {
                    return Err(log.refuse(
                        file,
                        field,
                        Data("require ordered commands before the completion event"),
                    ));
                }
                rows.push((*at, cmd));
            }
            if !matches!(rows.last(), Some((_, Command::End))) {
                return Err(log.refuse(
                    file,
                    format!("playback.{key}"),
                    Levels("require an observed completion frame"),
                ));
            }
            out.insert(key.clone(), rows);
        }
        Ok(out)
    }
}
#[derive(Clone)]
pub(crate) struct Opera {
    pub key: String,
    pub duration: f32,
    pub nodes: Vec<(f32, OperaOp)>,
}
#[derive(Clone)]
pub(crate) enum OperaTarget {
    Area(Grid, Grid),
    Key(String),
}
#[derive(Clone)]
pub(crate) enum OperaOp {
    Buff(OperaTarget, crate::entity::AbilityBuff),
    Spawn(bool),
    Pause(String, bool),
    Trigger(String),
    Kill(BattleSide, Option<i32>, bool),
    Withdraw([bool; 3], bool, Option<f32>),
    Tile(Grid, Grid, Option<i32>),
}
fn point(o: &mut Object<'_>, k: &str) -> Result<Grid> {
    let mut v = o.get(k)?.object()?;
    let g = Grid {
        row: v.int("x")?,
        col: v.int("y")?,
    };
    v.close();
    Ok(g)
}
type BuffReader<'a> = dyn FnMut(&mut Object<'_>) -> Result<crate::entity::AbilityBuff> + 'a;
type NodeReader = fn(&mut Object<'_>, &mut BuffReader<'_>) -> Result<OperaOp>;
const VISUAL_OPERA: &[&str] = &[
    "CameraShake",
    "MoveCamera",
    "ColorGrading",
    "GlobalAudio",
    "PlayAudio",
    "PlayEffect",
    "PlayScreenEffect",
    "PlayCameraEffect",
    "PlayMapEffect",
    "FinishHoldEffectIfExist",
    "FinishTileHoldEffect",
    "Act46SideCreateOrCleanMapEffect",
];
const OPERA_NODES: &[(&str, NodeReader)] = &[
    ("CreateBuffInArea", |o, buff| {
        Ok(OperaOp::Buff(
            OperaTarget::Area(point(o, "_min")?, point(o, "_max")?),
            buff(o)?,
        ))
    }),
    ("CreateBuffToCertainId", |o, buff| {
        Ok(OperaOp::Buff(
            OperaTarget::Key(o.string("_id")?.into()),
            buff(o)?,
        ))
    }),
    ("SetSpawnEnemyAllowance", |o, _| {
        Ok(OperaOp::Spawn(o.truth("_isEnableSpawnEnemy")?))
    }),
    ("TriggerEnvSystemOpera", |o, _| {
        Ok(OperaOp::Trigger(o.string("_envKey")?.into()))
    }),
    ("PauseGame", |o, _| {
        Ok(OperaOp::Pause(
            o.string("_pauseKey")?.into(),
            o.truth("_isPause")?,
        ))
    }),
    ("KillAllNeutral", |_, _| {
        Ok(OperaOp::Kill(BattleSide::Neutral, None, false))
    }),
    ("KillAllEnemy", |o, _| {
        Ok(OperaOp::Kill(
            BattleSide::Enemy,
            o.truth("_checkEnemyLevelMask")?
                .then_some(o.int("_enemyLevelMask")?),
            o.truth("_finishCurrentWave")?,
        ))
    }),
    ("KillAllCharacter", |o, _| {
        let ratio = if o.truth("_respawnTimeDecByRatio")? {
            Some(o.float("_respawnTimeDecRatio")?)
        } else {
            o.ignore(Unused::Native, &["_respawnTimeDecRatio"]);
            None
        };
        Ok(OperaOp::Withdraw(
            [
                o.truth("_killTrap")?,
                o.truth("_killToken")?,
                o.truth("_killCharacter")?,
            ],
            o.truth("_forceWithdraw")?,
            ratio,
        ))
    }),
    ("RewriteTileOptionsInArea", |o, _| {
        Ok(OperaOp::Tile(
            point(o, "_min")?,
            point(o, "_max")?,
            (!o.truth("_restoreOptions")?).then_some(o.int("_buildableType")?),
        ))
    }),
];
pub(super) fn read_opera(
    data: &GameData,
    p: &super::PrefabData,
    f: Field<'_>,
    effects: &mut super::effects::Effects,
) -> Result<Vec<Opera>> {
    let key = f.string()?;
    f.require(
        !key.is_empty() && !key.contains(['/', '\\', '\0']) && !matches!(key, "." | ".."),
        Data("require one asset key"),
    )?;
    let path = p
        .manifest
        .with_file_name("opera")
        .join(format!("{}.json", key.to_lowercase()));
    let value = f.log.json(&path)?;
    let mut o = Field::root(f.log, &path, &value).object()?;
    let list = every(o.get("_commands")?.indexed()?.map(|entry| {
        let mut item = entry.object()?;
        let key = item.string("key")?.to_owned();
        let duration = item.float("duration")?;
        let nodes = every(
            item.get("operaNodes")?
                .indexed()?
                .filter(|x| !x.value.is_null())
                .map(|x| {
                    let mut node = x.object()?;
                    let ty = node.get("$type")?;
                    let class = ty.string()?.rsplit('.').next().unwrap();
                    if VISUAL_OPERA.contains(&class) {
                        return Ok(None);
                    }
                    let reader = crate::parts::find(OPERA_NODES, class)
                        .ok_or_else(|| ty.unregistered(class))?;
                    let delay = node.float("_preDelay")?;
                    let op = reader(&mut node, &mut |o| {
                        let mut raw = o.get("_buff")?.object()?;
                        let request = crate::parts::buff::request(&mut raw, |_, _| {})?;
                        raw.close();
                        let user = crate::parts::node::User {
                            log: f.log,
                            file: &path,
                            path: &o.field.path,
                        };
                        let mut buffs =
                            effects.compile(data, p, user, &Board::default(), &[request], o)?;
                        Ok(crate::entity::AbilityBuff {
                            data: buffs.remove(0),
                            board: Default::default(),
                        })
                    })?;
                    node.close();
                    Ok(Some((delay, op)))
                }),
        )?;
        item.close();
        Ok(Opera {
            key,
            duration,
            nodes: nodes.into_iter().flatten().collect(),
        })
    }));
    o.close();
    list
}
