//! Rewrites the reference directory from the accepted native probe runs.
//!
//! usage: extract <raw root> <reference dir>
//!        extract --batch <run dir> <new trace dir>
//!
//! `<raw root>/<run>/probe/events.jsonl` holds one JSON array per line. Control rows start
//! with a string tag; numbered rows are `[seq, battle, frame, phase, kind, payload...]`, with
//! phase `"pre"` before the first tick. Every record takes the frame and phase of the native
//! row it is sampled at, and records follow the row sequence.

use arknights_sim::engine::{BattleController, Fp, GameResult, Panel, Phase, SchedulerCounts};
use arknights_sim::stage::{GameData, GridPosition, Input, Member, Module, Operation};
use arknights_sim::trace::{Event, Header, Record, Trace};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt::Display;
use std::fs;
use std::io::{BufRead, BufReader};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Accepted native battles: raw run, its first accepted battle and the stage of each from there on.
/// A reference is named `<run>.<battle>.<stage>.trace`.
const RUNS: &[(&str, usize, &[&str])] = &[
    ("08-g", 0, &["wk_melee_1"]),
    ("19-sB", 0, &["main_00-02", "main_00-05", "main_01-09"]),
    ("17-sA", 0, &["main_00-01", "main_00-01", "main_00-09"]),
    ("09-r0-rtA", 0, &["main_00-01"]),
    ("10-r0-rtB", 0, &["main_04-02"]),
    (
        "11-r0-rtC",
        0,
        &["main_00-10", "main_00-09", "wk_armor_1", "wk_melee_1"],
    ),
    ("13-r0-rxA", 0, &["main_00-02"]),
    ("14-r0-rxB", 0, &["main_00-04", "main_00-05", "main_01-01"]),
    (
        "15-r0-rxC",
        0,
        &["main_01-09", "main_02-01", "main_06-01", "wk_armor_2"],
    ),
    ("57-refs", 0, &["main_01-01", "main_04-02"]),
    ("70-p54", 0, &["main_00-01"]),
    ("71-p54c", 0, &["main_00-01"]),
    // Its battles before are of operators that prefab_data does not have.
    ("80-p55", 2, &["main_01-01"]),
    (
        "92-p56a",
        0,
        &[
            "wk_armor_2",
            "wk_armor_2",
            "wk_armor_2",
            "main_01-01",
            "main_01-01",
            "wk_armor_3",
        ],
    ),
    (
        "93-p56b",
        0,
        &[
            "main_01-01",
            "main_00-04",
            "main_04-02",
            "main_01-01",
            "main_01-01",
        ],
    ),
    (
        "94-p56c",
        0,
        &[
            "main_04-02",
            "wk_armor_2",
            "wk_armor_2",
            "main_02-01",
            "wk_armor_2",
        ],
    ),
    (
        "95-p56d",
        0,
        &[
            "main_04-02",
            "main_04-02",
            "main_04-02",
            "main_01-01",
            "wk_armor_3",
            "main_01-01",
        ],
    ),
    ("96-p56e", 0, &["main_04-02", "main_01-01"]),
    ("100-p57-c", 0, &["main_01-01"]),
    ("100-p57-t", 0, &["main_01-01"]),
    ("100-p57-full", 0, &["main_01-01"]),
    ("100-p57-dead", 0, &["main_02-01"]),
    ("100-p57-k", 0, &["main_02-01"]),
];

/// No references: the simulator does not have the order in which an aura of them enters two operators
/// in one step. They go to the directory `contact_order` beside that of the references.
const REORDERED: [&str; 3] = [
    "93-p56b.3.main_01-01.trace",
    "94-p56c.3.main_02-01.trace",
    "100-p57-k.0.main_02-01.trace",
];

// The declaration order is also the validation order.
macro_rules! unit_kinds {
    ($($kind:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        enum UnitKind { $($kind),+ }
        const UNIT_ROWS: &[(&str, UnitKind)] = &[$(($name, UnitKind::$kind)),+];
    };
}
unit_kinds! {
    Anim => "anim",
    Launch => "launch",
    Fly => "fly",
    ProjReached => "projReached",
    Impact => "impact",
    ProjStop => "projStop",
    ProjRecycle => "projRecycle",
    Search => "search",
    Block => "block",
    Unblock => "unblock",
    UnblockAll => "unblockAll",
    Cast => "cast",
    CastEnd => "castEnd",
    AnimEvent => "animEvent",
    Effect => "effect",
    Damage => "damage",
    Recover => "recover54",
    HpZero => "hpZero",
    Init => "init",
    BornPanel => "bornPanel",
    Cost => "cost",
    CostMod => "costMod",
    Preset => "preset",
    State => "state",
    CharFinish => "charFinish",
    CharRecycle => "charRecycle",
}

const KINDS: &[&str] = &[
    "card",
    "deploy",
    "begin",
    "end",
    "tickEnd",
    "StartGame",
    "conditions",
    "dialogWave",
    "switches",
    "FinishGame",
    "allocate",
    "routeIndex",
    "CreateEnemy",
    "foot",
    "spawnOut",
    "iterOut",
    "sample",
    "FinishMe",
    "OnFinish",
    "SetLifePoint",
    "lifeOut",
    "OnRecycle",
    "_OnEnemyRecycled",
    "wave",
    "post",
    "dispatchAction",
    "castSlot",
    "abilityIn",
    "sp52",
    "add54",
    "mark54",
    "buff56",
    "node56",
    "list57",
    "node57",
    "gate57",
    "return57",
    "child57",
    "childOut57",
    "replace55",
    "hpIn56",
    "hpOut56",
    "rng",
    "spotStun",
    "inject54",
];

/// What the probe did to a battle. No header describes it, so no simulator can repeat it.
const INTERVENTIONS: [&str; 2] = ["spotStun", "inject54"];

/// Kinds whose first payload field is the object's uid. A row sampled after the object was
/// recycled reads uid 0 and observes nothing.
const UID_KINDS: &[&str] = &[
    "anim",
    "fly",
    "projReached",
    "impact",
    "projStop",
    "projRecycle",
    "allocate",
    "CreateEnemy",
    "foot",
    "spawnOut",
    "sample",
    "FinishMe",
    "OnFinish",
    "OnRecycle",
];

/// The `_DoSpawn` resume right after `spawnOut` has appended the enemy to both lists.
const SPAWN_DELTA: [i64; 9] = [1, 1, 0, 0, 0, 0, 0, 0, 0];

struct Row(Vec<Value>);

impl Row {
    fn seq(&self) -> u64 {
        self.0[0]
            .as_u64()
            .expect("read_run checked the sequence number")
    }

    fn frame(&self) -> u32 {
        self.num(2).expect("read_run checked the frame")
    }

    fn kind(&self) -> &str {
        self.0[4].as_str().expect("read_run checked the kind")
    }

    fn error(&self, message: impl Display) -> Box<dyn Error> {
        format!("seq {} {}: {message}", self.seq(), self.kind()).into()
    }

    fn check(&self, ok: bool, message: impl Display) -> Result<()> {
        if ok { Ok(()) } else { Err(self.error(message)) }
    }

    fn get(&self, i: usize) -> Result<&Value> {
        self.0
            .get(i)
            .ok_or_else(|| self.error(format_args!("missing field {i}")))
    }

    fn slice(&self, range: Range<usize>) -> Result<Value> {
        let fields = self
            .0
            .get(range.clone())
            .ok_or_else(|| self.error(format_args!("missing fields {range:?}")))?;
        Ok(Value::Array(fields.to_vec()))
    }

    fn num<T: TryFrom<i64>>(&self, i: usize) -> Result<T> {
        self.get(i)?
            .as_i64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| self.error(format_args!("field {i}: expected an integer in range")))
    }

    fn str(&self, i: usize) -> Result<&str> {
        self.get(i)?
            .as_str()
            .ok_or_else(|| self.error(format_args!("field {i}: expected a string")))
    }

    /// Two binary32 words, x then y.
    fn words(&self, i: usize) -> Result<(u32, u32)> {
        let pair = self.get(i)?.as_array().map(Vec::as_slice);
        let word = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        match pair {
            Some([x, y]) => word(x).zip(word(y)),
            _ => None,
        }
        .ok_or_else(|| self.error(format_args!("field {i}: expected two u32 words")))
    }

    fn nine(&self, i: usize) -> Result<[i64; 9]> {
        let values = self.get(i)?.as_array();
        let ints = values.and_then(|v| v.iter().map(Value::as_i64).collect::<Option<Vec<_>>>());
        ints.and_then(|v| v.try_into().ok())
            .ok_or_else(|| self.error(format_args!("field {i}: expected nine integers")))
    }

    /// The life point of side 0, the only side, from `[_, [[side, value]]]`.
    fn life(&self, i: usize) -> Result<i32> {
        let sides = self.get(i)?.get(1).and_then(Value::as_array);
        match sides.map(Vec::as_slice) {
            Some([pair]) if pair[0] == 0 => pair[1].as_i64().and_then(|n| i32::try_from(n).ok()),
            _ => None,
        }
        .ok_or_else(|| self.error(format_args!("field {i}: expected the life of side 0 only")))
    }

    /// `"pre"` exists only before the first tick; tick phases are numbered like the trace.
    fn phase(&self) -> Result<Option<Phase>> {
        match &self.0[3] {
            Value::String(s) if s == "pre" && self.frame() == 0 => Ok(None),
            phase => phase
                .as_u64()
                .and_then(|n| Phase::ALL.get(usize::try_from(n).ok()?.checked_sub(1)?))
                .map(|&phase| Some(phase))
                .ok_or_else(|| self.error(format_args!("phase {phase} at F{}", self.frame()))),
        }
    }

    fn at(&self) -> (u32, &Value) {
        (self.frame(), &self.0[3])
    }

    fn record(&self, event: Event) -> Result<(u64, Record)> {
        Ok((
            self.seq(),
            Record {
                frame: self.frame(),
                phase: self.phase()?,
                event,
            },
        ))
    }
}

struct Battle {
    stage: String,
    rows: HashMap<&'static str, Vec<Row>>,
    spawn_returns: Vec<Row>,
    ticks: usize,
    /// The UID of the last buff before its StartGame: Buff counts them over all battles of a run
    /// (27440F4), and the operators that loading makes have their passives too.
    buffs: u32,
    result: Option<Vec<Value>>,
}

impl Battle {
    fn rows(&self, kind: &str) -> &[Row] {
        self.rows.get(kind).map_or(&[], Vec::as_slice)
    }

    // FinishGame can run in phase 3, before the final tick's late animation events.
    fn battle_window(&self, start: &Row, finish: &Row) -> Result<Range<u64>> {
        let end = self.one("end")?;
        let mut ticks = self
            .rows("tickEnd")
            .iter()
            .filter(|r| r.frame() == finish.frame());
        let (Some(last), None) = (ticks.next(), ticks.next()) else {
            return Err(finish.error("expected one tickEnd on the final frame"));
        };
        end.check(
            end.frame() == finish.frame() && finish.seq() < last.seq() && last.seq() < end.seq(),
            "expected FinishGame, tickEnd and end in order on the final frame",
        )?;
        Ok(start.seq() + 1..last.seq())
    }

    /// The native nine-slot scheduler counts in the last field, projected to indices 0,1,3,4,5.
    fn counts(&self, row: &Row) -> Result<SchedulerCounts> {
        let c = row.nine(row.0.len() - 1)?;
        // 2A36748-2A367F8: the exit of a harmful summoned enemy raises validMissed alone.
        let finishes = self.rows("OnFinish").iter();
        let summoned = finishes
            .take_while(|finish| finish.seq() < row.seq())
            .filter(|finish| finish.0.get(6) == Some(&json!(1)) && self.harmful_summon(finish))
            .count() as i64;
        row.check(
            c[2] == 0 && c[6].checked_add(c[7]) == c[5].checked_add(summoned),
            format_args!(
                "counts {c:?}: expected block = 0 and killed + validMissed = finished + {summoned} summoned"
            ),
        )?;
        let slot = |i: usize| {
            u32::try_from(c[i]).map_err(|_| row.error(format_args!("counts {c:?}: slot {i}")))
        };
        Ok(SchedulerCounts {
            wave_enemies: slot(0)? as usize,
            final_enemies: slot(1)? as usize,
            spawned_enemies_cnt: slot(3)?,
            spawned_waves_cnt: slot(4)?,
            finished_enemies_cnt: slot(5)?,
        })
    }

    /// EnemyOptions of the unit of this row: isSummon, and not unharmful.
    fn harmful_summon(&self, row: &Row) -> bool {
        let mut created = self.rows("CreateEnemy").iter();
        created
            .find(|create| create.0.get(5) == row.0.get(5))
            .and_then(|create| create.0.get(12))
            .is_some_and(|options| options[0] == 0 && options[5] == 1)
    }

    fn one(&self, kind: &str) -> Result<&Row> {
        match self.rows(kind) {
            [row] => Ok(row),
            rows => Err(format!("expected one {kind} row, got {}", rows.len()).into()),
        }
    }
}

/// _DoSpawn 2A3C8AC-8EC and 2A3CAF4 put an enemy in the list of the wave if its action does not opt out and,
/// on an extra route, only if that forces it in. Every action of a branch that can be this one must agree.
fn spawn_delta(b: &Battle, out: &Row) -> Result<[i64; 9]> {
    let created = b.rows("CreateEnemy").iter().rev();
    let mut created = created.filter(|row| row.0.get(7) == Some(&json!(5)));
    let mut routes = b.rows("routeIndex").iter();
    let Some(create) = created.find(|row| row.0.get(5) == out.0.get(5)) else {
        return Ok(SPAWN_DELTA);
    };
    let Some(route) = routes.find(|row| row.0.get(5) == create.0.get(8)) else {
        return Ok(SPAWN_DELTA);
    };
    if *route.get(6)? == json!(false) {
        return Ok(SPAWN_DELTA);
    }
    let (key, index) = (create.get(6)?, route.get(7)?);
    let level = level(b.one("StartGame")?)?;
    let branches = level["branches"].as_object().into_iter().flatten();
    let list = |value: &Value, field: &str| value[field].as_array().cloned().unwrap_or_default();
    let actions = branches.flat_map(|(_, branch)| list(branch, "phases"));
    let actions = actions.flat_map(|phase| list(&phase, "actions"));
    // ActionType SPAWN.
    let actions: Vec<_> = actions
        .filter(|a| a["actionType"] == 0 && a["key"] == *key && a["routeIndex"] == *index)
        .collect();
    route.check(
        *route.get(6)? == json!(true)
            && !actions.is_empty()
            && actions.iter().all(|a| a["forceBlockWaveInBranch"] == false),
        format_args!(
            "expected an action of a branch with {key} on route {index}, none forced into the wave"
        ),
    )?;
    Ok([0, 1, 0, 0, 0, 0, 0, 0, 0])
}

/// The classes of `allocate` that the scheduler makes for an enemy.
const ENEMIES: [&str; 2] = ["Enemy", "PropLikeEnemy"];
/// The coroutine of an enemy that another one summons, and where its two draws of the position
/// (2A3E7D0, 2A3E950) return to. Those stand between its `spawnOut` and its end.
const SUMMONS: &str = "SpawnSummonedEnemyTrackedInGameMode";
const SUMMON_OFFSET: [u32; 2] = [0x2a3e7d4, 0x2a3e954];
/// Where the draw of the delay returns to SummonEnemiesFollowMyRoute (32AEC34), which starts it.
const SUMMON_DELAY: u32 = 0x32aec38;

/// Whether BattleRandomWrapper.Range has drawn this number of randomImp for that caller.
fn drawn_for(row: &Row, at: u32) -> bool {
    row.kind() == "rng"
        && row.0.get(5) == Some(&json!(0))
        && row.0.get(10) == Some(&json!([format!("Range:{at}")]))
}

fn is_summon(row: &Row, states: [i64; 3]) -> bool {
    row.kind() == "iterOut"
        && row.0.get(7) == Some(&json!(SUMMONS))
        && row.0.get(8..11) == Some(&states.map(|state| json!(state))[..])
}

fn spawn_return(before: &Row, row: &Row, expected: [i64; 9]) -> Result<()> {
    let resumes = is_spawn_return(row)
        && row.seq() == before.seq() + 1
        && row.slice(9..12)? == json!([2, 1, "WaitForFixedUpdate"]);
    let summoned = is_summon(row, [1, -1, 0]) && row.seq() == before.seq() + 5;
    row.check(
        (resumes || summoned) && row.0[1..4] == before.0[1..4],
        format_args!(
            "expected the _DoSpawn resume 0 -> 2, return 1, WaitForFixedUpdate right after spawnOut seq {} in its battle, frame and phase",
            before.seq()
        ),
    )?;
    let (after, before) = (row.nine(row.0.len() - 1)?, before.nine(before.0.len() - 1)?);
    let mut delta = [0; 9];
    for (i, slot) in delta.iter_mut().enumerate() {
        *slot = after[i].checked_sub(before[i]).ok_or_else(|| {
            row.error(format_args!(
                "counts slot {i}: delta overflow, expected an i64"
            ))
        })?;
    }
    row.check(
        delta == expected,
        format_args!("counts - spawnOut counts = {delta:?}, expected {expected:?}"),
    )?;
    Ok(())
}

fn is_spawn_return(row: &Row) -> bool {
    row.kind() == "iterOut"
        && row.0.get(7) == Some(&json!("_DoSpawn"))
        && row.0.get(8) == Some(&json!(0))
}

fn read_run(reader: impl BufRead, first: usize, stages: &[&str]) -> Result<Vec<Result<Battle>>> {
    let mut battles: Vec<_> = stages
        .iter()
        .map(|&stage| {
            Ok(Battle {
                stage: stage.into(),
                rows: HashMap::new(),
                spawn_returns: Vec::new(),
                ticks: 0,
                buffs: 0,
                result: None,
            })
        })
        .collect();
    let mut buffs = 0;
    let mut seq = 0;
    let mut spawn_out: Option<(usize, Row)> = None;
    for (n, line) in reader.lines().enumerate() {
        let fields: Vec<Value> = serde_json::from_str(&line?)
            .map_err(|e| format!("line {}: expected a JSON array: {e}", n + 1))?;
        if let Some(Value::String(tag)) = fields.first() {
            if tag == "result" {
                let battle = fields.get(1).and_then(Value::as_u64);
                let battle = battle.and_then(|i| usize::try_from(i).ok());
                let battle =
                    battle.ok_or_else(|| format!("line {}: result of no battle", n + 1))?;
                let listed = battle.checked_sub(first);
                let Some(slot) = listed.and_then(|i| battles.get_mut(i)) else {
                    continue;
                };
                if slot
                    .as_mut()
                    .is_ok_and(|b| b.result.replace(fields).is_some())
                {
                    *slot = Err(format!("line {}: second result of one battle", n + 1).into());
                }
            }
            continue;
        }
        seq += 1;
        let valid = fields.len() > 4
            && fields[0].as_u64() == Some(seq)
            && fields[2].as_u64().is_some_and(|f| u32::try_from(f).is_ok())
            && fields[4].is_string();
        if !valid {
            return Err(format!(
                "line {}: expected [{seq}, battle, u32 frame, phase, kind, ...]",
                n + 1
            )
            .into());
        }
        let row = Row(fields);
        // Instant buffs only have mark54. A later mark can refer to an older buff.
        if matches!(row.kind(), "add54" | "mark54") {
            buffs = buffs.max(row.num::<u32>(5)?);
        }
        let listed = row.num::<usize>(1)?.checked_sub(first);
        let offset = SUMMON_OFFSET.iter().any(|&at| drawn_for(&row, at));
        if let Some((i, before)) = spawn_out.take_if(|_| !offset) {
            let expected = battles[i]
                .as_ref()
                .map_or(Ok(SPAWN_DELTA), |battle| spawn_delta(battle, &before));
            if let Err(e) = expected.and_then(|delta| spawn_return(&before, &row, delta)) {
                battles[i] = Err(e);
            }
            if listed == Some(i) {
                if let Ok(battle) = &mut battles[i] {
                    battle.spawn_returns.push(row);
                }
                continue;
            }
        }
        let Some(i) = listed.filter(|&i| i < battles.len()) else {
            continue;
        };
        let Ok(battle) = &mut battles[i] else {
            continue;
        };
        let kind = row.kind();
        if is_spawn_return(&row) {
            battles[i] = Err(row.error("_DoSpawn resume without a preceding spawnOut"));
            continue;
        }
        if kind == "tick" {
            if row.0.get(5..7) != Some(&[json!(1), json!(1)][..]) {
                battles[i] = Err(row.error("manual depth and deterministic must both be 1"));
                continue;
            }
            battle.ticks += 1;
        }
        if kind == "StartGame" {
            battle.buffs = buffs;
        }
        if kind == "spawnOut" {
            spawn_out = Some((i, Row(row.0.clone())));
        }
        let Some(kind) = KINDS
            .iter()
            .copied()
            .chain(UNIT_ROWS.iter().map(|&(name, _)| name))
            .find(|&k| k == kind)
        else {
            continue;
        };
        if UID_KINDS.contains(&kind) && row.0.get(5) == Some(&json!(0)) {
            continue;
        }
        battle.rows.entry(kind).or_default().push(row);
    }
    if let Some((i, before)) = spawn_out {
        battles[i] = Err(before.error("spawnOut is the last row"));
    }
    Ok(battles)
}

struct Spawn {
    frame: u32,
    key: String,
    /// None for a runtime route, which only a summoned enemy has.
    route_index: Option<usize>,
    position: (u32, u32),
    /// EnemyOptions.unharmful, the first of them.
    unharmful: bool,
}

// Deck generation visits the whole squad twice (27850A0), whether or not a member is deployed.
fn inputs(b: &Battle, case: &Value, task: &Value) -> Result<Input> {
    static DATA: LazyLock<std::result::Result<GameData, arknights_sim::stage::LoadError>> =
        LazyLock::new(|| GameData::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data")));
    let data = DATA.as_ref().map_err(Clone::clone)?;
    let mut pairs = Vec::new();
    let mut input = Input::default();
    let troop: Value =
        serde_json::from_str(task["task_data"]["troop"].as_str().ok_or("missing troop")?)?;
    for o in case["operations"].as_array().ok_or("missing operations")? {
        input.operations.push(Operation {
            stamp: serde_json::from_value(o["word"].clone())?,
            op: serde_json::from_value(o["op"].clone())?,
            card: serde_json::from_value(o["uniqueId"].clone())?,
            tile: GridPosition {
                row: serde_json::from_value(o["row"].clone())?,
                col: serde_json::from_value(o["col"].clone())?,
            },
            direction: serde_json::from_value(o["direction"].clone())?,
        });
    }
    for m in case["squad"].as_array().ok_or("missing squad")? {
        let id: u32 = serde_json::from_value(m["charInstId"].clone())?;
        if id == 0 || id >= 1 << 20 {
            return Err(format!("member {id} needs the original slot conversion").into());
        }
        let card = id | 0x80000000;
        let ch = &troop["chars"][id.to_string()];
        if ch["instId"] != id
            || ch["level"] != m["level"]
            || ch["potentialRank"] != m["potentialRank"]
            || ch["evolvePhase"] != m["phase"]
        {
            return Err(format!("member {id} differs between squad and troop").into());
        }
        let module = match m["uniequipId"].as_str().ok_or("missing uniequipId")? {
            "" => None,
            module if ch["equip"][module]["level"] != m["uniequipLevel"] => {
                return Err(
                    format!("module of member {id} differs between squad and troop").into(),
                );
            }
            module => Some(Module {
                id: module.into(),
                level: serde_json::from_value(m["uniequipLevel"].clone())?,
            }),
        };
        let member = Member {
            card,
            character: serde_json::from_value(ch["charId"].clone())?,
            level: serde_json::from_value(m["level"].clone())?,
            phase: serde_json::from_value(m["phase"].clone())?,
            potential: serde_json::from_value(m["potentialRank"].clone())?,
            skill: serde_json::from_value(m["skillIndex"].clone())?,
            skill_level: serde_json::from_value(m["skillLvl"].clone())?,
            favor: serde_json::from_value(ch["favorPoint"].clone())?,
            module,
        };
        if input.squad.len() >= 12
            || input
                .squad
                .iter()
                .any(|other| other.card == card || other.character == member.character)
        {
            return Err(
                format!("member {id}: expected at most 12 distinct operators and cards").into(),
            );
        }
        if let Some(token) = data.replay_token_card(&member, m["skillId"].as_str())? {
            let slot = usize::try_from(member.skill)
                .ok()
                .and_then(|i| ch["skills"].get(i))
                .ok_or_else(|| format!("member {id}: missing paired operator skill"))?;
            let base: u8 = serde_json::from_value(ch["mainSkillLvl"].clone())?;
            let mastery: u8 = serde_json::from_value(slot["specializeLevel"].clone())?;
            if m["isAssistChar"] != false
                || !m["tmplId"].is_null()
                || !m["skinId"].is_string()
                || m["skinId"] != ch["skin"]
                || slot["skillId"] != m["skillId"]
                || slot["unlock"] != true
                || !(1..=7).contains(&base)
                || mastery > 3
                || i32::from(base) + i32::from(mastery) != member.skill_level
            {
                return Err(format!(
                    "member {id}: expected a paired operator and its unlocked skill in troop"
                )
                .into());
            }
            pairs.push(token);
        }
        input.squad.push(member);
    }
    for op in case["operations"].as_array().unwrap() {
        if !input
            .squad
            .iter()
            .any(|m| op["uniqueId"] == m.card && op["charId"] == m.character)
        {
            return Err("operation signature not in squad".into());
        }
    }
    check_cards(b, &input, &pairs)?;
    Ok(input)
}

fn level(start: &Row) -> Result<Value> {
    let name = format!("{}.json", start.str(5)?.to_lowercase());
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/levels");
    let text = fs::read_to_string(path.join(&name)).map_err(|e| format!("{name}: {e}"))?;
    Ok(serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?)
}

/// How many token cards the level brings. _GetUniqueIdByPlayerId (2BDC26C) numbers them from 1, for they are
/// of no player instance, unless the level has other cards of that kind.
fn level_tokens(start: &Row) -> Result<usize> {
    let level = level(start)?;
    let count = |kind: &str| level["predefines"][kind].as_array().map_or(0, Vec::len);
    start.check(
        ["characterCards", "characterInsts", "tokenInsts"].map(count) == [0; 3],
        "expected no preset but token cards in the level",
    )?;
    Ok(count("tokenCards"))
}

// 27850A0 / 2785140: one opening transition per operator, then per token in host order.
// A token is not another squad member. No later use of that card is projected here.
fn check_cards(b: &Battle, input: &Input, pairs: &[u32]) -> Result<()> {
    let start = b.one("StartGame")?;
    // The simulator writes the cards of the level itself, so that a missing row differs from it.
    let tokens =
        |row: &&Row| row.seq() < start.seq() && row.num(5).is_ok_and(|id: u32| id < 1 << 20);
    let tokens = b.rows("card").iter().filter(tokens).count() as u32;
    if tokens > 0 {
        let listed = level_tokens(start)?;
        let message = format!("{tokens} cards of the level, expected {listed}");
        start.check(tokens as usize == listed, message)?;
    }
    let mut opening = input
        .squad
        .iter()
        .map(|m| m.card)
        .chain(pairs.iter().copied())
        .chain(1..=tokens);
    for row in b.rows("card") {
        let id = row.num::<u32>(5)?;
        if row.seq() < start.seq() {
            row.check(
                opening.next() == Some(id),
                format_args!("unexpected opening card {id}"),
            )?;
            row.check(
                row.phase()?.is_none()
                    && row.num::<u8>(6)? == 0
                    && row.num::<u8>(7)? == 1
                    && row.num::<u32>(9)? == 0,
                "expected the initial ready transition",
            )?;
            if pairs.contains(&id) || id <= tokens {
                let Some([period, remaining]) = row.get(8)?.as_array().map(Vec::as_slice) else {
                    return Err(row.error("expected an opening token timer"));
                };
                row.check(
                    row.0.len() == 10
                        && remaining == "0"
                        && period
                            .as_str()
                            .is_some_and(|s| s.parse::<i64>().is_ok_and(|v| v >= 0)),
                    "expected an opening token timer",
                )?;
            }
        } else {
            row.check(
                input.squad.iter().any(|m| m.card == id),
                "card outside the representable squad",
            )?;
        }
    }
    if let Some(id) = opening.next() {
        return Err(start.error(format_args!("missing opening card {id}")));
    }
    for row in b.rows("deploy") {
        let id = row.num::<u32>(5)?;
        let member = input
            .squad
            .iter()
            .find(|m| m.card == id)
            .ok_or_else(|| row.error("deployment outside the squad"))?;
        let uid = row.num::<u32>(10)?;
        let mut presets = b
            .rows("preset")
            .iter()
            .filter(|p| p.0.get(5).is_some_and(|id| id == uid));
        let Some(preset) = presets.next() else {
            return Err(row.error("missing deployment preset"));
        };
        row.check(
            uid != 0
                && presets.next().is_none()
                && preset.seq() < row.seq()
                && preset.at() == row.at()
                && row.str(11)? == "Character"
                && preset.str(6)? == "Character"
                && preset.str(7)? == member.character,
            "deployment does not match the squad member",
        )?;
    }
    Ok(())
}

fn slots(row: &Row, index: usize) -> Result<Box<Panel>> {
    let values = row
        .get(index)?
        .as_array()
        .filter(|v| v.len() == Panel::LEN)
        .ok_or_else(|| row.error("expected 38 panel slots"))?;
    let mut panel = Panel([0; Panel::LEN]);
    for (out, v) in panel.0.iter_mut().zip(values) {
        *out = v
            .as_str()
            .ok_or_else(|| row.error("expected raw slot"))?
            .parse()?;
    }
    Ok(Box::new(panel))
}

type Records = Vec<(u64, Record)>;

fn header(b: &Battle, input: Input) -> Result<(Header, &Row, &Row, GameResult)> {
    let result = b.result.as_ref().ok_or("missing result row")?;
    let frames = result.get(6).and_then(Value::as_u64);
    let manual = result.get(2..4) == Some(&[json!(b.stage), json!("manual")][..])
        && result.last() == Some(&json!(false))
        && b.ticks > 0
        && frames == u64::try_from(b.ticks).ok();
    if !manual {
        return Err(format!(
            "expected a successful manual result over {} ticks: {result:?}",
            b.ticks
        )
        .into());
    }
    let begin = b.one("begin")?;
    begin.check(begin.str(5)? == b.stage, "begun stage differs")?;
    let start = b.one("StartGame")?;
    let counter: u32 = start.num(9)?;
    let seed: i32 = start.num(12)?;
    start.check(
        start.num::<i64>(6)? == 1 && start.slice(15..18)? == json!([1, 1, 1]),
        "expected deterministic with autoReplay, recycleFinish and delayTile switches on",
    )?;
    let conditions = b.one("conditions")?;
    let map_seed = start.get(11)?;
    conditions.check(
        conditions.slice(5..14)?
            == json!([
                "DefaultGameMode",
                1,
                seed,
                seed,
                map_seed,
                map_seed,
                1,
                1,
                1
            ]),
        "expected DefaultGameMode, difficulty 1, the run and map seeds and switches 1, 1, 1",
    )?;
    let dialog = b.one("dialogWave")?;
    dialog.check(
        dialog.slice(5..7)? == json!([-1, 0]),
        "expected dialogWave(-1) = 0",
    )?;
    let switches = b.one("switches")?;
    switches.check(
        switches.slice(5..8)? == json!([1, 1, 1]),
        "expected final switches 1, 1, 1",
    )?;
    let end = b.one("FinishGame")?;
    let outcome = match end.num::<i64>(5)? {
        1 => (GameResult::Win, "Completed"),
        2 => (GameResult::Lose, "Defeated"),
        n => return Err(end.error(format_args!("result {n}"))),
    };
    end.check(
        u64::from(end.frame()) == frames.unwrap_or_default()
            && result.get(4) == Some(&json!(outcome.1)),
        "FinishGame frame or result differs from the manual result",
    )?;
    Ok((
        Header {
            stage_id: b.stage.clone(),
            seed,
            counter,
            input,
        },
        start,
        end,
        outcome.0,
    ))
}

/// The field of a `damage` row that says what the modifier changes, a Modifier.TargetType.
const MODIFIED: usize = 10;
const HP: u32 = 0;
const SP: u32 = 1;
const EP: u32 = 5;
/// Modifier.DeltaType, field 11.
const MINUS: u32 = 2;
const CLEAR: &str = "ClearCharacterSp";
/// FinishReason of a cast whose target is gone before its spell.
const LOST: u32 = 3;
/// FinishReason of a cast that something else has cut.
const INTERRUPTED: u32 = 1;

/// OnTick 29E7180: StopMe (29E22F4) recycles at once a projectile whose time is over or whose source is
/// gone, whether or not it has reached its target. Recycling takes the UID away (273C2A8), so it comes once.
fn stopped_early(b: &Battle, fly: &Row) -> Result<bool> {
    let uid = fly.get(5)?;
    let last = |kind: &str, before: &Row| {
        let mut rows = b.rows(kind).iter().rev();
        rows.find(|r| r.seq() < before.seq() && r.0.get(5) == Some(uid))
    };
    let recycle = last("projRecycle", fly);
    let stop = recycle.and_then(|recycle| last("projStop", recycle));
    Ok(recycle.zip(stop).is_some_and(|(recycle, stop)| {
        recycle.at() == fly.at()
            && stop.at() == fly.at()
            && last("projRecycle", recycle).is_none()
            && last("fly", fly).is_none_or(|fly| fly.seq() < stop.seq())
    }))
}

/// DoApplyModifier (27C267C-2704, 27C28B8-930) takes EP and returns 1, or 0 before it does anything. A row
/// does not tell the element or what is left of it. Returns whether it was applied.
fn element_loss(b: &Battle, row: &Row) -> Result<bool> {
    let (amount, delta): (i64, i64) = (row.str(9)?.parse()?, row.str(17)?.parse()?);
    let applied = row.num::<u8>(16)?;
    let changes = match applied {
        0 => delta == 0,
        // The last EP cut it (27C2AF8).
        1 => row.num::<u32>(18)? == 0 && delta <= 0 && delta.checked_add(amount) >= Some(0),
        _ => false,
    };
    row.check(
        row.num::<u32>(11)? == MINUS && changes,
        format_args!("expected a loss of EP of up to {amount}, or none"),
    )?;
    let (before, after) = (row.get(6)?, row.get(19)?);
    if applied == 1 && before != after {
        // A break within the call (27BE174-2B0) can hurt. SetHpInternal is the only way to the HP.
        let write = |kind: &str, end: &Row| {
            let rows = b.rows(kind);
            let rows = rows[..rows.partition_point(|r| r.seq() < end.seq())].iter();
            let mut rows = rows.rev().take_while(|r| r.at() == row.at());
            rows.any(|r| r.0.get(5) == row.0.get(5) && r.0.get(6) == Some(before))
        };
        let last = b.rows("hpOut56");
        let last = last[..last.partition_point(|r| r.seq() < row.seq())].iter();
        let mut last = last.rev().take_while(|r| r.at() == row.at());
        let last = last.find(|r| r.0.get(5) == row.0.get(5));
        row.check(
            last.is_some_and(|last| last.0.get(6) == Some(after) && write("hpIn56", last)),
            "expected the writes of the HP within a loss of EP",
        )?;
    }
    Ok(applied == 1)
}

/// `characters` holds the last state of every operator.
fn unit_event(
    b: &Battle,
    row: &Row,
    kind: UnitKind,
    characters: &mut HashMap<u32, i32>,
) -> Result<Option<Event>> {
    Ok(Some(match kind {
        UnitKind::Anim => {
            if row.str(6)? != "Die" {
                return Ok(None);
            }
            Event::Die { uid: row.num(5)? }
        }
        UnitKind::Launch => {
            // The row has the UID of an entity in place of the "-".
            row.check(
                *row.get(7)? == json!("-"),
                "expected a mount-targeted projectile",
            )?;
            row.check(
                row.num::<u32>(11)? == 0,
                "expected a projectile without graphic UID",
            )?;
            row.check(
                PROJECTILES.contains(&row.str(10)?),
                format_args!("class {}, expected one of {PROJECTILES:?}", row.str(10)?),
            )?;
            let mut made = b
                .rows("allocate")
                .iter()
                .filter(|made| made.seq() < row.seq());
            row.check(
                made.any(|made| made.at() == row.at() && made.0.get(5..7) == row.0.get(9..11)),
                "expected the allocation of this projectile in the same step",
            )?;
            let mut launches = b.rows("launch").iter();
            row.check(
                launches.all(|r| r.seq() >= row.seq() || r.0.get(9) != row.0.get(9)),
                "expected one launch of this projectile",
            )?;
            Event::Launch {
                uid: row.num(9)?,
                source: row.num(6)?,
                key: row.str(5)?.into(),
            }
        }
        UnitKind::Fly => {
            let uid = row.num(5)?;
            let time = row.str(9)?.parse()?;
            match (row.num::<u8>(7)?, row.num::<u8>(8)?) {
                // OnTick (29E6F8C) can reach its target before stopping and recycling.
                (0, 0 | 1) => Event::Fly {
                    uid,
                    time,
                    position: row.words(6)?,
                },
                // OnTick returns after recycling: the transform is no longer a map position.
                (1, 1) => Event::FlyEnd { uid, time },
                (1, 0) if stopped_early(b, row)? => Event::FlyEnd { uid, time },
                _ => {
                    return Err(row.error("expected live or stopped and reached projectile"));
                }
            }
        }
        UnitKind::ProjReached => Event::ProjReached { uid: row.num(5)? },
        UnitKind::ProjRecycle => Event::ProjRecycle { uid: row.num(5)? },
        UnitKind::ProjStop => Event::ProjStop { uid: row.num(5)? },
        UnitKind::Impact => Event::Impact {
            uid: row.num(5)?,
            target: row.num(6)?,
            force: row.num(7)?,
            result: row.num(8)?,
        },
        UnitKind::Search => Event::Search {
            uid: row.num(5)?,
            volume: row.num(8)?,
            count: row.num(9)?,
        },
        UnitKind::Block => Event::Block {
            uid: row.num(5)?,
            enemy: row.num(6)?,
            volume: row.num(7)?,
            count: row.num(8)?,
        },
        UnitKind::Unblock => Event::Unblock {
            uid: row.num(5)?,
            enemy: row.num(6)?,
            volume: row.num(7)?,
        },
        UnitKind::UnblockAll => Event::UnblockAll {
            uid: row.num(5)?,
            enemies: serde_json::from_value(row.get(6)?.clone())?,
        },
        UnitKind::Cast => {
            let cast = Event::Cast {
                uid: row.num(7)?,
                target: row.num(8)?,
                cooldown: row.str(12)?.parse()?,
            };
            let begun = row.num::<u32>(11)? == row.frame();
            // `UnitSkill::refuse` compares the start frame of a refused one with the running cast.
            if row.num::<u8>(10)? == 0 && !begun {
                row.phase()?;
                return Ok(None);
            }
            row.check(
                row.num::<u8>(10)? == 1 && begun,
                "expected a successful cast in the current frame",
            )?;
            cast
        }
        UnitKind::CastEnd => Event::CastEnd {
            uid: row.num(6)?,
            reason: row.num(7)?,
            before: row.str(9)?.parse()?,
            after: row.str(11)?.parse()?,
        },
        UnitKind::AnimEvent => Event::AnimEvent { uid: row.num(6)? },
        UnitKind::Effect => Event::Effect {
            uid: row.num(6)?,
            target: row.num(7)?,
        },
        UnitKind::HpZero => Event::HpZero { uid: row.num(5)? },
        UnitKind::Damage if row.num::<u32>(MODIFIED)? == EP && !element_loss(b, row)? => {
            return Ok(None);
        }
        // `skill_records` reads the others.
        UnitKind::Damage if ![HP, EP].contains(&row.num(MODIFIED)?) => return Ok(None),
        UnitKind::Damage => Event::Damage {
            uid: row.num(5)?,
            source: row.num(8)?,
            before: row.str(6)?.parse()?,
            amount: row.str(9)?.parse()?,
            delta: row.str(17)?.parse()?,
            after: row.str(19)?.parse()?,
        },
        UnitKind::Recover => {
            let (before, after) = (row.str(9)?.parse()?, row.str(11)?.parse()?);
            if before == after {
                return Ok(None);
            }
            // A buff that changes an attribute runs the native recovery with dt 0.
            row.check(
                row.str(6)? != "0x0",
                "HP changed with dt 0, expected only the recovery of a unit update",
            )?;
            Event::Recover {
                uid: row.num(5)?,
                before,
                after,
            }
        }
        UnitKind::Cost => Event::Cost { cost: row.num(8)? },
        UnitKind::CostMod => Event::CostMod {
            uid: row.num(6)?,
            delta: row.num(5)?,
        },
        UnitKind::Init => Event::Init {
            uid: row.num(5)?,
            slots: slots(row, 10)?,
        },
        UnitKind::BornPanel => Event::Panel {
            uid: row.num(5)?,
            hp: row.str(6)?.parse()?,
            slots: slots(row, 8)?,
        },
        UnitKind::Preset => Event::Preset {
            uid: row.num(5)?,
            character: row.str(7)?.into(),
        },
        UnitKind::State => {
            let (uid, from, to) = (row.num(5)?, row.num(6)?, row.num(7)?);
            // The probe registers a character machine at deploy leave, after entry into BORN.
            let Some(state) = characters.get_mut(&uid) else {
                return Ok(Event::enemy_state(uid, from, to));
            };
            // Only one that starts again has left to -1 before (100-p57-k, seq 93769).
            let enters = from == -1 && *state != -1;
            *state = to;
            if enters {
                return Ok(None);
            }
            Event::CharState { uid, from, to }
        }
        UnitKind::CharFinish => Event::CharFinish {
            uid: row.num(5)?,
            reason: row.num(6)?,
            hp: row.str(7)?.parse()?,
        },
        UnitKind::CharRecycle => Event::CharRecycle { uid: row.num(5)? },
    }))
}

fn unit_records(b: &Battle, start: &Row, in_battle: impl Fn(&Row) -> bool) -> Result<Records> {
    let options = start.get(13)?;
    let mut records = vec![start.record(Event::Start {
        cost: serde_json::from_value(options["initialCost"].clone())?,
        cap: serde_json::from_value(options["maxCost"].clone())?,
        limit: serde_json::from_value(options["characterLimit"].clone())?,
    })?];
    for row in b.rows("card") {
        let card = row.num(5)?;
        let period = row.get(8)?[0]
            .as_str()
            .ok_or_else(|| row.error("expected respawn period"))?
            .parse()?;
        records.push(row.record(Event::Card {
            card,
            from: row.num(6)?,
            to: row.num(7)?,
            period,
            finishes: row.num(9)?,
        })?);
    }
    let mut characters = HashMap::new();
    for row in b.rows("deploy") {
        let uid = row.num(10)?;
        characters.insert(uid, 0);
        let tile = row.get(7)?;
        records.push(row.record(Event::Deploy {
            uid,
            card: row.num(5)?,
            direction: row.num(6)?,
            row: serde_json::from_value(tile[0].clone())?,
            col: serde_json::from_value(tile[1].clone())?,
        })?);
    }
    for &(name, kind) in UNIT_ROWS {
        for row in b.rows(name).iter().filter(|r| in_battle(r)) {
            if let Some(event) = unit_event(b, row, kind, &mut characters)? {
                records.push(row.record(event)?);
            }
            // ApplyModifier returned false.
            if matches!(kind, UnitKind::Damage) && row.num::<u8>(16)? == 0 {
                records.push(row.record(Event::Cancel {
                    uid: row.num(5)?,
                    source: row.num(8)?,
                    reason: row.num(18)?,
                })?);
            }
        }
    }
    Ok(records)
}

/// The rows of `kinds` in the battle, in row order.
fn merged<'a>(b: &'a Battle, kinds: &[&str], in_battle: impl Fn(&Row) -> bool) -> Vec<&'a Row> {
    let rows = kinds.iter().flat_map(|kind| b.rows(kind));
    let mut rows: Vec<_> = rows.filter(|row| in_battle(row)).collect();
    rows.sort_by_key(|row| row.seq());
    rows
}

/// The cast of a skill, as far as its rows have come.
struct SkillCast<'a> {
    slot: &'a Row,
    ability: u32,
    /// Whether this skill needs an ActiveBuffAbility grant.
    buffs: bool,
    /// [`GROUPED`]: the other child and then the group that casts both, until they end.
    group: Vec<u32>,
    payment: Option<&'a Row>,
    /// Whether it has a row `cast` too, for the skill has given its ability a target (2A62C4C, 27AC0F4).
    targeted: bool,
    enemy: bool,
    /// A mode may also grant a permanent talent while the skill is starting.
    permanent: bool,
    /// ActiveBuffAbility (303BCF4) uses the longest finite grant for its timer.
    grants: HashMap<&'a str, i64>,
    instant: bool,
    appeared: bool,
}

impl SkillCast<'_> {
    /// EnemySkill only casts at a target, and without a cost it takes no SP (27AC234).
    fn paid(&self) -> bool {
        self.payment.is_some() || self.enemy && self.targeted
    }

    fn wraps(&self) -> bool {
        self.slot.str(10).ok() == Some(WRAPPER)
    }

    /// Whether it still runs when the battle finishes: its timer has not gone down (268DEDC), or an ability
    /// that the wrapper has attached is still there (306D884).
    fn outlasts(&self, b: &Battle, finish: &Row) -> bool {
        if self.payment.is_none() {
            return false;
        }
        if self.wraps() {
            let uid = self.slot.0.get(5);
            let of = |row: &&Row, at: &str| {
                row.0.get(5) == Some(&json!(at)) && row.0.get(6) == uid && row.seq() < finish.seq()
            };
            let rows = b.rows("abilityIn");
            let rows = &rows[rows.partition_point(|row| row.seq() < self.slot.seq())..];
            let mut attached = rows
                .iter()
                .filter(|row| of(row, "DoAttach") && row.frame() == self.slot.frame());
            return attached.any(|on| {
                let mut later = rows.iter().filter(|row| row.seq() > on.seq());
                !later.any(|row| of(&row, "DoDetach") && row.0.get(7) == on.0.get(7))
            });
        }
        let step = BattleController::new(0).delta_play_time_fp().raw_value();
        let ran = step * (i64::from(finish.frame()) - i64::from(self.slot.frame()));
        let longest = self.grants.values().copied().max();
        self.buffs && (self.permanent || longest.is_some_and(|lifetime| lifetime > ran))
    }

    /// Whether its ability takes effect itself, so that its end needs no more proof than the payment.
    fn strikes(&self) -> bool {
        !self.buffs && !self.wraps() && self.slot.str(10).ok() != Some(OWNER_ACTION)
    }
}

/// What casts within the skill cast of a group after its ActiveBuffAbility, in this order.
const GROUPED: [&str; 2] = ["AnimatedActionToTargetAbility", "AbilityParallelGroup"];
const OWNER_ACTION: &str = "InstantActionToOwnerAbility";
/// Its cast lasts as long as the abilities that OnSpellStart 306D6E4 attaches and OnCastEnd 306D884 detaches.
const WRAPPER: &str = "ActiveAbilityWrapper";
/// The projectiles of a `launch` whose OnTick is or calls that of the row `fly`, 29E6F8C (29DB1CC).
const PROJECTILES: [&str; 3] = ["SimpleProjectile", "BounceProjectile", "LassoProjectile"];
/// ActiveBuffAbility.SetLifeTime (303BF40): Consts.INFINITY_TIME (268611C), not Buff.INFINITY_TIME.
const INFINITY_TIME: i64 = Fp::from_float(180_000.).raw_value();

/// A modifier that nothing in the battle explains.
fn unexplained(row: &Row) -> Box<dyn Error> {
    let kind = row.0.get(MODIFIED).unwrap_or(&Value::Null);
    row.error(format_args!(
        "target type {kind}, expected HP (0), or the SP (1) that a unit pays once when its \
         skill is cast or its attack replaced"
    ))
}

/// What the rows have told so far about the skill and the casts of one unit.
#[derive(Default)]
struct UnitSkill<'a> {
    /// Ability and whether it has fired. The next cast can begin before the last one ends.
    casting: Vec<(u32, bool)>,
    /// The abilities that a node of a buff or a group has cast and that run beside these.
    called: Vec<u32>,
    /// Reserved parent/child ends. Only the child can fire.
    selected: Vec<(&'a Row, &'a Row)>,
    /// A cast that has begun beside one of another ability, which must be about to end.
    beside: Option<(&'a Row, u32)>,
    cast: Option<SkillCast<'a>>,
    /// A talent can re-cast this ability after its unit has left the born state.
    appear_skill: Option<u32>,
    /// Until the replaced attack ends: its payment, and the ability that `replace55` has registered.
    replaced: Option<(&'a Row, Option<u32>)>,
    /// The slot of the last cast of each ability. The older probe had no row of it.
    slots: HashMap<u32, &'a Row>,
    /// What gives the SP of a replaced attack back, until that ends without its target, and its ability.
    refunded: Option<(&'a Row, u32)>,
    /// The last three writes: a single SP grant can write a value and then clamp it.
    sp: [i64; 3],
    sp_seq: u64,
}

/// StartCastingInternal (268C370) writes the row of a slot, and CastToTarget (268D79C) that of the cast when
/// it returns. So the cast of this slot is the next one of the ability in the step, with no slot between.
fn cast_of<'a>(b: &'a Battle, slot: &Row) -> Option<&'a Row> {
    let next = |kind: &str, at: usize| {
        let rows = b.rows(kind);
        let rows = rows[rows.partition_point(|row| row.seq() <= slot.seq())..].iter();
        let mut rows = rows.take_while(|row| row.at() == slot.at());
        rows.find(|row| row.0.get(at) == slot.0.get(7))
    };
    let again = next("castSlot", 7);
    next("cast", 5).filter(|cast| {
        again.is_none_or(|again| cast.seq() < again.seq())
            && cast.0.get(6) == slot.0.get(10)
            && cast.0.get(7) == slot.0.get(5)
            && cast.0.get(10) == Some(&json!(1))
    })
}

/// 30AB660: the selected attack starts the group, whose callback ends before the child returns. But the
/// end of an interrupted group interrupts its child (30AC268), which then returns first and keeps its
/// cooldown (268A610).
fn selected_attack<'a>(
    b: &'a Battle,
    slot: &Row,
    group: &Row,
    pending: &mut Vec<(&'a Row, &'a Row)>,
    in_battle: impl Fn(&Row) -> bool,
) -> Result<bool> {
    let (uid, child, parent) = (slot.get(5)?, slot.get(7)?, group.get(7)?);
    let casts = b.rows("cast");
    let next = casts.partition_point(|r| r.seq() < slot.seq());
    if child == parent
        || !matches!(
            slot.str(10)?,
            "MeleeAttack" | "RangedAttack" | "RangedAttackWithExtraActions"
        )
        || casts.get(next).and_then(|cast| cast.0.get(5)) != Some(child)
    {
        return Ok(false);
    }
    // A reentrant cast starts just before the previous pair returns (120-r2a.4 #441574). That was of the
    // child of the cast before, which can be another one (30AB5C8-30AB654).
    let after = if let Some((own, sub)) = pending.last() {
        if own.at() != group.at() || own.get(5)? != parent || sub.seq() < own.seq() {
            return Ok(false);
        }
        sub.seq()
    } else {
        group.seq()
    };
    // 268A328-50: neither ends if SwitchMode detaches both while they cast.
    let gone = |id: &Value| {
        let mut rows = b.rows("abilityIn").iter().filter(|r| r.seq() > after);
        rows.find(|r| r.0.get(5) == Some(&json!("DoDetach")) && r.0.get(7) == Some(id))
            .filter(|r| {
                r.0.get(6) == Some(uid) && r.0.get(9..11) == Some(&[json!(0), json!(1)][..])
            })
            .filter(|r| in_battle(r))
    };
    let gone = gone(parent).zip(gone(child));
    let gone = gone
        .filter(|(own, sub)| own.at() == sub.at())
        .map(|(own, _)| own);
    let ends = b.rows("castEnd");
    let next = ends.partition_point(|r| r.seq() <= after);
    let mut pair = ends[next..].iter().filter(|r| {
        r.0.get(6) == Some(uid) && r.0.get(5).is_some_and(|id| id == parent || id == child)
    });
    let first = pair.next();
    if gone.is_some_and(|gone| first.is_none_or(|end| gone.seq() < end.seq())) {
        return Ok(true);
    }
    let (Some(first), Some(last)) = (first, pair.next()) else {
        return Ok(false);
    };
    let cut = first.get(5)? == child && first.num::<u32>(7)? == INTERRUPTED;
    let (own, sub) = if cut { (last, first) } else { (first, last) };
    if !in_battle(last)
        || own.get(5)? != parent
        || sub.get(5)? != child
        || first.at() != last.at()
        || first.get(7)? != last.get(7)?
        || first.num::<u8>(10)? != 1
        || last.num::<u8>(10)? != 1
        || cut && first.num::<u8>(8)? != 0
    {
        return Ok(false);
    }
    pending.push((own, sub));
    Ok(true)
}

/// 3017844 executes the ability's actions on its owner. Only a successful recharge is witnessed here.
fn recharged(b: &Battle, payment: &Row, end: &Row) -> Result<bool> {
    let rows = merged(b, &["list57", "node57", "return57"], |r| {
        payment.seq() < r.seq() && r.seq() < end.seq() && r.frame() == payment.frame()
    });
    let owner = end.get(6)?;
    for window in rows.windows(3) {
        let (list, node, ret) = (window[0], window[1], window[2]);
        if [list.kind(), node.kind(), ret.kind()] == ["list57", "node57", "return57"]
            && node.str(7)? == "RechargeToken"
            && list.at() == node.at()
            && ret.at() == node.at()
            && list.get(14)? == end.get(5)?
            && list.get(11)? == owner
            && list.get(12)? == owner
            && node.get(11)? == owner
            && node.get(12)? == owner
            && list.num::<u64>(5)? == list.seq()
            && list.get(5)? == node.get(5)?
            && ret.get(5)? == node.get(5)?
            && ret.get(6)? == node.get(6)?
            && ret.num::<u8>(7)? == 1
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// OnStart can restart the unit's state before AddBuff returns (120-r1c0.4 F2540).
fn interrupted_grant(
    b: &Battle,
    end: &Row,
    uid: u32,
    payment: &Row,
    in_battle: impl Fn(&Row) -> bool,
) -> Result<Option<i64>> {
    for add in b
        .rows("add54")
        .iter()
        .filter(|a| a.at() == end.at() && a.seq() > end.seq() && in_battle(a))
    {
        if add.num::<u32>(6)? != uid || add.num::<u32>(13)? != uid {
            continue;
        }
        for start in b
            .rows("buff56")
            .iter()
            .filter(|s| s.at() == end.at() && payment.seq() < s.seq() && s.seq() < end.seq())
        {
            if start.str(5)? == "OnStart"
                && start.get(6)? == add.get(5)?
                && start.get(7)? == add.get(6)?
                && start.get(8)? == add.get(13)?
                && start.get(11)? == add.get(8)?
                && start.get(13)? == add.get(10)?
            {
                return Ok(Some(add.str(10)?.parse()?));
            }
        }
    }
    Ok(None)
}

/// Whether the end of a cast of the ability has begun by `row` and comes in the same step: its callbacks
/// run after CleanupForNextCast and before FinishIfNot returns (268B8A8-268B92C).
fn ending(b: &Battle, row: &Row, uid: u32, ability: u32) -> bool {
    let ends = b.rows("castEnd").iter().filter(|end| end.at() == row.at());
    let mut ends = ends.filter(|end| end.seq() > row.seq());
    ends.any(|end| end.0.get(5) == Some(&json!(ability)) && end.0.get(6) == Some(&json!(uid)))
}

/// RegisterReplacement attaches at once (2B67194) what a talent puts in the place of the next attack
/// (2A82420), which CastToTarget then starts. The ability of a skill has been attached before. All three
/// rows are of one instance or class. What a group selects next (30AB660) is no such attack.
fn stands_in(b: &Battle, slot: &Row, uid: u32, ability: u32) -> bool {
    let slots = slots_of(b, slot);
    let selected = slots.iter().find(|row| row.seq() > slot.seq());
    if selected.is_some_and(|row| {
        row.0.get(9..11) == Some(&[json!(["attack"]), json!("AbilitySelectableGroup")][..])
    }) {
        return false;
    }
    let of = |row: &&Row, at: usize| row.0.get(at) == Some(&json!(ability));
    let before = b.rows("abilityIn").iter().rev();
    let mut before = before.filter(|row| row.seq() < slot.seq() && of(row, 7));
    before.next().is_some_and(|row| {
        row.at() == slot.at()
            && row.0.get(5..7) == Some(&[json!("DoAttach"), json!(uid)][..])
            && row.0.get(8) == slot.0.get(8)
    }) && cast_of(b, slot).is_some()
}

/// The casts that the unit of this one starts in its step.
fn slots_of<'a>(b: &'a Battle, slot: &Row) -> Vec<&'a Row> {
    let rows = b.rows("castSlot");
    let from = rows.partition_point(|row| row.frame() < slot.frame());
    let rows = rows[from..].iter();
    let rows = rows.take_while(|row| row.frame() == slot.frame());
    rows.filter(|row| row.at() == slot.at() && row.0.get(5) == slot.0.get(5))
        .collect()
}

/// An attack can be an AbilityParallelGroup, which starts its children and then itself. Either a random group
/// starts right after it, for it has chosen it (3066B00), or `replace55` has registered it. `child57` tells
/// its children. Whether the cast is that group or one of these.
fn parallel_attack(b: &Battle, slot: &Row, replacing: &HashSet<u32>) -> Result<bool> {
    let slots = slots_of(b, slot);
    let group = |row: &&Row| row.seq() >= slot.seq() && row.str(10).ok() == Some(GROUPED[1]);
    let Some(at) = slots.iter().position(group) else {
        return Ok(false);
    };
    let (own, id) = (slots[at], slots[at].num(7)?);
    let chosen = slots.get(at + 1).is_some_and(|next| {
        next.0.get(9) == Some(&json!(["attack"])) && next.str(10).ok() == Some("AbilityRandomGroup")
    });
    let child = |row: &&&Row| {
        let mut heard = b.rows("child57").iter();
        row.0.get(9) == Some(&json!([]))
            && heard.any(|end| {
                end.0.get(5..7) == Some(&[own.0[5].clone(), own.0[7].clone()][..])
                    && end.0.get(8) == row.0.get(7)
            })
            && cast_of(b, row).is_some_and(|cast| cast.seq() < own.seq())
    };
    let children: Vec<_> = slots[..at].iter().rev().take_while(child).collect();
    let mut all = children.iter().map(|row| row.seq()).chain([own.seq()]);
    Ok((chosen || replacing.contains(&id))
        && !children.is_empty()
        && all.any(|at| at == slot.seq()))
}

/// NextAtkAdditionSkill (2A6E7AC) attaches its ability right after the payment, and then the attack of the
/// unit starts as it is.
fn adds(b: &Battle, paid: &Row, slot: &Row) -> bool {
    let attached = b.rows("abilityIn").iter().any(|row| {
        row.seq() == paid.seq() + 1
            && row.at() == paid.at()
            && row.0.get(5) == Some(&json!("DoAttach"))
            && row.0.get(6) == paid.0.get(5)
    });
    let slots = slots_of(b, paid);
    let next = slots.iter().find(|row| row.seq() > paid.seq());
    attached && next.is_some_and(|next| next.seq() == slot.seq())
}

/// Whether SwitchMode makes the unit leave its state between these rows, and then enter only that one again.
fn restarts(b: &Battle, paid: &Row, until: &Row, uid: u32) -> bool {
    let states = b.rows("state").iter();
    let mut states = states
        .filter(|s| s.seq() > paid.seq() && s.seq() < until.seq() && s.at() == paid.at())
        .filter(|s| s.0.get(5) == Some(&json!(uid)));
    let (left, entered) = (states.next(), states.next());
    left.is_some_and(|left| {
        left.0.get(7) == Some(&json!(-1))
            && entered.is_none_or(|entered| {
                entered.0.get(6) == Some(&json!(-1)) && entered.0.get(7) == left.0.get(6)
            })
    })
}

/// TriggerWhenTakenDamageAbility never casts. OnTrigger (30A8D6C) calls OnCastOnTarget (2691904) for each
/// target, and the actions of that call (33776C4) are the only such list before the next effect of the
/// ability, within none or a list of the step from before this one (3377290).
fn passive(
    b: &Battle,
    effect: &Row,
    uid: u32,
    ability: u32,
    in_battle: impl Fn(&Row) -> bool,
) -> bool {
    let of = |row: &Row, at: usize| row.0.get(at) == Some(&json!(ability));
    let mut kinds = [("castSlot", 7), ("cast", 5), ("castEnd", 5)].into_iter();
    let casts = kinds.any(|(kind, at)| b.rows(kind).iter().any(|row| of(row, at)));
    let before = b.rows("abilityIn").iter().rev();
    let mut before = before.filter(|row| row.seq() < effect.seq() && of(row, 7));
    let attached = before
        .next()
        .is_some_and(|row| row.0.get(5..7) == Some(&[json!("DoAttach"), json!(uid)][..]));
    let mut effects = b.rows("effect").iter();
    let next = effects.find(|row| row.seq() > effect.seq() && of(row, 5));
    let lists = b.rows("list57");
    let (outer, lists) = lists.split_at(lists.partition_point(|row| row.seq() < effect.seq()));
    let around = |id: u64| {
        let outer = outer
            .binary_search_by_key(&id, Row::seq)
            .map(|at| &outer[at]);
        outer.is_ok_and(|row| row.at() == effect.at() && row.num::<u64>(5).ok() == Some(id))
    };
    let lists = lists.iter().take_while(|row| {
        row.at() == effect.at() && in_battle(row) && next.is_none_or(|next| row.seq() < next.seq())
    });
    let apply = "DoApplyActionsOnTarget";
    let mut lists = lists.filter(|row| row.0.get(8) == Some(&json!(apply)) && of(row, 10));
    let class = "TriggerWhenTakenDamageAbility";
    let target = effect.0.get(7);
    let proof = json!([2, apply, class, ability, uid, target, 0, ability]);
    let proved = lists.next().is_some_and(|row| {
        row.num::<u64>(5).ok() == Some(row.seq())
            && row.num::<u64>(6).is_ok_and(|id| id == 0 || around(id))
            && row.slice(7..15).ok() == Some(proof)
            && row.num::<u32>(16).ok() == Some(0x33776c4)
    });
    !casts && attached && proved && lists.next().is_none()
}

/// One step for each kind of row. `replacing` holds every ability that has replaced an attack.
impl<'a> UnitSkill<'a> {
    fn cast_slot(
        &mut self,
        b: &Battle,
        row: &'a Row,
        uid: u32,
        ability: u32,
        enemy: bool,
    ) -> Result<()> {
        // A skill can be the action alone. Within a group, that comes after it (2A62C4C).
        let begun = self.cast.iter().any(|cast| cast.slot.at() == row.at());
        let alone = row.str(10)? == GROUPED[0]
            && !begun
            && slots_of(b, row)
                .last()
                .is_some_and(|last| last.seq() == row.seq());
        if GROUPED.contains(&row.str(10)?) && !alone {
            return self.join(row, uid, ability);
        }
        let cast = SkillCast {
            slot: row,
            ability,
            buffs: row.str(10)? == "ActiveBuffAbility",
            group: Vec::new(),
            payment: None,
            targeted: false,
            enemy,
            permanent: false,
            grants: HashMap::new(),
            instant: false,
            appeared: false,
        };
        // `casting` keeps a targeted one until its end, which can start the next.
        row.check(
            self.cast.replace(cast).is_none_or(|last| {
                last.strikes() && last.targeted && last.paid() && ending(b, row, uid, last.ability)
            }),
            format_args!("uid {uid} casts a skill beside another"),
        )
    }

    /// CastToTarget 268D79C has returned false. The start frame that 268C3FC writes and 268AF88 clears
    /// tells whether the ability casts, and then it is not ready (26890AC): its cast goes on.
    fn refuse(&self, b: &Battle, row: &Row, uid: u32, ability: u32) -> Result<()> {
        let started: u32 = row.num(11)?;
        let running = self.casts(ability)
            || (self.cast.iter()).any(|c| c.ability == ability || c.group.contains(&ability));
        row.check(
            if started == 0 {
                !running || ending(b, row, uid, ability)
            } else {
                let slot = self.slots.get(&ability);
                running && slot.is_some_and(|slot| slot.frame() == started)
            },
            format_args!(
                "ability {ability} of uid {uid} refuses a cast, but its start frame is {started}"
            ),
        )
    }

    /// A group casts itself after its children, all in one call (100-p57-t #87712-87736).
    fn join(&mut self, row: &'a Row, uid: u32, ability: u32) -> Result<()> {
        let cast = self.cast.as_mut();
        let cast =
            cast.filter(|cast| cast.buffs && cast.payment.is_none() && cast.slot.at() == row.at());
        let cast = cast.filter(|cast| GROUPED.get(cast.group.len()) == row.str(10).ok().as_ref());
        let message = format!("ability {ability} of uid {uid} casts without its group");
        cast.ok_or_else(|| row.error(message))?.group.push(ability);
        Ok(())
    }

    /// A group hears of the end of a child, `child57`, only in a cast that has both.
    fn hears(&self, b: &Battle, row: &Row) -> Result<()> {
        let (uid, group, child): (u32, u32, u32) = (row.num(5)?, row.num(6)?, row.num(8)?);
        let mut casts = self
            .cast
            .iter()
            .filter(|cast| cast.group.last() == Some(&group));
        // The end of the other child can have detached the group (268A328-50).
        let detached = || {
            let mut rows = b.rows("abilityIn").iter();
            rows.any(|gone| {
                gone.at() == row.at()
                    && gone.seq() < row.seq()
                    && gone.0.get(5) == Some(&json!("DoDetach"))
                    && gone.0.get(6..8) == row.0.get(5..7)
                    && gone.0.get(9..11) == Some(&[json!(0), json!(1)][..])
            })
        };
        let attack = self.called.contains(&child) && (self.called.contains(&group) || detached());
        row.check(
            attack || casts.any(|cast| cast.ability == child || cast.group.contains(&child)),
            format_args!("group {group} of uid {uid} hears of {child} without their casts"),
        )
    }

    fn cast(
        &mut self,
        row: &'a Row,
        uid: u32,
        ability: u32,
        replacing: &HashSet<u32>,
    ) -> Result<()> {
        if self.called.contains(&ability) {
            return Ok(());
        }
        if let Some(&(running, _)) = self
            .casting
            .iter()
            .find(|&&(running, _)| running != ability)
        {
            // The end of an attack starts the next, replaced or its own again (94-p56c battle 3,
            // seq 1584549 and 1587601).
            self.settled()?;
            self.beside = Some((row, running));
        }
        // The attack of the unit is the registered one, and only as long as it is paid for.
        let by = self.replaced.and_then(|(_, by)| by);
        row.check(
            by.map_or(!replacing.contains(&ability), |by| by == ability),
            format_args!(
                "ability {ability} of uid {uid} casts, expected its replaced attack to be {by:?}"
            ),
        )?;
        self.casting.push((ability, false));
        if let Some(skill) = &mut self.cast {
            skill.targeted |= skill.ability == ability && skill.slot.at() == row.at();
        }
        Ok(())
    }

    /// Whether every cast that has begun beside another ability has seen that one end.
    fn settled(&self) -> Result<()> {
        self.beside.map_or(Ok(()), |(cast, running)| {
            let (ability, uid) = (cast.num::<u32>(5)?, cast.num::<u32>(7)?);
            let message = format!("ability {ability} of uid {uid} casts beside {running}");
            Err(cast.error(message))
        })
    }

    fn casts(&self, ability: u32) -> bool {
        self.casting.iter().any(|&(a, _)| a == ability) || self.called.contains(&ability)
    }

    /// Whether the attack of its skill is that ability, or the other child of the group that is its skill
    /// and still casts it (100-p57-m #100620-100679).
    fn strikes(&self, ability: u32) -> bool {
        self.cast.as_ref().is_some_and(|cast| {
            let child = cast
                .group
                .split_last()
                .is_some_and(|(_, own)| own == [ability]);
            cast.ability == ability && cast.strikes() || child
        })
    }

    fn end(
        &mut self,
        b: &Battle,
        row: &Row,
        uid: u32,
        ability: u32,
        replacing: &HashSet<u32>,
        in_battle: impl Fn(&Row) -> bool,
    ) -> Result<()> {
        if self
            .selected
            .first()
            .is_some_and(|(first, _)| first.seq() == row.seq())
        {
            self.selected.remove(0);
            return Ok(());
        }
        if let Some(i) = self.called.iter().position(|&a| a == ability) {
            self.called.swap_remove(i);
            return Ok(());
        }
        if let Some(at) = self.casting.iter().position(|&(a, _)| a == ability) {
            let (_, fired) = self.casting.remove(at);
            let ends = |&(cast, running): &(&Row, u32)| running == ability && cast.at() == row.at();
            self.beside = self.beside.filter(|beside| !ends(beside));
            let refunded = self.refunded.take();
            // TargetDead refunds only a replacement still in precast (2A704C4).
            let lost = replacing.contains(&ability) && !fired && row.num::<u32>(7)? == LOST;
            if refunded.map(|(_, by)| by) != lost.then_some(ability) {
                let message =
                    "expected a refund of a replaced attack that has lost its target, only";
                return Err(refunded.map_or(row, |(refund, _)| refund).error(message));
            }
            self.settled()?;
            // The end of a skill can have started the same one again. One that nothing has paid for stays,
            // and the end of the battle refuses it.
            let again = self.casting.iter().any(|&(a, _)| a == ability);
            let skill = self.cast.as_ref().filter(|cast| cast.ability == ability);
            if again || !skill.is_some_and(|cast| cast.targeted && cast.paid()) {
                return Ok(());
            }
        }
        if let Some(cast) = &mut self.cast {
            if let Some(at) = cast.group.iter().position(|&other| other == ability) {
                cast.group.remove(at);
                return Ok(());
            }
        }
        let Some(skill) = self.cast.take().filter(|cast| cast.ability == ability) else {
            let message = format!("ability {ability} of uid {uid} ends without a cast");
            return Err(row.error(message));
        };
        row.check(
            skill.group.is_empty(),
            format_args!("ability {ability} of uid {uid} ends before its group"),
        )?;
        if !skill.buffs {
            row.check(
                skill.paid() || skill.appeared,
                format_args!("ability {ability} of uid {uid} ends without a payment"),
            )?;
            if skill.slot.str(10)? == OWNER_ACTION {
                let recharged = match skill.payment {
                    Some(payment) => recharged(b, payment, row)?,
                    None => false,
                };
                row.check(
                    row.frame().checked_sub(skill.slot.frame()) == Some(1)
                        && row.num::<u32>(7)? == 0
                        && row.str(9)? == "0"
                        && row.str(11)? == "0"
                        && recharged,
                    "expected the owner's successful RechargeToken and an instant finish",
                )?;
            }
            return Ok(());
        }
        // Its timer starts with the lifetime of the buff (268DEDC) and has run since, but for an
        // update that has cut the cast.
        let left: i64 = row.str(9)?.parse()?;
        let step = BattleController::new(0).delta_play_time_fp().raw_value();
        let updates = i64::from(row.frame()) - i64::from(skill.slot.frame());
        let own = |lifetime| {
            let ran = lifetime - step * updates;
            [ran, ran + step].contains(&left)
        };
        let interrupted = if let Some(payment) = skill.payment {
            skill.grants.is_empty()
                && matches!(updates, 0 | 1)
                && row.num::<u32>(7)? == INTERRUPTED
                && (updates != 0 || row.str(9)? == row.str(11)?)
                && interrupted_grant(b, row, uid, payment, in_battle)?.is_some_and(|time| {
                    let permanent = time == Fp::from(-1).raw_value();
                    let time = if permanent { INFINITY_TIME } else { time };
                    if updates == 0 {
                        time > 0 && left == time
                    } else {
                        own(time)
                    }
                })
        } else {
            false
        };
        row.check(
            skill.grants.values().copied().max().is_some_and(own)
                || skill.permanent
                    && updates == 1
                    && row.num::<u32>(7)? == 0
                    && left == INFINITY_TIME - step
                    && row.str(11)? == row.str(9)?
                || skill.grants.is_empty() && updates == 1 && skill.instant && left == 0
                || interrupted,
            format_args!("ability {ability} of uid {uid} ends without the add54 row of its buff"),
        )
    }

    fn buff(&mut self, row: &'a Row, uid: u32, source: u32) -> Result<()> {
        let cast = self
            .cast
            .as_mut()
            .filter(|cast| (cast.paid() || cast.appeared) && source == uid);
        let Some(cast) = cast.filter(|cast| cast.slot.frame() == row.frame()) else {
            return Ok(());
        };
        let lifetime: i64 = row.str(10)?.parse()?;
        if lifetime < 0 {
            cast.permanent |=
                lifetime == Fp::from(-1).raw_value() && row.str(11)? == row.str(10)?;
            return Ok(());
        }
        let lifetime = cast.grants.insert(row.str(8)?, lifetime);
        let seq = cast.slot.seq();
        row.check(
            lifetime.is_none(),
            format_args!("second buff of uid {uid} for the skill cast at seq {seq}"),
        )
    }

    /// ReplacementSkill.ApplyModification comes right after the payment, in the same call.
    fn replace(&mut self, row: &Row, uid: u32, ability: u32) -> Result<()> {
        let left: i64 = row.str(8)?.parse()?;
        let paid = self.replaced.filter(|(_, by)| by.is_none());
        row.check(
            paid.is_some_and(|(paid, _)| paid.at() == row.at()) && self.sp[2] == left,
            format_args!("ability {ability} replaces the attack of uid {uid} without a payment"),
        )?;
        self.replaced = paid.map(|(paid, _)| (paid, Some(ability)));
        Ok(())
    }

    /// The record of a payment. The SP that a replaced attack gives back have none.
    fn pay(&mut self, row: &'a Row, uid: u32) -> Result<Option<(u64, Record)>> {
        let [_, before, after] = self.sp;
        let delta: i64 = row.str(17)?.parse()?;
        let changes = row.num::<u32>(MODIFIED)? == SP
            && row.num::<u32>(8)? == uid
            && row.num::<u8>(16)? == 1
            && before.checked_add(delta) == Some(after);
        if !changes {
            return Err(unexplained(row));
        }
        if delta >= 0 {
            // OnCastFinish 2A704C4 (94-p56c battle 3, seq 2110574).
            let paid = self.replaced.and_then(|(paid, by)| Some((paid, by?)));
            let (paid, by) = paid.ok_or_else(|| unexplained(row))?;
            let cost: i64 = paid.str(17)?.parse()?;
            if cost != -delta || self.refunded.replace((row, by)).is_some() {
                return Err(unexplained(row));
            }
            return Ok(None);
        }
        let cast = self.cast.as_mut();
        if let Some(cast) = cast.filter(|cast| cast.payment.is_none() && cast.slot.at() == row.at())
        {
            row.check(
                [0, GROUPED.len()].contains(&cast.group.len()),
                format_args!("uid {uid} pays for the child of a group that does not cast"),
            )?;
            cast.payment = Some(row);
        } else if let Some((paid, by)) = self.replaced.replace((row, None)) {
            // An unexplained payment before, or this one while the attack is replaced.
            return Err(unexplained(by.map_or(paid, |_| row)));
        }
        row.record(Event::Skill { uid, sp: before }).map(Some)
    }

    /// The attack goes back before the next one starts. A detached ability drops its running cast, unless it
    /// is set to end it (268A328-50). One whose cast is just ending has none any more.
    fn detach(&mut self, row: &Row, uid: u32, ability: u32) -> Result<()> {
        let (slot, id) = (self.slots.get(&ability), row.get(8)?);
        row.check(
            slot.is_none_or(|slot| slot.0.get(8) == Some(id)),
            format_args!("ability {ability} of uid {uid} is not the instance that casts"),
        )?;
        self.replaced = self.replaced.filter(|(_, by)| *by != Some(ability));
        if row.num::<u8>(9)? == 0 && row.num::<u8>(10)? == 1 {
            self.casting.retain(|&(a, _)| a != ability);
            self.called.retain(|&a| a != ability);
            if (self.cast.iter())
                .any(|cast| cast.ability == ability && (cast.paid() || cast.appeared))
            {
                self.cast = None;
            }
        }
        Ok(())
    }

    /// A node's SP change is not a payment or refund. A refused clear still produces Cancel.
    fn node_sp(&self, b: &Battle, node: &Row, row: &Row, uid: u32) -> Result<()> {
        let [prior, before, after] = self.sp;
        let delta: i64 = row.str(17)?.parse()?;
        let applied = row.num::<u8>(16)?;
        let source = row.num::<u32>(8)?;
        let valid = match node.str(7)? {
            CLEAR => {
                source == uid
                    && node.num::<u32>(12)? == uid
                    && after == 0
                    && match applied {
                        0 => delta == 0,
                        1 => delta < 0 && before.checked_add(delta) == Some(0),
                        _ => false,
                    }
            }
            // ModifySp (31D6738): at the cap or at 0, only part of the change takes effect.
            // A unit that has left gets nothing, and then neither has the node any success.
            "ModifySp" if applied == 0 => {
                let mut returns = b.rows("return57").iter().filter(|r| r.seq() > row.seq());
                let returned = returns.find(|r| r.0.get(5..7) == node.0.get(5..7));
                node.num::<u32>(11)? == source
                    && receives(b, node, uid)?
                    && delta == 0
                    && self.sp_seq < node.seq()
                    && returned.is_some_and(|r| r.0.get(7) == Some(&json!(0)))
            }
            "ModifySp" => {
                let amount: i64 = row.str(9)?.parse()?;
                let taken = row.num::<u32>(11)? == MINUS;
                let amount = if taken { -amount } else { amount };
                let over = if taken {
                    before < 0 && after == 0
                } else {
                    before > after
                };
                let clamped = prior.checked_add(amount) == Some(before)
                    && over
                    && prior.checked_add(delta) == Some(after);
                node.num::<u32>(11)? == source
                    && receives(b, node, uid)?
                    && [1, MINUS].contains(&row.num(11)?)
                    && applied == 1
                    && if taken { delta <= 0 } else { delta >= 0 }
                    && if self.sp_seq < node.seq() {
                        delta == 0 && amount > 0
                    } else {
                        clamped || delta == amount && before.checked_add(delta) == Some(after)
                    }
            }
            _ => false,
        };
        (valid && node.at() == row.at() && row.num::<u32>(MODIFIED)? == SP)
            .then_some(())
            .ok_or_else(|| unexplained(row))
    }
}

/// Whether GetActionTarget (315CB7C) can give this ModifySp the unit: as the target or the source of the
/// node, or as the target of the modifier whose events its list hears, which an outer node still applies.
fn receives(b: &Battle, node: &Row, uid: u32) -> Result<bool> {
    if [node.num(11)?, node.num(12)?].contains(&uid) {
        return Ok(true);
    }
    let lists = b.rows("list57");
    let Ok(at) = lists.binary_search_by_key(&node.num(5)?, Row::seq) else {
        return Ok(false);
    };
    let (list, outer) = (&lists[at], lists[at].get(6)?);
    let mut nodes = b.rows("node57").iter().rev();
    let applies = nodes.find(|row| row.seq() < list.seq() && row.0.get(5) == Some(outer));
    Ok(applies.is_some_and(|row| {
        let name = row.0.get(5..7);
        let returned = |end: &Row| end.seq() < list.seq() && end.0.get(5..7) == name;
        row.at() == node.at()
            && matches!(row.str(7), Ok("ApplyDamage" | "ApplyHeal"))
            && row.0.get(11) == node.0.get(11)
            && row.0.get(12) == Some(&json!(uid))
            && !b.rows("return57").iter().any(returned)
    }))
}

/// The nodes that cast an ability of a unit, 3302554, 330355C and 3368540.
const CASTS: [&str; 3] = [
    "TriggerAbility",
    "TriggerAbilityUseSelector",
    "TriggerEnemySkill",
];

/// The nodes that cast an ability or take the SP and the groups that hear of the end of a child, as long
/// as they run, each with the unit whose buff or group it is.
#[derive(Default)]
struct Calls<'a>(Vec<(&'a Row, u32)>);

impl<'a> Calls<'a> {
    fn enter(&mut self, row: &'a Row) -> Result<()> {
        let node = row.kind() == "node57";
        if !node || CASTS.contains(&row.str(7)?) || [CLEAR, "ModifySp"].contains(&row.str(7)?) {
            self.0.push((row, row.num(if node { 12 } else { 5 })?));
        }
        Ok(())
    }

    /// CheckExecute (33771BC) follows the row of its `node` with no other, and lets it run always, or if the
    /// previous one has succeeded or failed. One that does not run (33774D4) has no `return57`.
    fn gate(&mut self, b: &Battle, node: Option<&Row>, row: &Row) -> Result<()> {
        let one = "expected the gate of a node right after it, and only one";
        let node = node.ok_or_else(|| row.error(one))?;
        let name = row.slice(5..7)?;
        let message = format!("expected whether the node of seq {} runs", node.seq());
        row.check(
            row.seq() == node.seq() + 1 && row.at() == node.at() && node.slice(5..7)? == name,
            &message,
        )?;
        let call = self.0.last().filter(|(call, _)| call.seq() == node.seq());
        if call.is_none() {
            return Ok(());
        }
        let runs = row.num::<u8>(8)?;
        let expected = match (row.num::<u8>(7)?, node.num::<u8>(9)?) {
            (0, 0 | 1) => Some(1),
            (1, previous @ (0 | 1)) => Some(previous),
            (2, previous @ (0 | 1)) => Some(1 - previous),
            _ => None,
        };
        let returns =
            || (b.rows("return57").iter()).any(|end| end.slice(5..7).ok().as_ref() == Some(&name));
        row.check(expected == Some(runs) && (runs == 1 || !returns()), message)?;
        if runs == 0 {
            self.0.pop();
        }
        Ok(())
    }

    /// Any other node ends here too, and leaves the innermost call as it is.
    fn leave(&mut self, row: &Row) -> Result<()> {
        let name = row.slice(5..7)?;
        let pairs = [("node57", "return57"), ("child57", "childOut57")];
        let call = self.0.last();
        let call = call.filter(|(call, _)| pairs.contains(&(call.kind(), row.kind())));
        if call.is_some_and(|(call, _)| json!(call.0[5..7]) == name) {
            self.0.pop();
        }
        Ok(())
    }

    /// Whether the cast of `row` is within a call, which must be one of its own unit.
    fn within(&self, row: &Row, uid: u32, ability: u32) -> Result<bool> {
        self.0.last().map_or(Ok(false), |&(call, own)| {
            let at = call.seq();
            let text = format!("ability {ability} of uid {uid} casts within seq {at} of uid {own}");
            // The source can cast at the target: _ownerType 3302620, _sourceType 3303660.
            let source = || Ok::<_, Box<dyn Error>>(call.num::<u32>(11)? == uid);
            let own = uid == own || CASTS.contains(&call.str(7)?) && source()?;
            row.check(own, text).map(|()| true)
        })
    }

    fn sp_node(&self) -> Option<&Row> {
        let &(call, _) = self.0.last()?;
        (call.kind() == "node57" && [CLEAR, "ModifySp"].contains(&call.str(7).ok()?))
            .then_some(call)
    }
}

/// The skill casts and the replaced attacks, each at the modifier that takes its SP. The records of a
/// cast name no ability, so this follows every cast: a unit may run one, and its skill another.
fn skill_records(b: &Battle, in_battle: impl Fn(&Row) -> bool) -> Result<Records> {
    let kinds = [
        "allocate",
        "OnRecycle",
        "castSlot",
        "cast",
        "state",
        "effect",
        "castEnd",
        "abilityIn",
        "sp52",
        "damage",
        "add54",
        "buff56",
        "replace55",
        "node57",
        "gate57",
        "return57",
        "child57",
        "childOut57",
    ];
    let mut records = Vec::new();
    let mut calls = Calls::default();
    // The last one, until its gate comes.
    let mut node = None;
    let mut units: HashMap<u32, UnitSkill> = HashMap::new();
    let mut replacing = HashSet::new();
    let mut enemies = HashSet::new();
    for row in merged(b, &kinds, &in_battle) {
        match row.kind() {
            "allocate" if ENEMIES.contains(&row.str(6)?) => {
                enemies.insert(row.num::<u32>(5)?);
            }
            "OnRecycle" => {
                enemies.remove(&row.num::<u32>(5)?);
            }
            "child57" => {
                calls.enter(row)?;
                if row.str(7)? == GROUPED[1] {
                    units.entry(row.num(5)?).or_default().hears(b, row)?;
                }
            }
            "node57" => {
                calls.enter(row)?;
                node = Some(row);
            }
            "gate57" => calls.gate(b, node.take(), row)?,
            "return57" | "childOut57" => calls.leave(row)?,
            // Both attack groups report their own slot only after their chosen child starts.
            "castSlot"
                if matches!(
                    row.str(10)?,
                    "AbilityRandomGroup" | "AbilitySelectableGroup"
                ) && row.get(9)? == &json!(["attack"]) =>
            {
                let (uid, group) = (row.num(5)?, row.num(7)?);
                let unit = units.entry(uid).or_default();
                let slots = slots_of(b, row);
                let before = slots.iter().rev().find(|slot| slot.seq() < row.seq());
                if let Some(slot) = before.filter(|slot| slot.str(10).ok() == Some(GROUPED[1])) {
                    if row.str(10)? == "AbilityRandomGroup"
                        && parallel_attack(b, slot, &replacing)?
                        && unit.called.contains(&slot.num(7)?)
                    {
                        unit.called.push(group);
                        unit.slots.insert(group, row);
                        continue;
                    }
                }
                let child = unit.cast.take().filter(|cast| {
                    cast.slot.at() == row.at()
                        && !cast.buffs
                        && cast.payment.is_none()
                        && unit.casts(cast.ability)
                        // CastToTarget of the child decides whether either starts (30AB660, 3066B00).
                        && cast_of(b, cast.slot).is_some_and(|cast| cast.seq() < row.seq())
                });
                let missing = "group attack without a child cast in this step";
                let child = child.ok_or_else(|| row.error(missing))?;
                if row.str(10)? == "AbilitySelectableGroup" {
                    row.check(
                        !unit.casts(group)
                            && selected_attack(b, child.slot, row, &mut unit.selected, &in_battle)?,
                        missing,
                    )?;
                } else {
                    // The next random group cast can precede the previous one's castEnd.
                    row.check(child.slot.str(10)? != OWNER_ACTION, missing)?;
                    unit.called.push(group);
                }
                unit.slots.insert(group, row);
            }
            "castSlot" if *row.get(9)? != json!([]) => {
                row.check(
                    cast_of(b, row).is_some(),
                    "expected its own successful cast in this step",
                )?;
                let unit = units.entry(row.num(5)?).or_default();
                let paid = unit.replaced.filter(|(_, by)| by.is_none());
                if paid.is_some_and(|(paid, _)| adds(b, paid, row)) {
                    unit.replaced = None;
                }
                unit.slots.insert(row.num(7)?, row);
            }
            // An ability in no slot that nothing else casts is that of a skill. The attack of a
            // replacement has a row `cast`.
            "castSlot" => {
                let (uid, ability) = (row.num(5)?, row.num(7)?);
                let classes = [
                    "ActiveBuffAbility",
                    "Heal",
                    "MeleeAttack",
                    "RangedAttack",
                    "RangedAttackWithExtraActions",
                    "RangedHeal",
                    OWNER_ACTION,
                    WRAPPER,
                ];
                let deployed = b.rows("deploy").iter().any(|d| {
                    d.at() == row.at() && d.seq() > row.seq() && d.num::<u32>(10).ok() == Some(uid)
                });
                let starts = if calls.within(row, uid, ability)?
                    || deployed && row.str(10)? != "ActiveBuffAbility"
                    || parallel_attack(b, row, &replacing)?
                {
                    units.entry(uid).or_default().called.push(ability);
                    true
                } else if GROUPED.contains(&row.str(10)?)
                    || classes.contains(&row.str(10)?)
                        && !replacing.contains(&ability)
                        && !stands_in(b, row, uid, ability)
                {
                    let unit = units.entry(uid).or_default();
                    unit.cast_slot(b, row, uid, ability, enemies.contains(&uid))?;
                    if let Some(cast) = &mut unit.cast {
                        cast.appeared =
                            cast.buffs && (deployed || unit.appear_skill == Some(ability));
                    }
                    true
                } else {
                    cast_of(b, row).is_some()
                };
                if starts {
                    units.entry(uid).or_default().slots.insert(ability, row);
                }
            }
            // AppearSkill casts on leaving the born state, without paying SP (2A4ED10).
            "state" if row.slice(6..8)? == json!([7, 1]) => {
                let unit = units.entry(row.num(5)?).or_default();
                if let Some(cast) = &mut unit.cast {
                    let appears = cast.buffs || cast.wraps();
                    if appears && cast.payment.is_none() && cast.slot.at() == row.at() {
                        unit.appear_skill = Some(cast.ability);
                        cast.appeared = true;
                    }
                }
            }
            "cast" => {
                let (ability, uid) = (row.num(5)?, row.num(7)?);
                let unit = units.entry(uid).or_default();
                if row.num::<u8>(10)? == 0 {
                    unit.refuse(b, row, uid, ability)?;
                } else {
                    unit.slots
                        .retain(|&other, slot| other != ability || slot.at() == row.at());
                    unit.cast(row, uid, ability, &replacing)?;
                }
            }
            "effect" => {
                let (ability, uid): (u32, u32) = (row.num(5)?, row.num(6)?);
                let unit = units.entry(uid).or_default();
                let missing = format!("ability {ability} of uid {uid} takes effect without a cast");
                let slot = unit.slots.get(&ability);
                let wraps = slot.is_some_and(|slot| slot.str(10).ok() == Some(WRAPPER));
                row.check(!wraps, &missing)?;
                if let Some((_, fired)) = unit.casting.iter_mut().rfind(|(a, _)| *a == ability) {
                    *fired = true;
                } else {
                    row.check(
                        unit.called.contains(&ability)
                            || unit.strikes(ability)
                            || passive(b, row, uid, ability, &in_battle),
                        missing,
                    )?;
                }
            }
            "castEnd" => {
                let (ability, uid) = (row.num(5)?, row.num(6)?);
                let unit = units.entry(uid).or_default();
                unit.end(b, row, uid, ability, &replacing, &in_battle)?;
            }
            "abilityIn" if row.str(5)? == "DoDetach" => {
                let (uid, ability) = (row.num(6)?, row.num(7)?);
                let unit = units.get_mut(&uid);
                unit.map_or(Ok(()), |unit| unit.detach(row, uid, ability))?;
            }
            "sp52" => {
                let digits = row.str(6)?.trim_start_matches("0x");
                let unit = units.entry(row.num(5)?).or_default();
                unit.sp = [
                    unit.sp[1],
                    unit.sp[2],
                    u64::from_str_radix(digits, 16)? as i64,
                ];
                unit.sp_seq = row.seq();
            }
            // 303C144: a zero-lifetime grant ends during OnStart, before add54 can observe it.
            "buff56" if row.str(5)? == "OnStart" && row.str(13)? == "0" => {
                let uid = row.num(7)?;
                if row.num::<u32>(8)? == uid {
                    if let Some(cast) = &mut units.entry(uid).or_default().cast {
                        cast.instant |= cast.paid() && cast.slot.frame() == row.frame();
                    }
                }
            }
            "add54" => {
                let (uid, source) = (row.num(6)?, row.num(13)?);
                let unit = units.entry(uid).or_default();
                // AttachOrDetachSkill pays, attaches immediately, then switches mode without a cast.
                if let Some((paid, None)) = unit.replaced {
                    if uid == source
                        && row.at() == paid.at()
                        && b.rows("abilityIn").iter().any(|a| {
                            a.seq() == paid.seq() + 1
                                && a.at() == paid.at()
                                && a.str(5).ok() == Some("DoAttach")
                                && a.num::<u32>(6).ok() == Some(uid)
                        })
                        && restarts(b, paid, row, uid)
                    {
                        unit.replaced = None;
                    }
                }
                unit.buff(row, uid, source)?;
            }
            "replace55" => {
                let (uid, ability) = (row.num(5)?, row.num(6)?);
                units.entry(uid).or_default().replace(row, uid, ability)?;
                replacing.insert(ability);
            }
            "damage" if ![HP, EP].contains(&row.num(MODIFIED)?) => {
                let uid = row.num(5)?;
                let unit = units.entry(uid).or_default();
                if let Some(node) = calls.sp_node() {
                    unit.node_sp(b, node, row, uid)?;
                } else {
                    records.extend(unit.pay(row, uid)?);
                }
            }
            _ => {}
        }
    }
    let beside = units.values().filter(|unit| unit.beside.is_some());
    let first = beside.min_by_key(|unit| unit.beside.map(|(cast, _)| cast.seq()));
    first.map_or(Ok(()), UnitSkill::settled)?;
    let replaced = units.values().filter_map(|unit| unit.replaced);
    let unregistered = replaced.filter(|(_, by)| by.is_none());
    let first = unregistered.min_by_key(|(paid, _)| paid.seq());
    first.map_or(Ok(()), |(paid, _)| Err(unexplained(paid)))?;
    let finish = b.one("FinishGame")?;
    let casts = units.values().filter_map(|unit| unit.cast.as_ref());
    let casts = casts.filter(|cast| !cast.outlasts(b, finish));
    let first = casts.min_by_key(|cast| cast.slot.seq());
    let error = first.map(|cast| cast.slot.error("the cast of a skill does not end"));
    error.map_or(Ok(records), Err)
}

/// The changes of the HP by Entity.OnAttributeDirty 27C383C, which brings them below a maximum that has
/// become lower. Only the last probes tell them.
fn cut_records(b: &Battle, in_battle: impl Fn(&Row) -> bool) -> Result<Records> {
    const ATTRIBUTE_DIRTY: u32 = 0x27C3B7C;
    let mut records = Vec::new();
    let mut cuts = HashMap::new();
    for row in merged(b, &["hpIn56", "hpOut56"], in_battle) {
        let (uid, hp): (u32, i64) = (row.num(5)?, row.str(6)?.parse()?);
        if row.kind() == "hpIn56" {
            if row.num::<u32>(11)? == ATTRIBUTE_DIRTY {
                cuts.insert(uid, hp);
            }
        } else if let Some(before) = cuts.remove(&uid).filter(|&before| before != hp) {
            let after = hp;
            records.push(row.record(Event::Recover { uid, before, after })?);
        }
    }
    Ok(records)
}

/// The buffs, numbered within the battle. The start of one can bring others, whose rows come before
/// its own. One goes with its first `mark54`; the finish of one that is over marks it again. One that
/// pushes or has no lifetime takes a number too, but ends in its start and never gets a row `add54`.
fn buff_records(b: &Battle, in_battle: impl Fn(&Row) -> bool) -> Result<Records> {
    let mut records = Vec::new();
    // The unit of each buff, until it ends. None has one without `add54`.
    let mut targets = HashMap::new();
    // The numbers that a row has passed over, which come in the same call.
    let mut starting: Vec<(u32, &Row)> = Vec::new();
    let missing = |&(buff, by): &(u32, &Row)| {
        let native: u32 = by.num(match by.kind() {
            "buff56" => 6,
            "node56" => 8,
            _ => 5,
        })?;
        let expected = b.buffs + buff;
        Err::<(), _>(by.error(format_args!("buff {native}, expected {expected}")))
    };
    // A grant rejected by stacking can finish inside OnStart even with a positive lifetime.
    let added = b
        .rows("add54")
        .iter()
        .map(|r| r.num::<u32>(5))
        .collect::<Result<HashSet<_>>>()?;
    let mut finished = HashMap::new();
    for r in b.rows("buff56") {
        if r.str(5)? == "OnFinish" {
            finished.insert(r.num::<u32>(6)?, r);
        }
    }
    // Those of loading that have not ended yet. Their numbers wrap below that of the last one, as in
    // `BattleController::record`.
    let start = b.rows("StartGame").first().map_or(0, Row::seq);
    let mut loaded = HashMap::new();
    for row in merged(b, &["add54", "mark54"], |row| row.seq() < start) {
        let id = row.num::<u32>(5)?;
        if row.kind() == "add54" {
            loaded.insert(id, Some(row.num::<u32>(6)?));
        } else {
            loaded.remove(&id);
        }
    }
    for row in merged(b, &["add54", "mark54", "node56", "buff56"], in_battle) {
        let late = starting.first().filter(|(_, by)| by.at() != row.at());
        late.map_or(Ok(()), missing)?;
        let place = match row.kind() {
            "node56" if row.str(5)? == "Knockback" => 8,
            "buff56" if row.str(5)? == "OnStart" => {
                let id = row.num::<u32>(6)?;
                if row.str(13)? != "0"
                    && (added.contains(&id)
                        || !finished.get(&id).is_some_and(|end| {
                            end.at() == row.at()
                                && end.seq() > row.seq()
                                && row.0[7..13] == *end.0.get(7..13).unwrap_or_default()
                        }))
                {
                    continue;
                }
                6
            }
            "node56" | "buff56" => continue,
            _ => 5,
        };
        let native: u32 = row.num(place)?;
        let buff = native.wrapping_sub(b.buffs);
        let instant = place != 5;
        if instant && targets.contains_key(&buff) {
            continue;
        }
        if row.kind() != "mark54" {
            let next = (targets.len() + starting.len()) as u32 + 1;
            if let Some(place) = starting.iter().position(|&(other, _)| other == buff) {
                starting.remove(place);
            } else {
                let expected = b.buffs + next;
                row.check(
                    buff >= next,
                    format_args!("buff {native}, expected {expected}"),
                )?;
                starting.extend((next..buff).map(|other| (other, row)));
            }
            if instant {
                targets.insert(buff, None);
                continue;
            }
            let uid = row.num(6)?;
            targets.insert(buff, Some(uid));
            records.push(row.record(Event::BuffOn {
                uid,
                buff,
                source: row.num(13)?,
                key: row.str(8)?.into(),
            })?);
            continue;
        }
        let target = if native <= b.buffs {
            loaded.get_mut(&native)
        } else {
            targets.get_mut(&buff)
        };
        let target =
            target.ok_or_else(|| row.error(format_args!("buff {native} without add54")))?;
        if let Some(uid) = target.take() {
            records.push(row.record(Event::BuffOff { uid, buff })?);
        }
    }
    starting.first().map_or(Ok(()), missing)?;
    Ok(records)
}

/// Where BattleRandomWrapper.Range returns to AbilityRandomGroup._SelectAbilityForRandom and
/// UberAnimationEffectEmitter._CalculatePlayIndex, which choose from 0 on.
const FROM_ZERO: [u32; 2] = [0x30666b0, 0x3136f30];
/// Where it returns to TileSelector.OnPostFilter.
const SHUFFLES: u32 = 0x2b3b6e4;
/// Where RandomExtensions.Range returns to Shuffle (68E42BC), which calls it without the wrapper.
const SHUFFLES_FIRST: u32 = 0x68e42c0;

/// OnPostFilter swaps each place of a list in turn with one from there to the end (2B3B688-2B3B79C), all
/// in one go: a sample and its choice for each, but only the choice for the last. `rng[i]` is that for `lo`.
/// Shuffle does so for the first places (68E4204-68E4504). How many is not in the rows, only not `whole`.
fn in_turn(rng: &[Row], i: usize, lo: u32, hi: u32, whole: bool) -> bool {
    let (row, lo, last) = (&rng[i], lo as usize, hi.saturating_sub(1) as usize);
    let start = (i + usize::from(lo == last)).checked_sub(2 * lo + 1);
    let rows = start.and_then(|start| rng.get(start..=if whole { start + 2 * last } else { i }));
    rows.is_some_and(|rows| {
        rows.iter().enumerate().all(|(at, other)| {
            let place = at / 2;
            other.seq() == rows[0].seq() + at as u64
                && other.at() == row.at()
                && other.0.get(5) == row.0.get(5)
                && other.0.get(10) == row.0.get(10)
                && if at % 2 == 1 || place == last {
                    other.0.get(6..8) == Some(&[json!("Next"), json!([place, hi])][..])
                } else {
                    other.0.get(6) == Some(&json!("Sample"))
                }
        })
    })
}

/// Next (98168D4) and NextDouble (9816A84) get their number from Sample, whose row is the one before. Next
/// returns the only number of a range without it (98168E8). `slot` is that of the last sample.
fn sampled(rng: &[Row], i: usize, slot: u32) -> Result<()> {
    let row = &rng[i];
    if row.str(6)? == "Next" {
        let (lo, hi) = row.words(7)?;
        let only = lo.checked_add(1) == Some(hi);
        let whole = *row.get(10)? == json!([format!("Range:{SHUFFLES}")]);
        let shuffles = whole || row.num::<u32>(9)? == SHUFFLES_FIRST;
        row.check(
            (!only || row.num::<u32>(8)? == lo && row.slice(11..13)? == json!([slot, slot]))
                && (!shuffles || in_turn(rng, i, lo, hi, whole)),
            "integer choice disagrees with Sample",
        )?;
        if only {
            return Ok(());
        }
    }
    let sample = i.checked_sub(1).map(|i| &rng[i]);
    row.check(
        sample.is_some_and(|sample| {
            sample.0.get(5..7) == Some(&[json!(0), json!("Sample")][..])
                && sample.at() == row.at()
                && sample.0.get(10..13) == row.0.get(10..13)
                && (row.0[6] != "NextDouble" || sample.0.get(8) == row.0.get(8))
        }),
        "expected the sample of this number right before it",
    )
}

/// AbstractBasicAttack.OnCastStart (30194E0) draws while its cast starts, so the rows of that cast stand
/// right beside the two of the draw.
fn draws_hit(b: &Battle, draw: &Row) -> bool {
    let beside = |kind: &str, seq: u64| {
        let mut rows = b.rows(kind).iter();
        rows.find(|row| row.seq() == seq && row.at() == draw.at())
    };
    let seq = draw.seq();
    let slot = beside("castSlot", seq - 1);
    let (Some(slot), Some(next)) = (slot, beside("rng", seq + 1)) else {
        return false;
    };
    beside("cast", seq + 2).is_some_and(|cast| {
        matches!(slot.str(10), Ok("MeleeAttack" | "RangedAttack"))
            && next.0.get(5..7) == Some(&[json!(0), json!("NextDouble")][..])
            && next.0.get(8) == draw.0.get(8)
            && next.0.get(10..13) == draw.0.get(10..13)
            && [slot.0.get(7), slot.0.get(10), slot.0.get(5)]
                == [cast.0.get(5), cast.0.get(6), cast.0.get(7)]
            && cast.0.get(10..12) == Some(&[json!(1), json!(draw.frame())][..])
    })
}

/// AbilityRandomGroup._SelectAbilityForRandomWithConfigurableProb (30667B8) draws for its weights by
/// UniformWithWeight (68E6788), whose RandomExtensions.Value returns the number (3B38940). Then the choice
/// starts its cast at once, and after it that of the group.
fn weighs(b: &Battle, draw: &Row, value: &Row) -> bool {
    const VALUE: u32 = 0x3b38940;
    let mut slots = b.rows("castSlot").iter();
    let first = slots.find(|slot| slot.seq() == value.seq() + 1 && slot.at() == draw.at());
    first.is_some_and(|first| {
        let slots = slots_of(b, first);
        let mut slots = slots.iter().filter(|slot| slot.seq() > first.seq());
        let chosen = slots.find(|slot| slot.0.get(9) != Some(&json!([])));
        value.num::<u32>(9).ok() == Some(VALUE)
            && [draw, value].map(|row| row.0.get(10)) == [Some(&json!([])); 2]
            && chosen.is_some_and(|slot| {
                slot.0.get(9..11) == Some(&[json!(["attack"]), json!("AbilityRandomGroup")][..])
            })
    })
}

/// The draws for the delay and the position of a summoned enemy: BattleRandomWrapper.Range in the node that
/// starts its coroutine, and in that coroutine after its `spawnOut`.
fn summons(b: &Battle, draw: &Row) -> bool {
    if drawn_for(draw, SUMMON_DELAY) {
        let nodes = b.rows("node57");
        let node = nodes[..nodes.partition_point(|row| row.seq() < draw.seq())].last();
        let mut starts = b.rows("iterOut").iter();
        let node = node.filter(|node| node.at() == draw.at());
        return node.is_some_and(|node| node.str(7).ok() == Some("SummonEnemiesFollowMyRoute"))
            && starts.any(|row| {
                row.seq() == draw.seq() + 2 && row.at() == draw.at() && is_summon(row, [0, 1, 1])
            });
    }
    let at = SUMMON_OFFSET.iter().position(|&at| drawn_for(draw, at));
    at.is_some_and(|at| {
        let mut outs = b.rows("spawnOut").iter();
        let seq = draw.seq() - 1 - 2 * at as u64;
        outs.any(|out| out.seq() == seq && out.at() == draw.at())
            && (b.spawn_returns.iter()).any(|row| row.seq() == seq + 5)
    })
}

/// The draws of `randomImp`, the stream 0 of the probe. The simulator has no use for the numbers of
/// `randomTrivial` (1), and its rows of the enemies show those of the map (2). Every method of the
/// stream takes its number from one `Sample`, whose row shows its slot and the next: 0, then 1 to 55 in
/// turn (9816734-75C).
fn draw_records(b: &Battle, in_battle: impl Fn(&Row) -> bool) -> Result<Records> {
    let mut records = Vec::new();
    let rng = b.rows("rng");
    let mut draws = 0u32;
    for (i, row) in rng.iter().enumerate().filter(|(_, row)| in_battle(row)) {
        if row.num::<u8>(5)? != 0 {
            continue;
        }
        let expected = draws.checked_sub(1).map_or(0, |before| before % 55 + 1);
        if row.str(6)? != "Sample" {
            sampled(rng, i, expected)?;
            continue;
        }
        let index = draws;
        draws += 1;
        let slot: u32 = row.num(11)?;
        row.check(
            slot == expected,
            format_args!("draw {index} in slot {slot}, expected {expected}"),
        )?;
        let (end, step): (u32, u32) = (row.num(12)?, slot % 55 + 1);
        row.check(
            end == step,
            format_args!("draw {index} ends in slot {end}, expected {step}"),
        )?;
        let (low, high) = row.words(8)?;
        let value = f64::from_bits((u64::from(high) << 32) | u64::from(low));
        row.check(
            (0.0..1.0).contains(&value),
            format_args!("draw {index} is {value}, expected one from 0 to 1"),
        )?;
        // Group selection and shuffling use Next, not a traced Dice roll. Verify the raw result.
        let by = row.get(10)?;
        let from = |at: u32| *by == json!([format!("Range:{at}")]);
        let zero = FROM_ZERO.into_iter().any(from);
        let range = zero || from(SHUFFLES);
        if row.num::<u32>(9)? == 0x981691c && (range || *by == json!([])) {
            if let Some(next) = rng
                .get(i + 1)
                .filter(|r| r.seq() == row.seq() + 1 && r.at() == row.at())
            {
                if next.str(6)? == "Next"
                    && (range
                        || matches!(next.num::<u32>(9)?, 0x68e5a94 | 0x68e2d4c | SHUFFLES_FIRST))
                {
                    let (lo, hi) = next.words(7)?;
                    let twin = rng.get(i + 2).is_some_and(|other| {
                        other.0.get(5..7) == next.0.get(5..7)
                            && other.0.get(10..13) == next.0.get(10..13)
                    });
                    row.check(
                        next.num::<u8>(5)? == 0
                            && next.slice(10..13)? == row.slice(10..13)?
                            && !twin
                            // Next takes no sample for fewer than two numbers (98168E8).
                            && hi.checked_sub(lo).is_some_and(|width| width >= 2)
                            && next.num::<u32>(8)? == lo + (value * f64::from(hi - lo)) as u32
                            && (!zero || lo == 0),
                        "integer choice disagrees with Sample",
                    )?;
                    continue;
                }
            }
        }
        // The simulator records only what Dice draws.
        let value_row = rng.get(i + 1).filter(|next| {
            next.seq() == row.seq() + 1
                && next.at() == row.at()
                && next.0.get(5..7) == Some(&[json!(0), json!("NextDouble")][..])
        });
        if value_row.is_some_and(|next| weighs(b, row, next) || summons(b, row)) {
            continue;
        }
        let consumer = match row.get(10)?.get(0).and_then(Value::as_str) {
            // The call in Nodes.Evade.Execute (31D8D70).
            Some("Dice:52268476") => "evade",
            // ProbAdditionNextAtkTalent and ProbReplaceNextAtkTalent (2A81934, 2A822F8).
            Some("Dice:44570936" | "Dice:44573436") => "talent",
            // 30196CC, for a hit rate below 1.
            Some("Dice:50435792") if draws_hit(b, row) => "AbstractBasicAttack",
            // The probe's Dice trampoline moves between launches; identify its direct caller.
            Some(name)
                if name.starts_with("Dice:")
                    && b.rows("node56").iter().any(|node| {
                        node.seq() + 1 == row.seq()
                            && node.at() == row.at()
                            && node.str(5).ok() == Some("Dice")
                    }) =>
            {
                "Dice"
            }
            _ => return Err(row.error("a draw for something that the simulator does not have")),
        };
        records.push(row.record(Event::Draw {
            index,
            // RandomExtensions.Range 3B389A4 with 0 and 1.
            value: (value as f32).to_bits(),
            consumer: consumer.into(),
        })?);
    }
    Ok(records)
}

fn spawn_records(
    b: &Battle,
    in_battle: impl Fn(&Row) -> bool,
    spawns: &mut HashMap<u32, Spawn>,
) -> Result<Records> {
    let mut records = Vec::new();
    let mut enemies = HashSet::new();
    for row in b.rows("allocate") {
        if !in_battle(row) {
            continue;
        }
        match row.str(6)? {
            class if ENEMIES.contains(&class) => {
                let uid: u32 = row.num(5)?;
                row.check(
                    enemies.insert(uid),
                    format_args!("duplicate Enemy allocation for uid {uid}"),
                )?;
            }
            "Character" | "PreviewCursor" => {
                records.push(row.record(Event::Allocate { uid: row.num(5)? })?)
            }
            // _BuildAtInternal (2B5ED40) then presets it in the same step.
            "Trap" => {
                let mut presets = b.rows("preset").iter();
                let own = |preset: &Row| preset.0.get(5..7) == row.0.get(5..7);
                row.check(
                    presets.any(|p| p.seq() > row.seq() && p.at() == row.at() && own(p)),
                    "expected the preset of the trap in its step",
                )?;
                records.push(row.record(Event::Allocate { uid: row.num(5)? })?)
            }
            class if PROJECTILES.contains(&class) => {
                records.push(row.record(Event::Allocate { uid: row.num(5)? })?)
            }
            class => {
                return Err(row.error(format_args!(
                    "class {class}, expected Character, Enemy, PreviewCursor or one of {PROJECTILES:?}"
                )));
            }
        }
    }
    for row in b.rows("allocate").iter().filter(|r| !in_battle(r)) {
        row.check(
            row.str(6)? != "PreviewCursor",
            "preview allocation outside the battle",
        )?;
    }

    let mut routes = HashMap::new();
    let mut levels = HashSet::new();
    for row in b.rows("routeIndex") {
        let (id, index): (i64, usize) = (row.num(5)?, row.num(7)?);
        let extra = row.get(6)?.as_bool();
        row.check(
            extra.is_some() && !routes.contains_key(&id) && levels.insert((extra, index)),
            "routeIndex must map a unique route to a unique index of the level or extra routes",
        )?;
        routes.insert(id, index);
    }

    let returns = b.rows("spawnOut").iter().zip(&b.spawn_returns);
    let summoned: HashSet<_> = returns
        .filter(|(_, after)| after.0.get(7) == Some(&json!(SUMMONS)))
        .map(|(out, _)| out.num::<u32>(5))
        .collect::<Result<_>>()?;
    let mut order = Vec::new();
    let mut inner = HashMap::new();
    let mut outer = HashMap::new();
    for row in b.rows("CreateEnemy") {
        let uid: u32 = row.num(5)?;
        let (key, route, position) = (row.str(6)?, row.num::<i64>(8)?, row.words(9)?);
        match row.num::<i64>(7)? {
            5 => {
                let route_index = routes.get(&route).copied();
                row.check(
                    route_index.is_some() != summoned.contains(&uid),
                    format_args!("unmapped route {route}, or a summoned enemy on one of the level"),
                )?;
                row.check(!spawns.contains_key(&uid), "duplicate uid")?;
                row.check(
                    enemies.contains(&uid),
                    format_args!("expected Enemy allocation for uid {uid}"),
                )?;
                order.push(uid);
                spawns.insert(
                    uid,
                    Spawn {
                        frame: row.frame(),
                        key: key.into(),
                        route_index,
                        position,
                        unharmful: row.0.get(12).and_then(|options| options.get(0))
                            == Some(&json!(1)),
                    },
                );
                inner.insert(uid, row);
            }
            6 => {
                let spawn = spawns
                    .get(&uid)
                    .ok_or_else(|| row.error("no matching 5-argument CreateEnemy"))?;
                row.check(
                    (
                        spawn.frame,
                        spawn.key.as_str(),
                        spawn.route_index.map(|index| index as i64),
                        spawn.position,
                    ) == (row.frame(), key, Some(route), position)
                        && inner[&uid].at() == row.at()
                        && outer.insert(uid, row).is_none(),
                    "expected one matching 6-argument CreateEnemy",
                )?;
            }
            n => return Err(row.error(format_args!("arity {n}"))),
        }
    }
    if outer.len() + summoned.len() != spawns.len() || spawns.len() != enemies.len() {
        return Err(format!(
            "{} CreateEnemy pairs for {} of {} Enemy allocations",
            outer.len(),
            spawns.len(),
            enemies.len()
        )
        .into());
    }

    let mut feet = HashSet::new();
    for row in b.rows("foot") {
        let uid: u32 = row.num(5)?;
        let create = inner
            .get(&uid)
            .ok_or_else(|| row.error("foot without CreateEnemy"))?;
        row.check(
            feet.insert(uid) && row.at() == create.at() && row.seq() < create.seq(),
            "expected one foot before its CreateEnemy, same frame and phase",
        )?;
        records.push(row.record(Event::Foot {
            uid,
            offset: row.words(8)?,
        })?);
    }
    if feet.len() != spawns.len() {
        return Err(format!("{} feet for {} spawns", feet.len(), spawns.len()).into());
    }

    let spawn_outs = b.rows("spawnOut");
    if spawn_outs.len() != order.len() || b.spawn_returns.len() != order.len() {
        return Err(format!(
            "{} spawnOut and {} _DoSpawn resumes for {} CreateEnemy pairs",
            spawn_outs.len(),
            b.spawn_returns.len(),
            order.len()
        )
        .into());
    }
    for ((row, after), uid) in spawn_outs.iter().zip(&b.spawn_returns).zip(&order) {
        let create = if summoned.contains(uid) {
            inner[uid]
        } else {
            outer[uid]
        };
        row.check(
            row.num::<u32>(5)? == *uid && create.at() == row.at() && create.seq() < row.seq(),
            format_args!(
                "spawnOut must follow CreateEnemy seq {} with its uid, frame and phase",
                create.seq()
            ),
        )?;
        let spawn = &spawns[uid];
        let Some(route_index) = spawn.route_index else {
            continue;
        };
        records.push(after.record(Event::Spawn {
            uid: *uid,
            prefab_key: spawn.key.clone(),
            route_index,
            position: spawn.position,
            counts: b.counts(after)?,
        })?);
    }

    for row in b.rows("sample") {
        let uid = row.num(5)?;
        row.check(spawns.contains_key(&uid), "sample of an unspawned uid")?;
        records.push(row.record(Event::Tick {
            uid,
            state: row.num(6)?,
            cursor_index: row.num(7)?,
            position: row.words(8)?,
            velocity: row.words(9)?,
        })?);
    }
    Ok(records)
}

fn finish_records(b: &Battle, spawns: &HashMap<u32, Spawn>) -> Result<Records> {
    let mut records = Vec::new();
    let mut changes = b.rows("SetLifePoint").iter();
    let mut outs = b.rows("lifeOut").iter();
    let mut finished = HashSet::new();
    let mut last = 0;
    if b.rows("FinishMe").len() != b.rows("OnFinish").len() {
        return Err("unequal FinishMe and OnFinish counts".into());
    }
    for (finish, enter) in b.rows("FinishMe").iter().zip(b.rows("OnFinish")) {
        let uid = finish.num(5)?;
        let reason = finish.num::<i32>(6)?;
        let position = finish.words(9)?;
        finish.check(
            spawns.contains_key(&uid)
                && finished.insert(uid)
                && matches!(reason, 1 | 2 | 8)
                && enter.slice(5..7)? == json!([uid, reason])
                && last < finish.seq()
                && finish.seq() < enter.seq()
                && finish.at() == enter.at(),
            "expected FinishMe(1, 2 or 8) -> OnFinish for one spawned UID",
        )?;
        last = enter.seq();
        // IfReasonIsDeath 2B88AB0: HP_ZERO and HP_ZERO_WITH_NO_SOURCE.
        if reason != 1 {
            records.push(finish.record(Event::Death {
                uid,
                position,
                counts: b.counts(finish)?,
            })?);
            continue;
        }
        // 2B8D194: it takes no life, and nothing hears of its exit.
        if spawns[&uid].unharmful {
            continue;
        }
        let change = changes
            .next()
            .ok_or_else(|| finish.error("missing SetLifePoint"))?;
        let after = outs.next().ok_or_else(|| finish.error("missing lifeOut"))?;
        let life = after.life(5)?;
        after.check(
            change.slice(5..7)? == json!([life, 0])
                && last < change.seq()
                && change.seq() < after.seq()
                && change.at() == after.at()
                && finish.at() == after.at(),
            "expected OnFinish -> SetLifePoint -> lifeOut",
        )?;
        last = after.seq();
        records.push(after.record(Event::Finish {
            uid,
            position,
            counts: b.counts(after)?,
            life,
        })?);
    }
    if changes.next().is_some() || outs.next().is_some() {
        return Err("unmatched life change".into());
    }
    Ok(records)
}

fn recycle_records(b: &Battle, start: &Row, spawns: &HashMap<u32, Spawn>) -> Result<Records> {
    let mut records = Vec::new();
    let recycles = (b.rows("OnRecycle"), b.rows("_OnEnemyRecycled"));
    if recycles.0.len() != recycles.1.len() {
        return Err("unequal OnRecycle and _OnEnemyRecycled counts".into());
    }
    let mut last = 0;
    let mut recycled = HashSet::new();
    for (row, after) in recycles.0.iter().zip(recycles.1) {
        after.check(
            last < row.seq()
                && row.seq() < after.seq()
                && row.at() == after.at()
                && ENEMIES.contains(&after.str(7)?),
            format_args!(
                "expected OnRecycle seq {} then _OnEnemyRecycled for an Enemy",
                row.seq()
            ),
        )?;
        last = after.seq();
        // Loading recycles one temporary instance per template before StartGame.
        if row.seq() < start.seq() {
            row.check(
                row.phase()?.is_none(),
                "expected a temporary recycle before the first tick",
            )?;
            continue;
        }
        let uid = row.num(5)?;
        row.check(
            spawns.contains_key(&uid) && recycled.insert(uid),
            "expected one recycle of a spawned uid",
        )?;
        records.push(after.record(Event::Recycle {
            uid,
            counts: b.counts(after)?,
        })?);
    }
    Ok(records)
}

fn wave_records(b: &Battle) -> Result<Records> {
    let mut records = Vec::new();
    for row in b.rows("wave") {
        records.push(row.record(Event::Wave {
            index: row.num(5)?,
            start: true,
        })?);
    }
    for row in b.rows("post") {
        match row.num::<i64>(6)? {
            0 => {}
            1 => records.push(row.record(Event::Wave {
                index: row.num(5)?,
                start: false,
            })?),
            n => return Err(row.error(format_args!("post entering {n}, expected 0 or 1"))),
        }
    }
    for row in b.rows("dispatchAction") {
        let item = row.get(8)?;
        let action_type = item
            .get(0)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| row.error("field 8: expected the action type first"))?;
        records.push(row.record(Event::Action {
            wave: row.num(5)?,
            fragment: row.num(6)?,
            queue_index: row.num(7)?,
            action_type,
        })?);
    }
    Ok(records)
}

fn project(b: &Battle, input: Input) -> Result<Trace> {
    if let Some(row) = INTERVENTIONS.iter().find_map(|kind| b.rows(kind).first()) {
        return Err(row.error("the probe changed this battle, expected an untouched one"));
    }
    let (header, start, end, result) = header(b, input)?;
    let window = b.battle_window(start, end)?;
    let in_battle = |row: &Row| window.contains(&row.seq());
    let mut records = unit_records(b, start, in_battle)?;
    // The hook also sees the calls that return at once, for the battle is over (26D46AC).
    let ended = |event: &Event, seq| matches!(event, Event::CostMod { .. }) && seq > end.seq();
    records.retain(|(seq, record)| !ended(&record.event, *seq));
    records.extend(skill_records(b, in_battle)?);
    records.extend(cut_records(b, in_battle)?);
    records.extend(buff_records(b, in_battle)?);
    records.extend(draw_records(b, in_battle)?);
    let mut spawns = HashMap::new();
    records.extend(spawn_records(b, in_battle, &mut spawns)?);
    records.extend(finish_records(b, &spawns)?);
    records.extend(recycle_records(b, start, &spawns)?);
    records.extend(wave_records(b)?);
    records.push(end.record(Event::FinishGame {
        result,
        life: end.life(7)?,
        counts: b.counts(end)?,
    })?);

    // Stable: a damage and its cancel share one row.
    records.sort_by_key(|&(seq, _)| seq);
    if let Some(pair) = records.windows(2).find(|w| {
        let cancelled = matches!(
            (&w[0].1.event, &w[1].1.event),
            (Event::Damage { .. }, Event::Cancel { .. })
        );
        w[0].0 > w[1].0 || w[0].0 == w[1].0 && !cancelled || w[0].1.frame > w[1].1.frame
    }) {
        if pair[0].0 == pair[1].0 {
            return Err(format!("duplicate seq {}", pair[1].0).into());
        }
        return Err(format!("frame decreases at seq {}", pair[1].0).into());
    }
    Ok(Trace {
        header,
        records: records.into_iter().map(|(_, record)| record).collect(),
    })
}

/// Validates every input before replacing the `.trace` files of `dir`, which holds nothing else.
fn rewrite(dir: &Path, files: &[(String, String)]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut stale = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if !path.is_file() || path.extension() != Some("trace".as_ref()) {
            return Err(format!(
                "{}: the reference directory holds only .trace files",
                path.display()
            )
            .into());
        }
        stale.push(path);
    }
    for path in stale {
        fs::remove_file(path)?;
    }
    for (name, text) in files {
        fs::write(dir.join(name), text)?;
    }
    Ok(())
}

fn render(battle: &Battle, case: &Value, task: &Value) -> Result<String> {
    if case["stageId"] != battle.stage || task["stage_id"] != battle.stage {
        return Err("input stage mismatch".into());
    }
    let trace = project(battle, inputs(battle, case, task)?)?;
    let text = trace.to_string();
    if Trace::parse(&text)? != trace {
        return Err("the written trace parses differently".into());
    }
    Ok(text)
}

fn extract(dir: &Path, selection: Option<(usize, &[&str])>) -> Result<Vec<(String, String)>> {
    let run = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid run name")?;
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
    let queue: Value = serde_json::from_slice(&fs::read(dir.join("queue.json"))?)?;
    let listed;
    let (first, stages) = if let Some(selected) = selection {
        selected
    } else {
        let cases = manifest["cases"].as_array().ok_or("missing cases")?;
        if cases.is_empty() || queue.as_array().map(Vec::len) != Some(cases.len()) {
            return Err("expected one queue entry per case".into());
        }
        listed = cases
            .iter()
            .map(|case| {
                case["stageId"]
                    .as_str()
                    .filter(|s| !s.is_empty() && !s.contains(['/', '\\']))
                    .ok_or("invalid stage id")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        (0, listed.as_slice())
    };
    let path = dir.join("probe/events.jsonl");
    let reader = BufReader::new(fs::File::open(&path)?);
    let battles =
        read_run(reader, first, stages).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut files = Vec::new();
    for (offset, battle) in battles.into_iter().enumerate() {
        let i = first + offset;
        let name = format!("{run}.{i}.{}.trace", stages[offset]);
        match battle.and_then(|b| render(&b, &manifest["cases"][i], &queue[i])) {
            Ok(text) => files.push((name, text)),
            Err(e) if selection.is_none() => eprintln!("{name}: {e}"),
            Err(e) => return Err(format!("{name}: {e}").into()),
        }
    }
    Ok(files)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [mode, run, out] = args.as_slice() {
        if mode == "--batch" {
            let files = extract(Path::new(run), None)?;
            if files.is_empty() {
                return Err("no complete battles".into());
            }
            fs::create_dir(out)?;
            for (name, text) in files {
                fs::write(Path::new(out).join(name), text)?;
            }
            return Ok(());
        }
    }
    let [root, out] = args.as_slice() else {
        return Err(
            "usage: extract <raw root> <reference dir> | --batch <run dir> <new trace dir>".into(),
        );
    };
    let mut files = Vec::new();
    for &(run, first, stages) in RUNS {
        files.extend(extract(&Path::new(root).join(run), Some((first, stages)))?);
    }
    let out = Path::new(out);
    let (reordered, files): (Vec<_>, _) = files
        .into_iter()
        .partition(|(n, _)| REORDERED.contains(&n.as_str()));
    rewrite(out, &files)?;
    rewrite(&out.with_file_name("contact_order"), &reordered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(value: Value) -> Row {
        Row(serde_json::from_value(value).unwrap())
    }

    // Opening rows from 120-r2a:9, reduced to two hosts. Neither has to deploy.
    fn paired() -> (Battle, Value, Value) {
        let mut b = sample(
            1,
            &[
                r#"[1101902,9,0,"pre","card",2147483842,0,1,["300647710720","0"],0]"#,
                r#"[1101932,9,0,"pre","card",2147483845,0,1,["300647710720","0"],0]"#,
                r#"[1101973,9,0,"pre","card",1073742018,0,1,["21474836480","0"],0]"#,
                r#"[1101997,9,0,"pre","card",1073742021,0,1,["21474836480","0"],0]"#,
            ],
        )
        .unwrap();
        b.rows.get_mut("StartGame").unwrap()[0].0[0] = json!(1102000);
        let mut case = json!({"stageId":"test","squad":[],"operations":[]});
        let mut troop = json!({"chars":{}});
        for (inst, key, skill) in [
            (194, "char_254_vodfox", "skchr_vodfox_2"),
            (197, "char_108_silent", "skchr_silent_2"),
        ] {
            let skin = format!("{key}#2");
            case["squad"].as_array_mut().unwrap().push(json!({
                "charInstId":inst,"level":80,"phase":2,"potentialRank":0,"skinId":skin,
                "skillIndex":1,"skillId":skill,"skillLvl":7,"uniequipId":"","isAssistChar":false,"tmplId":null
            }));
            troop["chars"][inst.to_string()] = json!({
                "instId":inst,"charId":key,"level":80,"evolvePhase":2,"potentialRank":0,"skin":skin,
                "favorPoint":0,"mainSkillLvl":7,"defaultSkillIndex":1,
                "skills":[null,{"skillId":skill,"unlock":true,"specializeLevel":0}]
            });
        }
        (b, case, troop)
    }

    fn convert(b: &Battle, case: &Value, troop: &Value) -> Result<String> {
        render(
            b,
            case,
            &json!({"stage_id":"test","task_data":{"troop":troop.to_string()}}),
        )
    }

    #[test]
    fn paired_cards_preserve_the_original_rows_without_adding_members() {
        let (b, case, troop) = paired();
        let text = convert(&b, &case, &troop).unwrap();
        assert_eq!(text.matches("member ").count(), 2);
        assert!(
            text.contains(
                "F 0\n\
            - card 2147483842 0 1 300647710720 0\n\
            - card 2147483845 0 1 300647710720 0\n\
            - card 1073742018 0 1 21474836480 0\n\
            - card 1073742021 0 1 21474836480 0\n\
            - start 10 99 8\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn paired_cards_require_the_complete_distinct_opening_and_no_later_use() {
        for (field, bad) in [
            (2, json!(1)),
            (3, json!(1)),
            (5, json!(1)),
            (5, json!(1073742022)),
            (5, json!(1073742018)),
            (6, json!(1)),
            (7, json!(2)),
            (8, json!(["-1", "0"])),
            (8, json!(["21474836480", "1"])),
            (9, json!(1)),
        ] {
            let (mut b, case, troop) = paired();
            b.rows.get_mut("card").unwrap()[3].0[field] = bad;
            assert!(convert(&b, &case, &troop).is_err(), "field {field}");
        }
        for missing in [0, 2, 3] {
            let (mut b, case, troop) = paired();
            b.rows.get_mut("card").unwrap().remove(missing);
            assert!(convert(&b, &case, &troop).is_err());
        }
        let (mut b, mut case, troop) = paired();
        b.rows.get_mut("card").unwrap().swap(2, 3);
        assert!(convert(&b, &case, &troop).is_err());
        b.rows.get_mut("card").unwrap().truncate(2);
        assert!(convert(&b, &case, &troop).is_err());
        let (mut b, _, _) = paired();
        b.rows.get_mut("card").unwrap().push(row(json!([
            1102010,
            9,
            1,
            5,
            "card",
            1073742021,
            1,
            2,
            ["21474836480", "0"],
            0
        ])));
        assert!(convert(&b, &case, &troop).is_err());
        let (mut b, _, _) = paired();
        let deploy = row(json!([
            1102010,
            9,
            1,
            5,
            "deploy",
            1073742021,
            1,
            [4, 3],
            1,
            0,
            1499,
            "Trap",
            []
        ]));
        b.rows.insert("deploy", vec![deploy]);
        assert!(convert(&b, &case, &troop).is_err());
        let (b, _, _) = paired();
        case["operations"] = json!([{"word":1,"op":0,"uniqueId":1073742021,"charId":"char_108_silent","row":4,"col":3,"direction":1}]);
        assert!(
            convert(&b, &case, &troop)
                .unwrap_err()
                .to_string()
                .contains("operation signature")
        );
    }

    #[test]
    fn paired_cards_require_unambiguous_deployed_hosts() {
        let (mut b, case, troop) = paired();
        let preset = row(json!([
            1102005,
            9,
            1,
            5,
            "preset",
            1499,
            "Character",
            "char_108_silent"
        ]));
        let deploy = row(json!([
            1102010,
            9,
            1,
            5,
            "deploy",
            2147483845u32,
            1,
            [4, 3],
            1,
            0,
            1499,
            "Character",
            []
        ]));
        b.rows.insert("preset", vec![preset]);
        b.rows.insert("deploy", vec![deploy]);
        convert(&b, &case, &troop).unwrap();
        let wrong = row(json!([
            1102006,
            9,
            1,
            5,
            "preset",
            1499,
            "Character",
            "char_254_vodfox"
        ]));
        b.rows.get_mut("preset").unwrap().push(wrong);
        assert!(convert(&b, &case, &troop).is_err());
        b.rows.get_mut("preset").unwrap().remove(0);
        assert!(convert(&b, &case, &troop).is_err());
    }

    #[test]
    fn paired_cards_need_a_reversible_host_and_a_real_selected_skill() {
        let (b, case, troop) = paired();
        for (field, bad) in [
            ("skillIndex", json!(0)),
            ("skillLvl", json!(6)),
            ("skillId", json!("skchr_vodfox_2")),
            ("isAssistChar", json!(true)),
            ("charInstId", json!(194)),
        ] {
            let mut other = case.clone();
            other["squad"][1][field] = bad;
            assert!(convert(&b, &other, &troop).is_err(), "{field}");
        }
        let mut wrong = troop.clone();
        wrong["chars"]["197"]["skills"][1]["skillId"] = json!("skchr_vodfox_2");
        assert!(convert(&b, &case, &wrong).is_err());
        let mut other = case.clone();
        other["squad"][1]["skillId"] = json!("skchr_vodfox_2");
        assert!(convert(&b, &other, &wrong).is_err()); // Both inputs agree, the table does not.
        let mut other = case.clone();
        let mut wrong = troop.clone();
        other["squad"][1]["skillIndex"] = json!(0);
        other["squad"][1]["skillId"] = json!("skcom_heal_up[3]");
        wrong["chars"]["197"]["skills"][0] =
            json!({"skillId":"skcom_heal_up[3]","unlock":true,"specializeLevel":0});
        assert!(convert(&b, &other, &wrong).is_err()); // Silent S1 has no token.
        let (mut b, mut case, mut troop) = paired();
        let id = (1u32 << 20) + 197;
        case["squad"][1]["charInstId"] = json!(id);
        let mut host = troop["chars"]["197"].take();
        host["instId"] = json!(id);
        troop["chars"][id.to_string()] = host;
        b.rows.get_mut("card").unwrap()[1].0[5] = json!(0x8000_0000u32 | id);
        assert!(convert(&b, &case, &troop).is_err());
    }

    fn resume(seq: u64, counts: [i64; 9]) -> Row {
        row(json!([
            seq,
            0,
            1,
            1,
            "iterOut",
            0,
            0,
            "_DoSpawn",
            0,
            2,
            1,
            "WaitForFixedUpdate",
            counts
        ]))
    }

    #[test]
    fn final_tick_includes_late_events_and_requires_one_boundary() {
        let start = row(
            json!([1, 0, 0, "pre", "StartGame", null, null, null, null, null, null, null, null,
            {"initialCost": 10, "maxCost": 99, "characterLimit": 8}]),
        );
        let finish = row(json!([2, 0, 1, 3, "FinishGame"]));
        let mut battle = Battle {
            stage: "test".into(),
            rows: HashMap::from([
                (
                    "animEvent",
                    vec![row(json!([3, 0, 1, 9, "animEvent", 11, 42]))],
                ),
                ("tickEnd", vec![row(json!([4, 0, 1, 9, "tickEnd"]))]),
                ("end", vec![row(json!([6, 0, 1, "outside", "end"]))]),
            ]),
            spawn_returns: vec![],
            ticks: 1,
            buffs: 0,
            result: None,
        };
        let window = battle.battle_window(&start, &finish).unwrap();
        let records = unit_records(&battle, &start, |r| window.contains(&r.seq())).unwrap();
        assert!(matches!(records[1].1.event, Event::AnimEvent { uid: 42 }));
        battle
            .rows
            .get_mut("tickEnd")
            .unwrap()
            .push(row(json!([5, 0, 1, 9, "tickEnd"])));
        assert!(battle.battle_window(&start, &finish).is_err());
        battle.rows.remove("tickEnd");
        assert!(battle.battle_window(&start, &finish).is_err());
    }

    #[test]
    fn a_bad_spawn_rejects_only_its_battle_but_a_sequence_gap_rejects_the_run() {
        let rows = br#"[1,0,1,7,"spawnOut",1908,[12,12,0,44,0,31,31,0,0]]
[2,0,1,7,"iterOut",0,4,"_DoSpawn",0,2,1,"WaitForFixedUpdate",[12,13,0,44,0,31,31,0,0]]
[3,1,1,7,"tick",1,1]"#;
        let battles = read_run(&rows[..], 0, &["a", "b"]).unwrap();
        assert!(
            battles[0]
                .as_ref()
                .err()
                .unwrap()
                .to_string()
                .contains("counts - spawnOut")
        );
        assert_eq!(battles[1].as_ref().unwrap().ticks, 1);
        assert!(
            read_run(
                &rows[rows.iter().position(|&b| b == b'\n').unwrap() + 1..],
                0,
                &["a", "b"]
            )
            .is_err()
        );
    }

    #[test]
    fn spawn_delta_rejects_overflow_with_row_context() {
        let counts = [i64::MAX, 0, 0, 0, 0, 0, 0, 0, 0];
        let before = row(json!([1, 0, 1, 1, "spawnOut", 7, counts]));
        let after = resume(2, [i64::MIN, 1, 0, 0, 0, 0, 0, 0, 0]);
        let error = spawn_return(&before, &after, SPAWN_DELTA)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("seq 2 iterOut") && error.contains("overflow"),
            "{error}"
        );
    }

    #[test]
    fn enemy_allocation_must_match_created_uid_not_just_count() {
        let battle = Battle {
            stage: "test".into(),
            rows: HashMap::from([
                (
                    "routeIndex",
                    vec![row(json!([1, 0, 1, 1, "routeIndex", 9, false, 0]))],
                ),
                (
                    "allocate",
                    vec![row(json!([2, 0, 1, 1, "allocate", 8, "Enemy"]))],
                ),
                (
                    "foot",
                    vec![row(json!([3, 0, 1, 1, "foot", 7, 0, 0, [0, 0]]))],
                ),
                (
                    "CreateEnemy",
                    vec![
                        row(json!([4, 0, 1, 1, "CreateEnemy", 7, "enemy", 5, 9, [0, 0]])),
                        row(json!([5, 0, 1, 1, "CreateEnemy", 7, "enemy", 6, 0, [0, 0]])),
                    ],
                ),
                ("spawnOut", vec![row(json!([6, 0, 1, 1, "spawnOut", 7]))]),
            ]),
            spawn_returns: vec![resume(7, SPAWN_DELTA)],
            ticks: 0,
            buffs: 0,
            result: None,
        };
        let error = spawn_records(&battle, |_| true, &mut HashMap::new())
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("Enemy allocation") && error.contains("uid 7"),
            "{error}"
        );
    }

    /// 120-r1a.8 #687250 and #953975: _DoSpawn 2A3C8AC-8EC and 2A3CAF4 keep the enemy of a branch out of the
    /// wave, unless its action forces it in.
    #[test]
    fn an_enemy_of_a_branch_counts_only_in_the_final_list() {
        const LEVEL: &str = "Activities/ACT21side/level_act21side_05";
        let run = |level: &str, route: &str, key: &str, wave: i64| {
            let index = route.rsplit(',').next().unwrap();
            let rows = format!(
                r#"[1,0,0,"pre","StartGame","{level}",1,0,"0"]
[2,0,0,"pre","routeIndex",0,{},0]
[3,0,0,"pre","routeIndex",25,{route}]
[4,0,1,7,"allocate",1908,"Enemy"]
[5,0,1,7,"foot",1908,0,0,[0,0]]
[6,0,1,7,"CreateEnemy",1908,"{key}",5,25,[0,0]]
[7,0,1,7,"CreateEnemy",1908,"{key}",6,{index},[0,0]]
[8,0,1,7,"spawnOut",1908,[12,12,0,44,0,31,31,0,0]]
[9,0,1,7,"iterOut",0,4,"_DoSpawn",0,2,1,"WaitForFixedUpdate",[{wave},13,0,44,0,31,31,0,0]]"#,
                !route.starts_with("true"),
            );
            let battle = read_run(rows.as_bytes(), 0, &["a"])?.remove(0)?;
            spawn_records(&battle, |row| row.frame() > 0, &mut HashMap::new())
        };
        let error = |level: &str, route: &str, key: &str, wave: i64| {
            run(level, route, key, wave).err().map(|e| e.to_string())
        };
        let (enemy, other) = ("enemy_1283_sgkill", "enemy_1000_gopro");
        let records = run(LEVEL, "true,0", enemy, 12).unwrap();
        assert!(records.iter().any(|(_, record)| matches!(
            &record.event,
            Event::Spawn { uid: 1908, route_index: 0, counts, .. }
                if (counts.wave_enemies, counts.final_enemies) == (12, 13)
        )));
        assert!(run(LEVEL, "false,1", enemy, 13).is_ok());
        let forced = "Obt/Roguelike/ro4/level_rogue4_b-7";
        for (level, route, key, wave, expected) in [
            (LEVEL, "true,0", enemy, 13, "counts - spawnOut"),
            (LEVEL, "false,1", enemy, 12, "counts - spawnOut"),
            (
                LEVEL,
                "true",
                enemy,
                12,
                "seq 3 routeIndex: missing field 7",
            ),
            (LEVEL, "true,0", other, 12, "expected an action of a branch"),
            (LEVEL, "true,1", enemy, 12, "expected an action of a branch"),
            (
                forced,
                "true,20",
                "enemy_1430_lrrook",
                12,
                "expected an action of a branch",
            ),
        ] {
            let error = error(level, route, key, wave).unwrap_or_default();
            assert!(error.contains(expected), "{expected}\n{error}");
        }
        // The probe's row of a route can be cut short.
        let error = error(LEVEL, "0", enemy, 13).unwrap_or_default();
        assert!(error.contains("seq 3 routeIndex"), "{error}");
    }

    /// The trace text between `start` and `finish_game` of a battle that ends on `frame`.
    fn projected(frame: usize, rows: &[&str]) -> Result<String> {
        let body = whole(frame, rows)?;
        Ok(body.split_once("9 finish_game").unwrap().0.into())
    }

    fn sample(frame: usize, rows: &[&str]) -> Result<Battle> {
        let boundary = format!(
            r#"[1,0,0,"pre","begin","test"]
[2,0,0,"pre","StartGame","level",1,0,"0",10,null,7,3,{{"initialCost":10,"maxCost":99,"characterLimit":8}},null,1,1,1]
[3,0,0,"pre","conditions","DefaultGameMode",1,3,3,7,7,1,1,1]
[4,0,0,"pre","dialogWave",-1,0]
[5,0,0,"pre","switches",1,1,1]
[9000000,0,{frame},9,"FinishGame",1,0,[0,[[0,20]]],[0,0,0,11,1,11,11,0,0]]
[9000003,0,{frame},9,"tickEnd"]
[9000004,0,{frame},"outside","end"]"#
        );
        let mut battle = Battle {
            stage: "test".into(),
            rows: HashMap::new(),
            spawn_returns: vec![],
            ticks: frame,
            buffs: 0,
            result: Some(serde_json::from_str(&format!(
                r#"["result",0,"test","manual","Completed",3,{frame},false]"#
            ))?),
        };
        for line in boundary.lines().chain(rows.iter().copied()) {
            let row = Row(serde_json::from_str(line)?);
            let names = UNIT_ROWS.iter().map(|&(name, _)| name);
            let mut kinds = KINDS.iter().copied().chain(names);
            // A kind the extractor does not read is skipped, as in read_run.
            if let Some(kind) = kinds.find(|&k| k == row.kind()) {
                battle.rows.entry(kind).or_default().push(row);
            }
        }
        Ok(battle)
    }

    /// The trace text behind `start`. The final frame goes on for two rows after `finish_game`.
    fn whole(frame: usize, rows: &[&str]) -> Result<String> {
        let battle = sample(frame, rows)?;
        let trace = project(&battle, Input::default())?;
        let text = trace.to_string();
        assert_eq!(Trace::parse(&text)?, trace);
        let (_, body) = text.split_once("start 10 99 8\n").unwrap();
        Ok(body.into())
    }

    /// 93-p56b battle 1, seq 516545: a kill of Plume. After the end of the battle ModifyCost returns 0.
    #[test]
    fn a_change_of_the_cost_after_the_end_of_the_battle_leaves_no_record() {
        let change = |seq, result| format!(r#"[{seq},0,960,9,"costMod",1,204,1,0,0,0,0,{result}]"#);
        let rows = [change(516545, 1), change(9000001, 0)];
        let text = whole(960, &rows.each_ref().map(String::as_str)).unwrap();
        assert!(
            text.starts_with("F 960\n9 cost_mod 204 1\n9 finish_game"),
            "{text}"
        );
        assert_eq!(text.matches("cost_mod").count(), 1, "{text}");
    }

    /// 55-a battle 3: ApplyModifier returned 0 with reason 2.
    const FAILED_HIT: &str = r#"[709692,3,1064,7,"damage",123,"7816840477888","0",127,"27917287840",0,2,1,1,"558345748480","27917287840",0,"0",2,"7816840477888","0"]"#;

    #[test]
    fn a_failed_hit_writes_its_native_cancel_reason() {
        assert_eq!(
            projected(1064, &[FAILED_HIT]).unwrap(),
            "F 1064\n\
             7 damage 123 127 7816840477888 27917287840 0 7816840477888\n\
             7 cancel 123 127 2\n"
        );
    }

    /// 55-a battle 3 and, for the last row, 70-p54 battle 1.
    #[test]
    fn a_draw_comes_from_a_sample_of_random_imp_and_names_its_consumer() {
        let sample = r#"[701447,3,960,7,"rng",0,"Sample",[],[1076101212,1070727214],226066192,["Dice:52268476"],0,1]"#;
        let rows = [
            sample,
            r#"[701448,3,960,7,"rng",0,"NextDouble",[],[1076101212,1070727214],62097728,["Dice:52268476"],0,1]"#,
        ];
        assert_eq!(
            projected(960, &rows).unwrap(),
            "F 960\n7 draw 0 1049624946 evade\n"
        );
        for stream in [1, 2] {
            let other = sample.replace(r#""rng",0"#, &format!(r#""rng",{stream}"#));
            assert_eq!(projected(960, &[&other]).unwrap(), "F 960\n");
        }
        // 93-p56b battle 3 #1431887 and #1457814 are its draws 55 and 56, in the slots 55 and 1.
        let slots = (0..=55).chain(1..=55).chain([1]);
        let rows: Vec<_> = (0..)
            .zip(slots)
            .map(|(i, slot)| {
                let row = sample.replace("701447", &(701447 + i).to_string());
                row.replace("],0,1]", &format!("],{slot},{}]", slot % 55 + 1))
            })
            .collect();
        let rows: Vec<_> = rows.iter().map(String::as_str).collect();
        let text = projected(960, &rows).unwrap();
        let expected = (0..112).map(|i| format!("7 draw {i} 1049624946 evade\n"));
        assert_eq!(text, format!("F 960\n{}", expected.collect::<String>()));
        refused(
            &[rows[0], rows[2]],
            "seq 701449 rng: draw 1 in slot 2, expected 1",
        );
        let other = r#"[163537,1,339,7,"rng",0,"Sample",[],[1076101212,1070727214],226066192,["Dice:53966084"],0,1]"#;
        refused(
            &[other],
            "seq 163537 rng: a draw for something that the simulator does not have",
        );
    }

    /// 56-b battle 2: a hit of amount 0 that returned 0 with reason 0. The row before it gives SP.
    #[test]
    fn a_cancel_directly_follows_its_damage_in_row_order() {
        let rows = [
            r#"[470936,2,172,3,"projReached",301]"#,
            r#"[470939,2,172,3,"damage",292,"42949672960000","0",293,"0",0,2,2,4,"0","1288490160000",0,"0",0,"42949672960000","0"]"#,
            r#"[470940,2,172,3,"impact",301,292,1,1]"#,
        ];
        assert_eq!(
            projected(172, &rows).unwrap(),
            "F 172\n\
             3 proj_reached 301\n\
             3 damage 292 293 42949672960000 0 0 42949672960000\n\
             3 cancel 292 293 0\n\
             3 impact 301 292 1 1\n"
        );
        let sp = r#"[470938,2,172,3,"damage",292,"42949672960000","0",293,"4294967296",1,1,0,0,"4294967296","4294967296",1,"4294967296",0,"42949672960000","0"]"#;
        refused(&[sp], "seq 470938 damage: target type 1, expected HP (0)");
    }

    #[test]
    fn two_rows_with_one_seq_are_still_an_error() {
        let applied = FAILED_HIT.replace(r#""27917287840",0,"0",2"#, r#""27917287840",1,"0",0"#);
        assert_ne!(applied, FAILED_HIT);
        for other in [FAILED_HIT, &applied, r#"[709692,3,1064,7,"hpZero",123]"#] {
            for rows in [[FAILED_HIT, other], [other, FAILED_HIT]] {
                let error = projected(1064, &rows).unwrap_err().to_string();
                assert_eq!(error, "duplicate seq 709692");
            }
        }
    }

    /// 70-p54 battle 1.
    #[test]
    fn a_recovery_is_written_only_when_the_unit_update_changed_the_hp() {
        let changed = r#"[233813,1,1848,3,"recover54",95,"0x8888800","28633115","28637030","16431256401040","28637165","16452731237520"]"#;
        let full = r#"[230541,1,1819,3,"recover54",95,"0x8888800","28633115","28633115","17179869184000","28633250","17179869184000"]"#;
        assert_eq!(
            projected(1848, &[changed]).unwrap(),
            "F 1848\n3 recover 95 16431256401040 16452731237520\n"
        );
        assert_eq!(projected(1819, &[full]).unwrap(), "F 1819\n");
        let refused = changed.replace("0x8888800", "0x0");
        let error = projected(1848, &[&refused]).unwrap_err().to_string();
        assert!(error.starts_with("seq 233813 recover54: "), "{error}");
        // The same call without a change has nothing to describe.
        let unchanged = full.replace("0x8888800", "0x0");
        assert_eq!(projected(1819, &[&unchanged]).unwrap(), "F 1819\n");
    }

    /// 71-p54c battle 0: Spot casts its skill at F965, which ends as a cast at F966 and as a buff at
    /// F1416.
    const SKILL: [&str; 8] = [
        r#"[43724,0,931,3,"sp52",14,"0x2800000000"]"#,
        r#"[46345,0,965,5,"castSlot",14,0,18,1,[],"ActiveBuffAbility"]"#,
        r#"[46349,0,965,5,"sp52",14,"0x0"]"#,
        r#"[46351,0,965,5,"damage",14,"4456028568352","0",14,"171798691840",1,2,0,0,"171798691840","171798691840",1,"-171798691840",0,"4456028568352","0"]"#,
        r#"[46370,0,965,7,"add54",1,14,215767440,"spot_s_1","spot_s_1","64424509440","64424509440",1,14]"#,
        r#"[46454,0,966,7,"castEnd",18,14,0,0,"64281344000",1,"64281344000"]"#,
        r#"[81607,0,1416,3,"mark54",1,"0"]"#,
        r#"[81613,0,1416,3,"mark54",1,"0"]"#,
    ];

    #[track_caller]
    fn refused(rows: &[&str], expected: &str) {
        let error = projected(9999, rows).unwrap_err().to_string();
        assert!(error.contains(expected), "{expected}\n{error}");
    }

    /// Each change of some rows that the projection does not refuse with its text.
    fn unrefused(rows: &[&str], changes: &[(Range<usize>, &str, &str, &str)]) -> Vec<String> {
        let mut wrong = Vec::new();
        for (at, from, to, expected) in changes {
            let mut other: Vec<_> = rows.iter().map(|row| row.to_string()).collect();
            for row in &mut other[at.clone()] {
                assert!(row.contains(from), "{from} in {row}");
                *row = row.replace(from, to);
            }
            let other: Vec<_> = other.iter().map(String::as_str).collect();
            match projected(9999, &other) {
                Err(error) if error.to_string().contains(expected) => {}
                result => wrong.push(format!("{from} -> {to}: {result:?}")),
            }
        }
        wrong
    }

    #[test]
    fn a_random_attack_casts_its_child_first_and_consumes_one_rng_slot() {
        let rows = [
            r#"[41983,1,1550,3,"rng",0,"Sample",[],[1076101212,1070727214],159475996,[],0,1]"#,
            r#"[41984,1,1550,3,"rng",0,"Next",[0,2],0,109992596,[],0,1]"#,
            r#"[41985,1,1550,3,"castSlot",128,0,137,56,[],"MeleeAttack"]"#,
            r#"[41986,1,1550,3,"cast",137,"MeleeAttack",128,131,1,1,1550,"3350074368"]"#,
            r#"[41987,1,1550,3,"castSlot",128,0,136,58,["attack"],"AbilityRandomGroup"]"#,
            r#"[42173,1,1573,7,"castEnd",136,128,0,0,"57269248",1,"57269248"]"#,
            r#"[42174,1,1573,7,"castEnd",137,128,0,0,"57269248",1,"0"]"#,
            r#"[48244,1,2266,7,"node56","Dice",153,130,51,190]"#,
            r#"[48245,1,2266,7,"rng",0,"Sample",[],[1194915867,1071414285],263133200,["Dice:4283946000"],1,2]"#,
        ];
        let text = projected(2266, &rows).unwrap();
        assert_eq!(text.matches("cast_end 128").count(), 2);
        assert!(
            text.contains("draw 1 ") && text.ends_with(" Dice\n"),
            "{text}"
        );
        refused(&rows[4..7], "without a child");
        refused(&rows[..1], "a draw for something");
        refused(&[rows[0], rows[1], rows[8]], "a draw for something");
    }

    /// 120-cla battle 0.
    const HIT: [&str; 4] = [
        r#"[3395,0,897,3,"castSlot",24,0,87,84,["combat"],"MeleeAttack"]"#,
        r#"[3396,0,897,3,"rng",0,"Sample",[],[1076101212,1070727214],226066192,["Dice:50435792"],0,1]"#,
        r#"[3397,0,897,3,"rng",0,"NextDouble",[],[1076101212,1070727214],62097728,["Dice:50435792"],0,1]"#,
        r#"[3398,0,897,3,"cast",87,"MeleeAttack",24,23,0,1,897,"6012954112"]"#,
    ];

    #[test]
    fn a_basic_attack_draws_its_hit_between_the_rows_of_its_cast() {
        assert_eq!(
            projected(897, &HIT).unwrap(),
            "F 897\n3 draw 0 1049624946 AbstractBasicAttack\n3 cast 24 23 6012954112\n"
        );
        let expected = "seq 3396 rng: a draw for something";
        // Without a whole cast, the rows of the skills are refused too.
        let refused = |rows: &[&str], expected: &str| {
            assert!(projected(9999, rows).is_err(), "{rows:?}");
            let error = draw_records(&sample(9999, rows).unwrap(), |_| true).err();
            let error = error.map(|error| error.to_string()).unwrap_or_default();
            assert!(error.contains(expected), "{expected}\n{error}");
        };
        for missing in [0, 2, 3] {
            let rows = [&HIT[..missing], &HIT[missing + 1..]].concat();
            refused(&rows, expected);
        }
        for (rows, from, to) in [
            // The call of the other random class, 30196F0.
            (1..3, "50435792", "50435828"),
            (0..1, "897,3", "897,2"),
            (0..1, "\"castSlot\",24", "\"castSlot\",25"),
            (2..3, "1070727214", "1070727215"),
            (2..3, "\"rng\",0", "\"rng\",1"),
            (2..3, "],0,1]", "],1,2]"),
            (3..4, "\"cast\",87", "\"cast\",88"),
            (3..4, "MeleeAttack", "RangedAttack"),
            (3..4, "[3398", "[3399"),
            (0..4, "MeleeAttack", "Heal"),
        ] {
            let mut other = HIT.map(String::from);
            for row in &mut other[rows] {
                *row = row.replace(from, to);
            }
            let other = other.each_ref().map(String::as_str);
            assert_ne!(other, HIT);
            refused(&other, expected);
        }
    }

    /// 120-r2b battle 7: OnPostFilter shuffles six tiles. The last has no choice, so it takes no sample.
    const SHUFFLE: [&str; 11] = [
        r#"[994746,7,993,3,"rng",0,"Sample",[],[1076101212,1070727214],159475996,["Range:45332196"],0,1]"#,
        r#"[994747,7,993,3,"rng",0,"Next",[0,6],1,4294956560,["Range:45332196"],0,1]"#,
        r#"[994748,7,993,3,"rng",0,"Sample",[],[1194915867,1071414285],159475996,["Range:45332196"],1,2]"#,
        r#"[994749,7,993,3,"rng",0,"Next",[1,6],3,4294956560,["Range:45332196"],1,2]"#,
        r#"[994750,7,993,3,"rng",0,"Sample",[],[2746233859,1072175617],159475996,["Range:45332196"],2,3]"#,
        r#"[994751,7,993,3,"rng",0,"Next",[2,6],5,4294956560,["Range:45332196"],2,3]"#,
        r#"[994752,7,993,3,"rng",0,"Sample",[],[4198106838,1072497514],159475996,["Range:45332196"],3,4]"#,
        r#"[994753,7,993,3,"rng",0,"Next",[3,6],5,4294956560,["Range:45332196"],3,4]"#,
        r#"[994754,7,993,3,"rng",0,"Sample",[],[3458460860,1068627549],159475996,["Range:45332196"],4,5]"#,
        r#"[994755,7,993,3,"rng",0,"Next",[4,6],4,4294956560,["Range:45332196"],4,5]"#,
        r#"[994756,7,993,3,"rng",0,"Next",[5,6],5,4294956560,["Range:45332196"],5,5]"#,
    ];
    /// 120-r1a battle 7 as the first draw, and 120-r2b battle 8.
    const CHOICES: [[&str; 2]; 2] = [
        [
            r#"[524263,7,2524,3,"rng",0,"Sample",[],[1478557533,1066434478],159475996,["Range:50751152"],0,1]"#,
            r#"[524264,7,2524,3,"rng",0,"Next",[0,2],0,4282375440,["Range:50751152"],0,1]"#,
        ],
        [
            r#"[1104069,8,1730,3,"rng",0,"Sample",[],[1076101212,1070727214],159475996,["Range:51605296"],0,1]"#,
            r#"[1104070,8,1730,3,"rng",0,"Next",[0,2],0,4294956560,["Range:51605296"],0,1]"#,
        ],
    ];

    #[test]
    fn an_integer_draw_of_a_known_caller_takes_one_slot() {
        for (pair, frame) in CHOICES.iter().zip([2524, 1730]) {
            assert_eq!(projected(frame, pair).unwrap(), format!("F {frame}\n"));
        }
        assert_eq!(projected(993, &SHUFFLE).unwrap(), "F 993\n");
        // The shuffle takes five numbers, so the next draw is the sixth.
        let hit = HIT.map(|row| row.replace("[339", "[99499").replace("897", "993"));
        let hit = hit.map(|row| row.replace("],0,1]", "],5,6]"));
        let hit = hit.each_ref().map(String::as_str);
        assert_eq!(
            projected(993, &[&SHUFFLE[..], &hit].concat()).unwrap(),
            "F 993\n3 draw 5 1049624946 AbstractBasicAttack\n3 cast 24 23 6012954112\n"
        );
        refused(&hit, "draw 0 in slot 5, expected 0");
        let pair = CHOICES[1];
        let unknown = "seq 1104069 rng: a draw for something";
        let differs = "seq 1104069 rng: integer choice disagrees with Sample";
        refused(&pair[..1], unknown);
        let changes = [
            (0..2, "51605296", "44296148", unknown),
            (0..1, "159475996", "226066192", unknown),
            (1..2, "1730,3", "1730,5", unknown),
            (1..2, "[1104070", "[1104071", unknown),
            (1..2, "51605296", "50751152", differs),
            (1..2, "\"rng\",0", "\"rng\",1", differs),
            (1..2, "],0,1]", "],0,2]", differs),
            (1..2, "],0,1]", "],1,1]", differs),
            (1..2, "[0,2],0", "[0,2],1", differs),
            (1..2, "[0,2],0", "[0,0],0", differs),
        ];
        assert_eq!(unrefused(&pair, &changes), [""; 0]);
        // One number of the stream makes one choice.
        let again = pair[1].replace("[1104070", "[1104071");
        refused(&[pair[0], pair[1], &again], differs);
    }

    /// RandomExtensions.Shuffle 68E4118 settles only the first places of a list, `min(count, n)`
    /// (68E41F8), with the call 68E42BC for each. It takes no sample for the last place of all.
    #[test]
    fn a_shuffle_can_settle_only_the_first_places() {
        let pair = [
            r#"[41983,1,1550,3,"rng",0,"Sample",[],[1076101212,1070727214],159475996,[],0,1]"#,
            r#"[41984,1,1550,3,"rng",0,"Next",[0,2],0,109986496,[],0,1]"#,
        ];
        assert_eq!(projected(1550, &pair).unwrap(), "F 1550\n");
        let rows = SHUFFLE.map(|row| {
            let row = row.replace(r#"["Range:45332196"]"#, "[]");
            row.replace("4294956560", "109986496")
        });
        let rows = rows.each_ref().map(String::as_str);
        for end in [2, 4, 10, 11] {
            assert_eq!(projected(993, &rows[..end]).unwrap(), "F 993\n");
        }
        // The next draw is behind those of the places that it has settled.
        let hit = HIT.map(|row| row.replace("[339", "[99499").replace("897", "993"));
        let hit = hit.map(|row| row.replace("],0,1]", "],2,3]"));
        let hit = hit.each_ref().map(String::as_str);
        assert_eq!(
            projected(993, &[&rows[..4], &hit].concat()).unwrap(),
            "F 993\n3 draw 2 1049624946 AbstractBasicAttack\n3 cast 24 23 6012954112\n"
        );
        // Two that settle one place each.
        let again = rows[3].replace("[1,6],3", "[0,6],2");
        let twice = [rows[0], rows[1], rows[2], &again];
        assert_eq!(projected(993, &twice).unwrap(), "F 993\n");
        let unknown = "rng: a draw for something";
        let differs = "integer choice disagrees with Sample";
        let changes = [
            // Each choice is that of its sample here, but its place or its list is another.
            (1..2, "[0,6],1", "[1,6],2", differs),
            (3..4, "[1,6],3", "[2,6],3", differs),
            (3..4, "[1,6],3", "[1,7],3", differs),
            (3..4, "[1,6],3", "[1,6],4", differs),
            (2..4, "[99474", "[99484", differs),
            (2..4, "993,3", "993,5", differs),
            (3..4, "[994749", "[994750", unknown),
            (3..4, "],1,2]", "],1,3]", differs),
            // The other callers of Next without a wrapper are not known.
            (1..2, "109986496", "109986500", unknown),
        ];
        assert_eq!(unrefused(&rows[..4], &changes), [""; 0]);
        let changes = [
            (10..11, "[5,6],5", "[5,6],4", differs),
            (10..11, "],5,5]", "],5,6]", differs),
            (10..11, "[994756", "[994757", differs),
        ];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
        let last = rows[10].replace("],5,5]", "],0,0]");
        refused(&[&last], differs);
        let alone = last.replace("[5,6],5", "[0,1],0");
        assert_eq!(projected(993, &[&alone]).unwrap(), "F 993\n");
    }

    /// Next takes no sample for fewer than two numbers (98168E8), both choices start at 0 (30666A0,
    /// 3136F20), and the places of a shuffle follow each other (2B3B68C-2B3B79C).
    #[test]
    fn an_integer_draw_has_the_bounds_of_its_caller() {
        let differs = "integer choice disagrees with Sample";
        let bounds = [
            (1..2, "[0,2],0", "[0,1],0", differs),
            (1..2, "[0,2],0", "[1,3],1", differs),
        ];
        assert_eq!(
            CHOICES.map(|pair| unrefused(&pair, &bounds)).concat(),
            [""; 0]
        );
    }

    #[test]
    fn a_shuffle_has_every_place() {
        let differs = "integer choice disagrees with Sample";
        let changes = [
            (1..2, "[0,6],1", "[0,7],1", differs),
            (3..4, "[1,6],3", "[0,6],2", differs),
            (10..11, "[5,6],5", "[4,6],5", differs),
            (10..11, "[5,6],5", "[5,6],4", differs),
            (10..11, "],5,5]", "],5,6]", differs),
            (10..11, "993,3", "993,5", differs),
            (10..11, "[994756", "[994757", differs),
            (10..11, "45332196", "51605296", differs),
        ];
        // One that stops after a place, or before the last.
        let short = [2, 4, 10].map(|end| unrefused(&SHUFFLE[..end], &[(0..0, "", "", differs)]));
        let wrong = [unrefused(&SHUFFLE, &changes), short.concat()];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    /// 9816734-98167AC: a sample steps one slot, 0 to 1 at first and 55 to 1, and is from 0 to 1.
    #[test]
    fn a_sample_has_both_its_slots_and_a_value_below_one() {
        let short = "missing field 12";
        let step = "draw 0 ends in slot 2, expected 1";
        let value = "expected one from 0 to 1";
        let sample = "[1076101212,1070727214]";
        let changes = |rows: Range<usize>| {
            [
                (rows.clone(), "],0,1]", "],0]", short),
                (rows.clone(), "],0,1]", "],0,2]", step),
                (rows.clone(), sample, "[0,1073741824]", value),
                (rows.clone(), sample, "[0,1072693248]", value),
                (rows.clone(), sample, "[0,3219128320]", value),
                (rows, sample, "[0,2146959360]", value),
            ]
        };
        let pair = CHOICES[1];
        let start = [
            pair[0].replace("],0,1]", "],0]"),
            pair[1].replace("],0,1]", "],1]"),
        ];
        let wrong = [
            unrefused(&HIT, &changes(1..3)),
            unrefused(&pair, &changes(0..2)[..2]),
            unrefused(
                &start.each_ref().map(String::as_str),
                &[(0..0, "", "", short)],
            ),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    /// Next (98168D4) and NextDouble (9816A84) call Sample, whose row comes before theirs.
    #[test]
    fn a_number_comes_from_its_own_sample() {
        let alone = "expected the sample of this number right before it";
        let sample = "[1076101212,1070727214]";
        let hit = [
            (1..2, "\"rng\",0", "\"rng\",1", alone),
            (1..2, "50435792", "52268476", alone),
        ];
        let choice = [(0..1, "\"rng\",0", "\"rng\",1", alone)];
        // Next does not call it for one number (98168E8).
        let one = [r#"[104330,1,900,3,"rng",0,"Next",[0,1],0,109992596,[],0,0]"#];
        assert_eq!(projected(900, &one).unwrap(), "F 900\n");
        let narrow = [
            (0..1, "],0,0]", "],0,1]", "disagrees with Sample"),
            (0..1, "],0,0]", "],3,3]", "disagrees with Sample"),
            (0..1, "[0,1],0", "[0,1],1", "disagrees with Sample"),
        ];
        let wrong = [
            unrefused(&HIT, &hit),
            unrefused(&[HIT[0], HIT[2], HIT[3]], &[(0..0, "", "", alone)]),
            CHOICES.map(|pair| unrefused(&pair, &choice)).concat(),
            unrefused(&one, &narrow),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
        // 100-p57-death: the older probe has a row of its own in between, which nothing reads.
        let old = [
            r#"[31114,0,378,7,"rng",0,"Sample",[],[1076101212,1070727214],226065680,["Dice:52268476"],0,1]"#,
            r#"[31116,0,378,7,"rng",0,"NextDouble",[],[1076101212,1070727214],62097728,["Dice:52268476"],0,1]"#,
        ];
        let evade = "F 378\n7 draw 0 1049624946 evade\n";
        assert_eq!(projected(378, &old).unwrap(), evade);
        assert_eq!(projected(378, &old[..1]).unwrap(), evade);
        let other = [
            (1..2, sample, "[1194915867,1071414285]", alone),
            (1..2, "],0,1]", "],1,2]", alone),
            (1..2, "],0,1]", "],0]", alone),
            (1..2, "52268476", "50435792", alone),
            (1..2, "378,7", "378,9", alone),
        ];
        assert_eq!(unrefused(&old, &other), [""; 0]);
    }

    /// 2B3B688: the first place of a shuffle has its sample too.
    #[test]
    fn a_shuffle_starts_with_its_own_sample() {
        let changes = [
            (
                0..1,
                "Range:45332196",
                "Dice:52268476",
                "disagrees with Sample",
            ),
            (
                0..1,
                "Range:45332196",
                "Range:51605296",
                "disagrees with Sample",
            ),
            (0..1, "\"rng\",0", "\"rng\",1", "disagrees with Sample"),
        ];
        let choice = CHOICES[1].map(|row| row.replace("8,1730", "7,993"));
        let choice = [
            choice[0].replace("1104069", "994745"),
            choice[1].replace("1104070", "994746"),
        ];
        let choice = choice.each_ref().map(String::as_str);
        // The last place alone.
        let last = [SHUFFLE[10].replace("],5,5]", "],0,0]")];
        let wrong = [
            unrefused(&SHUFFLE, &changes),
            unrefused(
                &[&choice, &SHUFFLE[1..]].concat(),
                &[(0..0, "", "", "disagrees with Sample")],
            ),
            unrefused(&[&last[0]], &[(0..0, "", "", "disagrees with Sample")]),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    #[test]
    fn selectable_attack_needs_its_own_child_cast_in_the_same_step() {
        let rows = [
            r#"[1020333,8,1730,3,"castSlot",1485,0,135,20,[],"MeleeAttack"]"#,
            r#"[1020334,8,1730,3,"cast",135,"MeleeAttack",1485,1490,1,1,1730,"12025908224"]"#,
            r#"[1020335,8,1730,3,"castSlot",1485,0,134,23,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1020427,8,1752,7,"effect",135,1485,1490]"#,
            r#"[1020569,8,1774,7,"castEnd",134,1485,0,0,"5726628864",1,"5726628864"]"#,
            r#"[1020570,8,1774,7,"castEnd",135,1485,0,0,"5726628864",1,"0"]"#,
        ];
        assert_eq!(
            projected(1774, &rows).unwrap(),
            "F 1730\n3 cast 1485 1490 12025908224\nF 1752\n7 effect 1485 1490\n\
             F 1774\n7 cast_end 1485 0 5726628864 5726628864\n7 cast_end 1485 0 5726628864 0\n"
        );
        refused(&rows[2..], "without a child");
        for (i, from, to) in [
            (0, "MeleeAttack", "ActiveBuffAbility"),
            (1, "MeleeAttack", "RangedAttack"),
            (1, "1485", "1486"),
            (2, "1730,3", "1731,3"),
            (2, "1730,3", "1730,5"),
            (4, "134,1485,0", "134,1485,3"),
            (5, "1774,7", "1774,9"),
        ] {
            let changed = rows[i].replace(from, to);
            let mut other = rows;
            other[i] = &changed;
            refused(&other, "without a child");
        }
        refused(&rows[..5], "without a child");
        let again = [
            rows[0].replace("1020333", "1020336"),
            rows[1].replace("1020334", "1020337"),
            rows[2].replace("1020335", "1020338"),
        ];
        let again = again.each_ref().map(String::as_str);
        let repeated = [&rows[..3], &again, &rows[3..]].concat();
        let error = projected(1774, &repeated).unwrap_err();
        assert!(error.to_string().contains("without a child"));
        let parent_effect = rows[3].replace(",135,", ",134,");
        let mut other = rows;
        other[3] = &parent_effect;
        refused(&other, "takes effect without a cast");
    }

    // 120-r2a.4: the second attack starts in the first one's finish callback.
    #[test]
    fn reentrant_selection_needs_a_second_pair_of_ends() {
        let rows = [
            r#"[440631,4,1382,3,"castSlot",590,1,179,53,[],"MeleeAttack"]"#,
            r#"[440632,4,1382,3,"cast",179,"MeleeAttack",590,585,1,1,1382,"4294967296"]"#,
            r#"[440633,4,1382,3,"castSlot",590,1,177,54,["attack"],"AbilitySelectableGroup"]"#,
            r#"[440865,4,1389,7,"effect",179,590,585]"#,
            r#"[441572,4,1412,7,"castSlot",590,1,179,53,[],"MeleeAttack"]"#,
            r#"[441573,4,1412,7,"cast",179,"MeleeAttack",590,584,0,1,1412,"4294967296"]"#,
            r#"[441574,4,1412,7,"castSlot",590,1,177,54,["attack"],"AbilitySelectableGroup"]"#,
            r#"[441575,4,1412,7,"castEnd",177,590,0,0,"4096",1,"4294967296"]"#,
            r#"[441576,4,1412,7,"castEnd",179,590,0,0,"4096",1,"4294967296"]"#,
            r#"[441781,4,1419,7,"effect",179,590,584]"#,
            r#"[442492,4,1442,7,"castEnd",177,590,0,0,"4096",1,"4096"]"#,
            r#"[442493,4,1442,7,"castEnd",179,590,0,0,"4096",1,"0"]"#,
        ];
        let text = projected(1442, &rows).unwrap();
        assert_eq!(text.matches("cast_end 590").count(), 4);
        refused(&rows[..10], "without a child");
    }

    /// 30AB5C8-30AB654: each cast of the group takes the first child that accepts, so the pair that ends
    /// around a reentrant cast can be of another child (120-r2b.8).
    #[test]
    fn a_reentrant_selection_can_take_another_child() {
        let rows = [
            r#"[1114515,8,2817,7,"castSlot",1391,0,110,21,[],"MeleeAttack"]"#,
            r#"[1114518,8,2817,7,"cast",110,"MeleeAttack",1391,1406,0,1,2817,"12025908224"]"#,
            r#"[1114519,8,2817,7,"castSlot",1391,0,109,24,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1114720,8,2832,7,"effect",110,1391,1406]"#,
            r#"[1115650,8,2901,7,"castSlot",1391,0,111,22,[],"RangedAttack"]"#,
            r#"[1115651,8,2901,7,"cast",111,"RangedAttack",1391,1408,0,1,2901,"12025908224"]"#,
            r#"[1115652,8,2901,7,"castSlot",1391,0,109,24,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1115653,8,2901,7,"castEnd",109,1391,0,0,"11264",1,"12025908224"]"#,
            r#"[1115654,8,2901,7,"castEnd",110,1391,0,0,"11264",1,"0"]"#,
            r#"[1115923,8,2916,7,"effect",111,1391,1408]"#,
            r#"[1116947,8,2985,7,"castSlot",1391,0,110,21,[],"MeleeAttack"]"#,
            r#"[1116950,8,2985,7,"cast",110,"MeleeAttack",1391,1403,0,1,2985,"12025908224"]"#,
            r#"[1116951,8,2985,7,"castSlot",1391,0,109,24,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1116952,8,2985,7,"castEnd",109,1391,0,0,"11264",1,"12025908224"]"#,
            r#"[1116953,8,2985,7,"castEnd",111,1391,0,0,"11264",1,"0"]"#,
            r#"[1117194,8,3000,7,"effect",110,1391,1403]"#,
            r#"[1118349,8,3069,7,"castEnd",109,1391,0,0,"11264",1,"12025908224"]"#,
            r#"[1118350,8,3069,7,"castEnd",110,1391,0,0,"11264",1,"12025908224"]"#,
        ];
        let text = projected(3069, &rows).unwrap();
        assert_eq!(text.matches(" cast 1391").count(), 3, "{text}");
        assert_eq!(text.matches("cast_end 1391").count(), 6, "{text}");
        let missing = "group attack without a child cast in this step";
        let wrong = unrefused(
            &rows,
            &[
                (8..9, "110,1391", "112,1391", missing),
                (8..9, "110,1391", "111,1391", missing),
                (14..15, "111,1391", "112,1391", missing),
                (14..15, "111,1391", "110,1391", missing),
                (17..18, "110,1391", "111,1391", missing),
            ],
        );
        assert_eq!(wrong, [""; 0]);
        refused(&rows[..13], missing);
    }

    /// 120-r2b battle 8: the end of an interrupted group interrupts its child.
    #[test]
    fn an_interrupted_group_ends_after_its_child() {
        let rows = [
            r#"[1104068,8,1730,3,"castSlot",1391,0,110,21,[],"MeleeAttack"]"#,
            r#"[1104071,8,1730,3,"cast",110,"MeleeAttack",1391,1396,1,1,1730,"12025908224"]"#,
            r#"[1104072,8,1730,3,"castSlot",1391,0,109,24,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1104170,8,1745,7,"effect",110,1391,1396]"#,
            r#"[1104189,8,1747,5,"castEnd",110,1391,1,0,"0",1,"0"]"#,
            r#"[1104190,8,1747,5,"castEnd",109,1391,1,0,"9592095744",1,"9592095744"]"#,
        ];
        assert_eq!(
            projected(1747, &rows).unwrap(),
            "F 1730\n3 cast 1391 1396 12025908224\nF 1745\n7 effect 1391 1396\n\
             F 1747\n5 cast_end 1391 1 0 0\n5 cast_end 1391 1 9592095744 9592095744\n"
        );
        // No other reason ends the child first, and both rows are of one unit, step and reason.
        for (ends, from, to) in [
            (4..6, "1391,1,", "1391,0,"),
            (4..6, "1391,1,", "1391,3,"),
            (4..5, "1391,1,", "1391,0,"),
            (5..6, "1391,1,", "1391,0,"),
            (5..6, "1391,1,", "1392,1,"),
            (5..6, "1747,5", "1747,7"),
        ] {
            let mut other = rows.map(String::from);
            for row in &mut other[ends] {
                assert!(row.contains(from));
                *row = row.replace(from, to);
            }
            refused(&other.each_ref().map(String::as_str), "without a child");
        }
        refused(&rows[..5], "without a child");
        // A second cast in the step of the ends cannot use the end of the group again.
        let first = [rows[0], rows[1], rows[2]].map(|row| row.replace("1730", "1747"));
        let first = first.map(|row| row.replace("1747,3,", "1747,5,"));
        let again = [("068,", "073,"), ("071,", "074,"), ("072,", "075,")];
        let again: [_; 3] = std::array::from_fn(|i| first[i].replacen(again[i].0, again[i].1, 1));
        let last = rows[4].replace("1104189", "1104191");
        let calls = first.iter().chain(&again).map(String::as_str);
        let ends = [rows[4], rows[5], &last];
        let repeated: Vec<_> = calls.chain(ends).collect();
        refused(
            &repeated,
            "seq 1104075 castSlot: group attack without a child",
        );
        let missing = "group attack without a child cast in this step";
        let changes = [
            (4..5, r#""0",1,"0"]"#, r#""0",0,"0"]"#, missing),
            (5..6, r#"744",1,"#, r#"744",0,"#, missing),
            (4..5, "1391,1,0", "1391,1,1", missing),
        ];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
    }

    /// CastToTarget of the child returns whether either group starts (30AB660, 3066B00). An older cast of
    /// the same ability, which ends in this step, is not that of the group.
    #[test]
    fn a_group_does_not_start_with_a_child_that_refuses() {
        let selected = [
            r#"[1104000,8,1700,3,"castSlot",1391,0,110,21,["combat"],"MeleeAttack"]"#,
            r#"[1104001,8,1700,3,"cast",110,"MeleeAttack",1391,1396,1,1,1700,"12025908224"]"#,
            r#"[1104068,8,1747,5,"castSlot",1391,0,110,21,[],"MeleeAttack"]"#,
            r#"[1104071,8,1747,5,"cast",110,"MeleeAttack",1391,1396,1,0,0,"12025908224"]"#,
            r#"[1104072,8,1747,5,"castSlot",1391,0,109,24,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1104189,8,1747,5,"castEnd",110,1391,1,0,"0",1,"0"]"#,
            r#"[1104190,8,1747,5,"castEnd",109,1391,1,0,"9592095744",1,"9592095744"]"#,
        ];
        let random = [
            r#"[41900,1,1500,3,"castSlot",128,0,137,56,["combat"],"MeleeAttack"]"#,
            r#"[41901,1,1500,3,"cast",137,"MeleeAttack",128,131,1,1,1500,"3350074368"]"#,
            r#"[41985,1,1550,3,"castSlot",128,0,137,56,[],"MeleeAttack"]"#,
            r#"[41986,1,1550,3,"cast",137,"MeleeAttack",128,131,1,0,0,"3350074368"]"#,
            r#"[41987,1,1550,3,"castSlot",128,0,136,58,["attack"],"AbilityRandomGroup"]"#,
            r#"[41988,1,1550,3,"castEnd",137,128,0,0,"57269248",1,"0"]"#,
            r#"[42173,1,1573,7,"castEnd",136,128,0,0,"57269248",1,"57269248"]"#,
        ];
        let missing = "group attack without a child cast in this step";
        let accepted: Vec<_> = [selected, random]
            .iter()
            .map(|rows| projected(1800, rows))
            .filter(|result| !matches!(result, Err(e) if e.to_string().contains(missing)))
            .collect();
        assert!(accepted.is_empty(), "{accepted:?}");
    }

    /// 120-r2b battle 7: the condition stops a node of UID 1224, and UID 1241 casts 118 updates later.
    #[test]
    fn a_node_that_does_not_run_casts_nothing() {
        let rows = [
            r#"[1007510,7,2143,3,"node57",1007503,2,"TriggerAbility",41,0,63,1224,1224]"#,
            r#"[1007511,7,2143,3,"gate57",1007503,2,1,0]"#,
            r#"[1008723,7,2250,3,"sp52",1241,"0x800000000"]"#,
            r#"[1008893,7,2261,3,"sp52",1241,"0x100000000"]"#,
            r#"[1008894,7,2261,3,"damage",1241,"6927782248448","0",1241,"30064771072",1,2,0,0,"30064771072","30064771072",1,"-30064771072",0,"6927782248448","0"]"#,
            r#"[1008895,7,2261,3,"abilityIn","DoAttach",1241,204,56,0,0,"0"]"#,
            r#"[1008896,7,2261,3,"replace55",1241,204,"Heal","4294967296","10200546987","0",null]"#,
            r#"[1008897,7,2261,3,"castSlot",1241,0,204,56,[],"Heal"]"#,
            r#"[1008898,7,2261,3,"cast",204,"Heal",1241,1224,0,1,2261,"10200546987"]"#,
            r#"[1009118,7,2277,7,"effect",204,1241,1224]"#,
            r#"[1009422,7,2291,7,"abilityIn","DoDetach",1241,204,56,0,0,"5917514242"]"#,
            r#"[1009423,7,2291,7,"castEnd",204,1241,0,0,"5917514242",1,"0"]"#,
        ];
        assert_eq!(
            projected(2291, &rows).unwrap(),
            "F 2261\n3 skill 1241 34359738368\n3 cast 1241 1224 10200546987\n\
             F 2277\n7 effect 1241 1224\nF 2291\n7 cast_end 1241 0 5917514242 0\n"
        );
        // Without its own gate, or with one that lets it run, the node still runs.
        let within = "ability 204 of uid 1241 casts within seq 1007510 of uid 1224";
        refused(&[&rows[..1], &rows[2..]].concat(), within);
        let gate = "expected whether the node of seq 1007510 runs";
        for (from, to, expected) in [
            // It follows a node that has failed, so its condition cannot let it run.
            ("2,1,0]", "2,1,1]", gate),
            ("1007503,2", "1007503,1", gate),
            ("1007503,2", "1007500,2", gate),
            ("2,1,0]", "2,1,2]", gate),
            ("2143,3", "2143,5", gate),
            ("1007511", "1007512", gate),
            ("2,1,0]", "2,1]", "missing field 8"),
        ] {
            let other = rows[1].replacen(from, to, 1);
            assert_ne!(other, rows[1]);
            let mut rows = rows;
            rows[1] = &other;
            refused(&rows, expected);
        }
        let returned = r#"[1007512,7,2143,3,"return57",1007503,2,0]"#;
        refused(&[&rows[..2], &[returned], &rows[2..]].concat(), gate);
        let runs = [
            rows[0].replace("41,0,63", "41,1,63"),
            rows[1].replace("2,1,0]", "2,1,1]"),
        ];
        refused(&[&[&*runs[0], &runs[1]], &rows[2..]].concat(), within);
    }

    /// CheckExecute 33771BC: ALWAYS, PREVIOUS_SUCCEED and PREVIOUS_FAILED.
    #[test]
    fn a_node_runs_by_its_condition_and_the_previous_result() {
        let right = [
            [0, 0, 1],
            [0, 1, 1],
            [1, 0, 0],
            [1, 1, 1],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let gate = "expected whether the node of seq 1007510 runs";
        let mut wrong = Vec::new();
        for i in 0..4 * 3 * 3 {
            let [condition, previous, runs] = [i / 9, i / 3 % 3, i % 3];
            let node = format!(
                r#"[1007510,7,2143,3,"node57",1007503,2,"TriggerAbility",41,{previous},63,1224,1224]"#
            );
            let row = format!(r#"[1007511,7,2143,3,"gate57",1007503,2,{condition},{runs}]"#);
            let result = projected(2143, &[&node, &row]);
            let refused = matches!(&result, Err(e) if e.to_string().contains(gate));
            if refused == right.contains(&[condition, previous, runs]) {
                wrong.push(format!("{condition} {previous} {runs}: {result:?}"));
            }
        }
        assert_eq!(wrong, [""; 0]);
    }

    /// Between 33774C0 and 33774D4, CheckExecute runs once and writes no row.
    #[test]
    fn a_node_has_one_gate() {
        let expected = "expected the gate of a node right after it, and only one";
        let node = r#"[1007510,7,2143,3,"node57",1007503,2,"TriggerAbility",41,0,63,1224,1224]"#;
        let gate = r#"[1007511,7,2143,3,"gate57",1007503,2,1,0]"#;
        let again = gate.replace("1007511", "1007512");
        // Of a node that nothing follows, too.
        let other = node.replace("TriggerAbility", "ApplyBuff");
        assert_eq!(projected(2143, &[&other, gate]).unwrap(), "F 2143\n");
        let changes = [
            (0..0, "", "", expected),
            (2..3, "2,1,0]", "2,0,0]", expected),
            (2..3, "2,1,0]", "2,2,1]", expected),
        ];
        let wrong = [
            unrefused(&[node, gate, &again], &changes),
            unrefused(&[&other, gate, &again], &changes),
            unrefused(&[gate], &changes[..1]),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    #[test]
    fn instant_recharge_needs_the_paid_owners_action() {
        let rows = [
            r#"[1032394,8,2851,3,"sp52",1499,"0x1600000000"]"#,
            r#"[1032396,8,2851,3,"castSlot",1499,0,161,40,[],"InstantActionToOwnerAbility"]"#,
            r#"[1032404,8,2851,3,"sp52",1499,"0x0"]"#,
            r#"[1032405,8,2851,3,"damage",1499,"7365868912640","0",1499,"94489280512",1,2,0,0,"94489280512","94489280512",1,"-94489280512",0,"7365868912640","0"]"#,
            r#"[1032412,8,2851,7,"list57",1032412,0,2,null,null,0,1499,1499,0,161,0,53966532]"#,
            r#"[1032413,8,2851,7,"node57",1032412,0,"RechargeToken",54,1,63,1499,1499]"#,
            r#"[1032415,8,2851,7,"return57",1032412,0,1]"#,
            r#"[1032427,8,2852,7,"castEnd",161,1499,0,0,"0",1,"0"]"#,
        ];
        assert_eq!(
            projected(2852, &rows).unwrap(),
            "F 2851\n3 skill 1499 94489280512\nF 2852\n7 cast_end 1499 0 0 0\n"
        );
        refused(&[rows[1], rows[7]], "without a payment");
        refused(&[&rows[..4], &rows[7..]].concat(), "RechargeToken");
        let delayed = rows.map(|r| r.replace(",2851,7,", ",2852,7,"));
        let error = projected(2852, &delayed.each_ref().map(String::as_str)).unwrap_err();
        assert!(error.to_string().contains("RechargeToken"));
        for (i, from, to) in [
            (4, ",161,", ",162,"),
            (5, "1499,1499", "1499,1500"),
            (6, ",0,1]", ",0,0]"),
            (6, ",0,1]", ",1,1]"),
            (7, ",2852,", ",2853,"),
        ] {
            let changed = rows[i].replace(from, to);
            let mut other = rows;
            other[i] = &changed;
            refused(&other, "RechargeToken");
        }
    }

    #[test]
    fn deployment_casts_a_target_action_without_a_parallel_group() {
        let rows = [
            r#"[163913,3,3030,5,"castSlot",472,0,228,102,[],"AnimatedActionToTargetAbility"]"#,
            r#"[163921,3,3030,5,"deploy",2147483837,2,[4,5],1,0,472,"Character",[]]"#,
            r#"[164768,3,3116,7,"castEnd",228,472,0,0,"0",1,"0"]"#,
        ];
        assert!(projected(3116, &rows).unwrap().contains("cast_end 472"));
        refused(
            &[rows[0], rows[2]],
            "ability 228 of uid 472 ends without a payment",
        );
    }

    #[test]
    fn an_instant_skill_needs_a_same_frame_grant_to_its_own_caster() {
        let instant = r#"[46370,0,965,7,"buff56","OnStart",1,14,14,14,0,"charge_cost","charge_cost","0","0"]"#;
        let end = r#"[46454,0,966,7,"castEnd",18,14,0,0,"0",1,"0"]"#;
        let mut rows = SKILL[..6].to_vec();
        rows[4] = instant;
        rows[5] = end;
        assert_eq!(
            projected(966, &rows).unwrap(),
            "F 965\n5 skill 14 171798691840\nF 966\n7 cast_end 14 0 0 0\n"
        );
        for other in [
            instant.replace("14,14,14", "14,15,14"),
            instant.replace("965", "966"),
        ] {
            let mut changed = rows.clone();
            changed[4] = &other;
            refused(&changed, "ends without the add54");
        }
    }

    #[test]
    fn a_rejected_grant_with_lifetime_needs_the_matching_finish() {
        let rows = [
            r#"[3182,0,831,3,"buff56","OnStart",1,22,23,23,0,"bluep_t_1","bluep_t_1","13314398208"]"#,
            r#"[3185,0,831,3,"mark54",1,"13314398208"]"#,
            r#"[3186,0,831,3,"buff56","OnFinish",1,22,23,23,0,"bluep_t_1","bluep_t_1","13314398208"]"#,
        ];
        assert_eq!(projected(831, &rows).unwrap(), "F 831\n");
        refused(&rows[..2], "without add54");
    }

    #[test]
    fn an_attachment_payment_needs_its_attach_and_mode_change() {
        let attach = r#"[46352,0,965,5,"abilityIn","DoAttach",14,66,50,0,0,"0"]"#;
        let state = r#"[46353,0,965,5,"state",14,4,-1]"#;
        let grant = SKILL[4].replace("965,7", "965,5");
        let rows = [SKILL[0], SKILL[2], SKILL[3], attach, state, &grant];
        assert!(
            projected(965, &rows)
                .unwrap()
                .contains("skill 14 171798691840")
        );
        refused(
            &[rows[0], rows[1], rows[2], attach, &grant],
            "seq 46351 damage",
        );
    }

    #[test]
    fn a_mode_switch_can_interrupt_its_grant_before_add_returns() {
        let start = r#"[46420,0,966,7,"buff56","OnStart",1,14,14,14,0,"switch","switch","64424509440","64424509440"]"#;
        let end = SKILL[5].replace("18,14,0,0", "18,14,1,0");
        let add =
            r#"[46455,0,966,7,"add54",1,14,14,"switch","switch","64424509440","64424509440",1,14]"#;
        let rows = [&SKILL[..4], &[start, &end, add]].concat();
        assert!(
            projected(966, &rows)
                .unwrap()
                .ends_with("7 buff_on 14 1 14 switch\n")
        );
        refused(&rows[..6], "ends without the add54");
        let unrelated = add.replace("1,14]", "1,15]");
        refused(
            &[&rows[..6], &[&*unrelated]].concat(),
            "ends without the add54",
        );
    }

    // 120-r2b.3 F2947, with the buff IDs in this sample starting at one.
    #[test]
    fn same_frame_interruption_needs_the_grant_that_straddles_it() {
        let start = r#"[46360,0,965,7,"buff56","OnStart",1,14,14,14,0,"switch","switch","64424509440","64424509440"]"#;
        let end = r#"[46365,0,965,7,"castEnd",18,14,1,0,"64424509440",1,"64424509440"]"#;
        let add =
            r#"[46370,0,965,7,"add54",1,14,14,"switch","switch","64424509440","64424509440",1,14]"#;
        let rows = [&SKILL[..4], &[start, end, add]].concat();
        assert_eq!(
            projected(965, &rows).unwrap(),
            "F 965\n5 skill 14 171798691840\n7 cast_end 14 1 64424509440 64424509440\n\
             7 buff_on 14 1 14 switch\n"
        );
        refused(&rows[..6], "ends without the add54");
        for (i, from, to) in [
            (4, "46360", "46348"),
            (4, "OnStart", "OnEnable"),
            (5, "18,14,1", "18,14,0"),
            (5, "64424509440", "64567674880"),
            (5, "64424509440\"]", "0\"]"),
            (6, "1,14]", "1,15]"),
            (6, "switch", "other"),
            (6, "965,7", "965,9"),
            (6, "46370", "9000005"),
        ] {
            let changed = rows[i].replace(from, to);
            let mut other = rows.clone();
            other[i] = &changed;
            refused(&other, "ends without the add54");
        }
        let zero = r#"[46360,0,965,7,"buff56","OnStart",1,14,14,14,0,"charge","charge","0","0"]"#;
        let immediate = end.replace("64424509440", "0");
        refused(
            &[&SKILL[..4], &[zero, &immediate]].concat(),
            "ends without the add54",
        );
        let late = [start, end, add].map(|r| r.replace("965,7", "967,7"));
        let late = late.each_ref().map(String::as_str);
        refused(&[&SKILL[..4], &late].concat(), "ends without the add54");
        // 120-r2a.8 F4537: a permanent talent returns inside the interrupted finite grant.
        let talent =
            r#"[46363,0,965,7,"add54",2,14,14,"talent","","-4294967296","-4294967296",1,14]"#;
        let mut nested = rows;
        nested.insert(5, talent);
        assert_eq!(
            projected(965, &nested).unwrap().matches("buff_on").count(),
            2
        );
        nested.pop();
        refused(&nested, "ends without the add54");
    }

    /// 120-r2b.7: a permanent grant whose OnStart switches the mode cuts the cast that brings it.
    #[test]
    fn a_permanent_grant_can_interrupt_its_cast() {
        let rows = [
            r#"[1028500,7,3252,7,"sp52",1217,"0x5000000000"]"#,
            r#"[1028501,7,3252,7,"castSlot",1217,0,155,26,[],"ActiveBuffAbility"]"#,
            r#"[1028502,7,3252,7,"sp52",1217,"0x0"]"#,
            r#"[1028503,7,3252,7,"damage",1217,"10110353005376","0",1217,"343597383680",1,2,0,0,"343597383680","343597383680",1,"-343597383680",0,"10110353005376","0"]"#,
            r#"[1028558,7,3253,7,"buff56","OnStart",1,1217,1217,1217,0,"huang_s_2_switch","huang_s_2_switch","-4294967296","-4294967296"]"#,
            r#"[1028565,7,3253,7,"castEnd",155,1217,1,0,"773093970114560",1,"773093970114560"]"#,
            r#"[1028574,7,3253,7,"add54",1,1217,1217,"huang_s_2_switch","huang_s_2_switch","-4294967296","-4294967296",1,1217]"#,
        ];
        assert_eq!(
            projected(3253, &rows).unwrap(),
            "F 3252\n7 skill 1217 343597383680\n\
             F 3253\n7 cast_end 1217 1 773093970114560 773093970114560\n\
             7 buff_on 1217 1 1217 huang_s_2_switch\n"
        );
        refused(&rows[..6], "ends without the add54");
        for (at, from, to) in [
            (&[4, 6][..], "-4294967296", "-8589934592"),
            (&[4], "OnStart", "OnEnable"),
            (&[5], "155,1217,1", "155,1217,0"),
            (&[5], "773093970114560", "64281344000"),
            (&[6], "1,1217]", "1,1218]"),
        ] {
            let mut other = rows.map(String::from);
            for &i in at {
                other[i] = rows[i].replace(from, to);
                assert_ne!(other[i], rows[i]);
            }
            refused(
                &other.each_ref().map(String::as_str),
                "ends without the add54",
            );
        }
    }

    #[test]
    fn permanent_grant_requires_the_infinite_timer_and_its_own_payment() {
        let rows = [
            r#"[353289,3,4890,3,"sp52",494,"0x600000000"]"#,
            r#"[353292,3,4890,3,"castSlot",494,0,508,97,[],"ActiveBuffAbility"]"#,
            r#"[353293,3,4890,3,"sp52",494,"0x0"]"#,
            r#"[353294,3,4890,3,"damage",494,"6614249664640","0",494,"25769803776",1,2,0,0,"25769803776","25769803776",1,"-25769803776",0,"6614249664640","0"]"#,
            r#"[353306,3,4890,7,"add54",1,494,494,"strong_s_1","strong_s_1","-4294967296","-4294967296",1,494]"#,
            r#"[353327,3,4891,7,"castEnd",508,494,0,0,"773093970114560",1,"773093970114560"]"#,
        ];
        assert_eq!(
            projected(4891, &rows).unwrap(),
            "F 4890\n3 skill 494 25769803776\n7 buff_on 494 1 494 strong_s_1\n\
             F 4891\n7 cast_end 494 0 773093970114560 773093970114560\n"
        );
        refused(&[&rows[..4], &rows[5..]].concat(), "ends without the add54");
        refused(&[rows[1], rows[4], rows[5]], "ends without the add54");
        for (i, from, to) in [
            (4, "-4294967296", "-8589934592"),
            (4, "-4294967296", "64424509440"),
            (4, "1,494]", "1,495]"),
            (5, "773093970114560", "64281344000"),
            (5, "773093970114560", "773093683783680"),
        ] {
            let changed = rows[i].replace(from, to);
            let mut other = rows;
            other[i] = &changed;
            refused(&other, "ends without the add54");
        }
    }

    #[test]
    fn multiple_distinct_grants_share_a_skill_timer() {
        let second =
            r#"[46371,0,965,7,"add54",2,14,14,"another","another","4294967296","4294967296",1,14]"#;
        let rows = [&SKILL[..5], &[second], &SKILL[5..]].concat();
        assert_eq!(
            projected(1416, &rows).unwrap().matches("buff_on").count(),
            2
        );
    }

    #[test]
    fn a_skill_is_its_payment_its_buff_and_the_end_of_its_cast() {
        assert_eq!(
            projected(1416, &SKILL).unwrap(),
            "F 965\n\
             5 skill 14 171798691840\n\
             7 buff_on 14 1 14 spot_s_1\n\
             F 966\n\
             7 cast_end 14 0 64281344000 64281344000\n\
             F 1416\n\
             3 buff_off 14 1\n"
        );
    }

    /// 100-p57-t battle 0: Toddifons' first skill is a group of two children, F1650 to F2250.
    #[test]
    fn a_group_and_its_other_child_belong_to_the_cast_of_one_skill() {
        const GROUP: [&str; 12] = [
            r#"[83693,0,1621,3,"sp52",20,"0x2000000000"]"#,
            r#"[87715,0,1650,5,"castSlot",20,0,34,9,[],"ActiveBuffAbility"]"#,
            r#"[87724,0,1650,5,"castSlot",20,0,35,10,[],"AnimatedActionToTargetAbility"]"#,
            r#"[87732,0,1650,5,"castSlot",20,0,33,11,[],"AbilityParallelGroup"]"#,
            r#"[87742,0,1650,5,"sp52",20,"0x0"]"#,
            r#"[87744,0,1650,5,"damage",20,"4578435137536","0",20,"137438953472",1,2,0,0,"137438953472","137438953472",1,"-137438953472",0,"4578435137536","0"]"#,
            r#"[87779,0,1650,7,"add54",1,20,20,"toddi_s_1[switch]","toddi_s_1[switch]","85899345920","85899345920",1,20]"#,
            r#"[87923,0,1651,7,"child57",20,33,"AbilityParallelGroup",35,0,0,2]"#,
            r#"[87925,0,1651,7,"castEnd",35,20,0,0,"0",1,"0"]"#,
            r#"[175030,0,2250,7,"child57",20,33,"AbilityParallelGroup",34,0,0,1]"#,
            r#"[175037,0,2250,7,"castEnd",33,20,0,0,"81920",1,"81920"]"#,
            r#"[175039,0,2250,7,"castEnd",34,20,0,0,"81920",1,"0"]"#,
        ];
        let written = projected(2250, &GROUP).unwrap();
        for line in [
            "5 skill 20 137438953472",
            "7 buff_on 20 1 20 toddi_s_1[switch]",
        ] {
            assert!(written.contains(line), "{line}\n{written}");
        }
        assert_eq!(written.matches("cast_end 20 0").count(), 3, "{written}");
        for (missing, expected) in [
            (&[1][..], "ability 35 of uid 20 casts without its group"),
            // The other child, with and without its end, and then the group.
            (&[2], "ability 33 of uid 20 casts without its group"),
            (&[2, 8], "ability 33 of uid 20 casts without its group"),
            (&[3], "uid 20 pays for the child of a group that does not"),
            (
                &[3, 10],
                "uid 20 pays for the child of a group that does not",
            ),
            (&[2, 3, 8, 10], "group 33 of uid 20 hears of 35 without"),
            (&[8], "ability 34 of uid 20 ends before its group"),
            (&[10], "ability 34 of uid 20 ends before its group"),
        ] {
            let rows = GROUP.iter().enumerate();
            let rows = rows.filter(|(at, _)| !missing.contains(at));
            refused(&rows.map(|(_, &row)| row).collect::<Vec<_>>(), expected);
        }
    }

    /// 100-p57-m battle 0, F1759 to F2359: the same skill marks UID 32.
    #[test]
    fn the_effect_of_a_mark_is_that_of_the_other_child_of_a_group() {
        const MARKED: [&str; 14] = [
            r#"[83813,0,1621,3,"sp52",22,"0x2000000000"]"#,
            r#"[100610,0,1759,5,"castSlot",22,0,46,9,[],"ActiveBuffAbility"]"#,
            r#"[100620,0,1759,5,"castSlot",22,0,47,10,[],"AnimatedActionToTargetAbility"]"#,
            r#"[100628,0,1759,5,"castSlot",22,0,45,11,[],"AbilityParallelGroup"]"#,
            r#"[100638,0,1759,5,"sp52",22,"0x0"]"#,
            r#"[100640,0,1759,5,"damage",22,"4578435137536","0",22,"137438953472",1,2,0,0,"137438953472","137438953472",1,"-137438953472",0,"4578435137536","0"]"#,
            r#"[100675,0,1759,7,"add54",1,22,22,"toddi_s_1[switch]","toddi_s_1[switch]","85899345920","85899345920",1,22]"#,
            r#"[100679,0,1759,7,"effect",47,22,32]"#,
            r#"[100686,0,1759,7,"add54",2,32,22,"toddi_s_1[mark]","toddi_s_1[mark]","85899345920","85899345920",1,22]"#,
            r#"[100841,0,1760,7,"child57",22,45,"AbilityParallelGroup",47,0,0,2]"#,
            r#"[100843,0,1760,7,"castEnd",47,22,0,0,"0",1,"0"]"#,
            r#"[193201,0,2359,7,"child57",22,45,"AbilityParallelGroup",46,0,0,1]"#,
            r#"[193208,0,2359,7,"castEnd",45,22,0,0,"81920",1,"81920"]"#,
            r#"[193210,0,2359,7,"castEnd",46,22,0,0,"81920",1,"0"]"#,
        ];
        let written = projected(2359, &MARKED).unwrap();
        let expected = "7 buff_on 22 1 22 toddi_s_1[switch]\n\
                        7 effect 22 32\n\
                        7 buff_on 32 2 22 toddi_s_1[mark]\n";
        assert!(written.contains(expected), "{written}");
        // Neither the group itself nor a child that has ended has one.
        let mut rows = MARKED.to_vec();
        let foreign = rows[7].replace("47,22", "45,22");
        rows[7] = &foreign;
        refused(&rows, "ability 45 of uid 22 takes effect without a cast");
        let late = r#"[100844,0,1760,7,"effect",47,22,32]"#;
        let rows = [&MARKED[..11], &[late], &MARKED[11..]].concat();
        refused(&rows, "ability 47 of uid 22 takes effect without a cast");
    }

    /// 100-p57-k: a node casts a group at F1006, which casts its next child within the end of the first
    /// one, and at F1047 an ability with a row `cast`.
    const CALLED: [&str; 16] = [
        r#"[87523,0,1006,7,"node57",87505,2,"TriggerAbility",20,1,63,33,33]"#,
        r#"[87528,0,1006,7,"castSlot",33,0,79,23,[],"ActiveBuffAbility"]"#,
        r#"[87532,0,1006,7,"castSlot",33,0,78,26,[],"AbilitySequenceGroup"]"#,
        r#"[87539,0,1006,7,"return57",87505,2,1]"#,
        r#"[87779,0,1008,7,"child57",33,78,"AbilitySequenceGroup",79,0,0,0]"#,
        r#"[87782,0,1008,7,"castSlot",33,0,80,24,[],"AnimatedActionToOwnerAbility"]"#,
        r#"[87793,0,1008,7,"childOut57",33,78,"AbilitySequenceGroup",79,0,0,1]"#,
        r#"[87794,0,1008,7,"castEnd",79,33,0,0,"773093970114560",1,"773093970114560"]"#,
        r#"[87878,0,1009,7,"effect",80,33,33]"#,
        r#"[90506,0,1038,7,"castEnd",80,33,0,0,"4096",1,"0"]"#,
        r#"[91357,0,1047,7,"node57",91356,0,"TriggerAbility",27,1,63,33,33]"#,
        r#"[91362,0,1047,7,"castSlot",33,0,73,13,[],"ActiveBuffAbility"]"#,
        r#"[91365,0,1047,7,"cast",73,"ActiveBuffAbility",33,33,1,1,1047,"0"]"#,
        r#"[91366,0,1047,7,"return57",91356,0,1]"#,
        r#"[91584,0,1049,7,"castEnd",73,33,0,0,"0",1,"0"]"#,
        r#"[93622,0,1068,7,"castEnd",78,33,0,0,"773085237022720",1,"773085237022720"]"#,
    ];

    #[test]
    fn an_ability_that_a_node_or_a_group_casts_is_no_skill() {
        assert_eq!(
            projected(1068, &CALLED).unwrap(),
            "F 1008\n\
             7 cast_end 33 0 773093970114560 773093970114560\n\
             F 1009\n\
             7 effect 33 33\n\
             F 1038\n\
             7 cast_end 33 0 4096 0\n\
             F 1047\n\
             7 cast 33 33 0\n\
             F 1049\n\
             7 cast_end 33 0 0 0\n\
             F 1068\n\
             7 cast_end 33 0 773085237022720 773085237022720\n"
        );
        // Outside of the node they would be skills, or casts of nothing.
        let without = |from: usize| [&CALLED[..from], &CALLED[from + 1..]].concat();
        refused(&without(0), "seq 87794 castEnd: ability 79");
        refused(&without(4), "seq 87878 effect: ability 80");
        refused(&without(10), "seq 91362 castSlot: the cast of a skill");
        refused(&without(2), "seq 93622 castEnd: ability 78");
        // Another unit casts nothing within them, and no row may end early.
        for (at, seq) in [(1, 87523), (5, 87779)] {
            let mut rows = CALLED;
            let other = rows[at].replace(r#""castSlot",33"#, r#""castSlot",34"#);
            rows[at] = &other;
            refused(
                &rows,
                &format!("of uid 34 casts within seq {seq} of uid 33"),
            );
        }
        let short = [
            (0, r#"[87523,0,1006,7,"node57",87505,2,"TriggerAbility"]"#),
            (3, r#"[87539,0,1006,7,"return57",87505]"#),
            (4, r#"[87779,0,1008,7,"child57"]"#),
            (6, r#"[87793,0,1008,7,"childOut57"]"#),
        ];
        for ((at, row), missing) in short.into_iter().zip(["12", "5..7", "5", "5..7"]) {
            let mut rows = CALLED;
            rows[at] = row;
            let field = if missing.contains("..") {
                "fields"
            } else {
                "field"
            };
            refused(&rows, &format!("missing {field} {missing}"));
        }
    }

    #[test]
    fn a_node_may_grant_sp_or_clear_it_without_a_skill_cast() {
        let rows = [
            r#"[444617,6,1515,3,"node57",444610,2,"ModifySp",27,1,63,1226,1226]"#,
            r#"[444619,6,1515,3,"sp52",1226,"0x100000000"]"#,
            r#"[444620,6,1515,3,"damage",1226,"0","0",1226,"4294967296",1,1,0,0,"0","0",1,"4294967296",0,"0","0"]"#,
            r#"[444621,6,1515,3,"return57",444610,2,1]"#,
            r#"[444622,6,1516,7,"node57",444620,3,"ClearCharacterSp",48,1,63,1226,1226]"#,
            r#"[444623,6,1516,7,"sp52",1226,"0x0"]"#,
            r#"[444624,6,1516,7,"damage",1226,"0","0",1226,"4294967296",1,2,0,0,"0","0",1,"-4294967296",0,"0","0"]"#,
        ];
        assert_eq!(projected(1516, &rows).unwrap(), "F 1516\n");
        refused(&rows[1..], "seq 444620 damage");
        refused(&rows[4..], "seq 444624 damage");
        let excess = r#"[444618,6,1515,3,"sp52",1226,"0x900000000"]"#;
        let clamped = rows[2].replacen("4294967296", "38654705664", 1);
        assert_eq!(
            projected(1515, &[rows[0], excess, rows[1], &clamped]).unwrap(),
            "F 1515\n"
        );
        refused(&[rows[0], rows[1], &clamped], "seq 444620 damage");
        let stopped = rows[2].replace(r#"1,"4294967296",0"#, r#"1,"0",0"#);
        assert_eq!(projected(1515, &[rows[0], &stopped]).unwrap(), "F 1515\n");
        refused(&[rows[0], rows[2]], "seq 444620 damage");
    }

    /// GetActionTarget (315CB7C) gives ModifySp the source of the node (120-r2a.4 #465871), or the target of
    /// the modifier that its list runs for (120-r1b.9 #849222).
    #[test]
    fn a_node_may_grant_sp_to_its_source_or_to_the_target_of_the_modifier() {
        let source = [
            r#"[465871,4,2970,3,"list57",465871,0,4,0,"projectile_chr_puzzle_1",650,645,647,0,281,650,53966532]"#,
            r#"[465872,4,2970,3,"node57",465871,0,"ApplyDamage",70,1,63,645,647]"#,
            r#"[465873,4,2970,3,"gate57",465871,0,1,1]"#,
            r#"[465874,4,2970,3,"list57",465874,465871,1,14,"puzzle_t_1",513,645,647,513,281,650,41196724]"#,
            r#"[465881,4,2970,3,"node57",465874,2,"ModifySp",73,1,63,645,647]"#,
            r#"[465882,4,2970,3,"gate57",465874,2,1,1]"#,
            r#"[465883,4,2970,3,"sp52",645,"0x200000000"]"#,
            r#"[465884,4,2970,3,"damage",645,"7988639170560","0",645,"8589934592",1,1,0,0,"8589934592","8589934592",1,"8589934592",0,"7988639170560","0"]"#,
            r#"[465885,4,2970,3,"return57",465874,2,1]"#,
        ];
        let modified = [
            r#"[849222,9,1529,3,"list57",849222,0,4,0,"projectile_chr_quercu_s2",1707,1693,1684,0,166,1707,53966532]"#,
            r#"[849223,9,1529,3,"node57",849222,0,"ApplyHeal",60,1,63,1693,1684]"#,
            r#"[849224,9,1529,3,"gate57",849222,0,1,1]"#,
            r#"[849225,9,1529,3,"list57",849225,849222,1,8,"demkni_t_2",2249,1693,1693,2249,166,1707,41196724]"#,
            r#"[849229,9,1529,3,"node57",849225,1,"ModifySp",62,1,63,1693,1693]"#,
            r#"[849230,9,1529,3,"gate57",849225,1,1,1]"#,
            r#"[849238,9,1529,3,"sp52",1684,"0x100000000"]"#,
            r#"[849239,9,1529,3,"damage",1684,"6455834027581","0",1693,"4294967296",1,1,0,0,"4294967296","4294967296",1,"4294967296",0,"6455834027581","0"]"#,
            r#"[849240,9,1529,3,"return57",849225,1,1]"#,
        ];
        assert_eq!(projected(2970, &source).unwrap(), "F 2970\n");
        assert_eq!(projected(1529, &modified).unwrap(), "F 1529\n");
        for (rows, changes) in [
            (
                source,
                &[
                    (
                        6,
                        r#""sp52",645"#,
                        r#""sp52",646"#,
                        7,
                        r#""damage",645"#,
                        r#""damage",646"#,
                    ),
                    (7, r#""0",645"#, r#""0",647"#, 7, "", ""),
                ][..],
            ),
            (
                modified,
                &[
                    (
                        6,
                        r#""sp52",1684"#,
                        r#""sp52",1685"#,
                        7,
                        r#""damage",1684"#,
                        r#""damage",1685"#,
                    ),
                    (1, "ApplyHeal", "IsHeal", 1, "", ""),
                    (1, "1693,1684]", "1692,1684]", 1, "", ""),
                    (3, "849225,849222", "849225,0", 3, "", ""),
                    (7, r#""0",1693"#, r#""0",1684"#, 7, "", ""),
                ][..],
            ),
        ] {
            for &(i, from, to, j, also, then) in changes {
                let mut rows = rows.map(String::from);
                for (at, from, to) in [(i, from, to), (j, also, then)] {
                    let other = rows[at].replacen(from, to, 1);
                    assert!(from.is_empty() || other != rows[at], "{from}");
                    rows[at] = other;
                }
                refused(
                    &rows.each_ref().map(String::as_str),
                    "damage: target type 1",
                );
            }
        }
    }

    /// TriggerAbility 3302554: _ownerType can name the source, which casts at the target (120-r2b.8).
    #[test]
    fn a_node_may_let_its_source_cast() {
        let rows = [
            r#"[1104391,8,1773,7,"node57",1104390,0,"TriggerAbility",32,1,63,1391,1396]"#,
            r#"[1104392,8,1773,7,"gate57",1104390,0,1,1]"#,
            r#"[1104393,8,1773,7,"castSlot",1391,1,105,15,[],"RangedAttack"]"#,
            r#"[1104394,8,1773,7,"cast",105,"RangedAttack",1391,1396,1,1,1773,"0"]"#,
            r#"[1104395,8,1773,7,"return57",1104390,0,1]"#,
        ];
        assert_eq!(
            projected(1773, &rows).unwrap(),
            "F 1773\n7 cast 1391 1396 0\n"
        );
        let third = rows[2].replace("1391", "1392");
        refused(
            &[rows[0], rows[1], &third, rows[3], rows[4]],
            "ability 105 of uid 1392 casts within seq 1104391 of uid 1396",
        );
        let child = r#"[1104391,8,1773,7,"child57",1396,99,"AbilityParallelGroupX",98,0,1,0]"#;
        refused(
            &[&[child], &rows[2..4]].concat(),
            "ability 105 of uid 1391 casts within seq 1104391 of uid 1396",
        );
    }

    /// ModifySp (31D6738) takes SP too, at 0 only what there is (120-r1a.8 #687746 and #687832).
    #[test]
    fn a_node_may_take_sp_down_to_zero() {
        let rows = [
            r#"[687740,8,30,3,"sp52",1598,"0x300000000"]"#,
            r#"[687747,8,31,3,"node57",687746,0,"ModifySp",15,1,63,1599,1598]"#,
            r#"[687749,8,31,3,"sp52",1598,"0x200000000"]"#,
            r#"[687750,8,31,3,"damage",1598,"429496729600","0",1599,"4294967296",1,2,0,0,"4294967296","4294967296",1,"-4294967296",0,"429496729600","0"]"#,
            r#"[687751,8,31,3,"return57",687746,0,1]"#,
        ];
        let empty = [
            r#"[687808,8,33,3,"sp52",1598,"0x0"]"#,
            r#"[687833,8,34,3,"node57",687832,0,"ModifySp",15,1,63,1602,1598]"#,
            r#"[687835,8,34,3,"sp52",1598,"0xffffffff00000000"]"#,
            r#"[687836,8,34,3,"sp52",1598,"0x0"]"#,
            r#"[687837,8,34,3,"damage",1598,"429496729600","0",1602,"4294967296",1,2,0,0,"4294967296","4294967296",1,"0",0,"429496729600","0"]"#,
        ];
        assert_eq!(projected(31, &rows).unwrap(), "F 31\n");
        assert_eq!(projected(34, &empty).unwrap(), "F 34\n");
        let damage = "damage: target type 1";
        let wrong = [
            unrefused(
                &rows,
                &[
                    (3..4, ",1,2,0,0", ",1,1,0,0", damage),
                    (3..4, r#""-4294967296""#, r#""4294967296""#, damage),
                    (3..4, r#""-4294967296""#, r#""0""#, damage),
                    (2..3, "0x2", "0x1", damage),
                    (1..2, "1599,1598", "1598,1598", damage),
                ],
            ),
            unrefused(
                &empty,
                &[
                    (3..4, "0x0", "0x100000000", damage),
                    (2..3, "0xffffffff", "0xfffffffe", damage),
                    (3..4, r#""sp52""#, r#""gone""#, damage),
                    (4..5, r#"1,"0",0"#, r#"1,"-4294967296",0"#, damage),
                ],
            ),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    /// NextAtkAdditionSkill (2A6E7AC) attaches an ability beside the attack, which stays (120-r2a.7).
    #[test]
    fn a_skill_may_add_an_ability_to_the_next_attack() {
        let rows = [
            r#"[927819,7,2370,3,"sp52",1326,"0x900000000"]"#,
            r#"[928022,7,2393,3,"sp52",1326,"0x0"]"#,
            r#"[928023,7,2393,3,"damage",1326,"7086696038400","0",1326,"38654705664",1,2,0,0,"38654705664","38654705664",1,"-38654705664",0,"7086696038400","0"]"#,
            r#"[928024,7,2393,3,"abilityIn","DoAttach",1326,149,38,0,0,"0"]"#,
            r#"[928025,7,2393,3,"castSlot",1326,0,152,43,["attack"],"Heal"]"#,
            r#"[928026,7,2393,3,"cast",152,"Heal",1326,1319,0,1,2393,"12240656384"]"#,
            r#"[928169,7,2408,7,"effect",152,1326,1319]"#,
            r#"[928364,7,2428,7,"abilityIn","DoDetach",1326,149,38,0,0,"0"]"#,
            r#"[928365,7,2428,7,"castEnd",152,1326,0,0,"7229865984",1,"7229865984"]"#,
        ];
        assert_eq!(
            projected(2428, &rows).unwrap(),
            "F 2393\n3 skill 1326 38654705664\n3 cast 1326 1319 12240656384\n\
             F 2408\n7 effect 1326 1319\n\
             F 2428\n7 cast_end 1326 0 7229865984 7229865984\n"
        );
        let unpaid = "seq 928023 damage: target type 1";
        let wrong = unrefused(
            &rows,
            &[
                (3..4, r#""abilityIn""#, r#""gone""#, unpaid),
                (3..4, "DoAttach", "DoDetach", unpaid),
                (3..4, "1326,149", "1327,149", unpaid),
                (3..4, "928024,7,2393", "928027,7,2393", unpaid),
                (3..4, "2393,3", "2393,5", unpaid),
                (4..6, "2393,3", "2393,5", unpaid),
            ],
        );
        assert_eq!(wrong, [""; 0]);
    }

    /// AppearSkill (2A4ED10) casts an attack as its unit is deployed, and takes no SP (120-r2b.4).
    #[test]
    fn a_deployment_may_cast_an_attack_without_a_payment() {
        let slot = r#"[361908,4,60,5,"castSlot",559,0,111,2,[],"MeleeAttack"]"#;
        let deploy = r#"[361909,4,60,5,"deploy",2147483866,3,[3,6],1,0,559,"Character",[0,0,0,1056964608,1065353216,1065353216]]"#;
        let end = r#"[361994,4,88,7,"castEnd",111,559,0,0,"0",1,"0"]"#;
        let run = |rows: &[&str]| {
            skill_records(&sample(88, rows).unwrap(), |_| true)
                .map(|records| records.len())
                .map_err(|e| e.to_string())
        };
        assert_eq!(run(&[slot, deploy, end]), Ok(0));
        let unpaid = "ability 111 of uid 559 ends without a payment";
        for other in [
            deploy.replace(",559,", ",560,"),
            deploy.replace("60,5", "61,5"),
            deploy.replace("361909", "361907"),
        ] {
            assert!(run(&[slot, &other, end]).unwrap_err().contains(unpaid));
        }
    }

    /// 120-r2a.6: RangedHeal is a Heal, and as a skill it pays like one.
    #[test]
    fn a_ranged_heal_can_be_a_skill() {
        let rows = [
            r#"[581757,6,2731,3,"sp52",888,"0xd00000000"]"#,
            r#"[586088,6,2890,5,"castSlot",888,0,164,51,[],"RangedHeal"]"#,
            r#"[586089,6,2890,5,"sp52",888,"0x0"]"#,
            r#"[586090,6,2890,5,"damage",888,"6657199308800","0",888,"55834574848",1,2,0,0,"55834574848","55834574848",1,"-55834574848",0,"6657199308800","0"]"#,
            r#"[586537,6,2904,7,"effect",164,888,873]"#,
            r#"[587208,6,2920,7,"castEnd",164,888,0,0,"4096",1,"0"]"#,
        ];
        assert_eq!(
            projected(2920, &rows).unwrap(),
            "F 2890\n5 skill 888 55834574848\nF 2904\n7 effect 888 873\n\
             F 2920\n7 cast_end 888 0 4096 0\n"
        );
        refused(
            &[&rows[..2], &rows[4..]].concat(),
            "ability 164 of uid 888 ends without a payment",
        );
        refused(&rows[..5], "the cast of a skill does not end");
    }

    /// 120-r2a.5: the attack that a group selects can be a RangedAttackWithExtraActions.
    #[test]
    fn a_selected_attack_can_have_extra_actions() {
        let rows = [
            r#"[502857,5,1788,3,"castSlot",760,1,150,37,[],"RangedAttackWithExtraActions"]"#,
            r#"[502858,5,1788,3,"cast",150,"RangedAttackWithExtraActions",760,759,1,1,1788,"10932643839"]"#,
            r#"[502859,5,1788,3,"castSlot",760,1,148,39,["attack"],"AbilitySelectableGroup"]"#,
            r#"[502979,5,1802,7,"effect",150,760,759]"#,
            r#"[503743,5,1864,7,"castEnd",148,760,0,0,"52070399",1,"52070399"]"#,
            r#"[503744,5,1864,7,"castEnd",150,760,0,0,"52070399",1,"0"]"#,
        ];
        assert!(projected(1864, &rows).unwrap().contains("7 effect 760 759"));
        let missing = "group attack without a child cast in this step";
        let wrong = unrefused(
            &rows,
            &[
                (0..1, r#""castSlot""#, r#""gone""#, missing),
                (
                    1..2,
                    "1,1,1788",
                    "1,0,0",
                    "ability 150 of uid 760 refuses a cast",
                ),
                (4..5, "148,760", "149,760", missing),
                (5..6, r#""castEnd""#, r#""gone""#, missing),
            ],
        );
        assert_eq!(wrong, [""; 0]);
    }

    /// 120-r1b.9: a skill can be a target action alone, without a buff and a group.
    #[test]
    fn a_target_action_alone_can_be_a_skill() {
        let rows = [
            r#"[949068,9,3211,3,"sp52",1723,"0x2200000000"]"#,
            r#"[953355,9,3255,5,"castSlot",1723,0,224,49,[],"AnimatedActionToTargetAbility"]"#,
            r#"[953367,9,3255,5,"sp52",1723,"0x0"]"#,
            r#"[953368,9,3255,5,"damage",1723,"5441723564032","0",1723,"146028888064",1,2,0,0,"146028888064","146028888064",1,"-146028888064",0,"5441723564032","0"]"#,
            r#"[955919,9,3281,7,"effect",224,1723,1676]"#,
            r#"[958499,9,3305,7,"castEnd",224,1723,0,0,"6656",1,"0"]"#,
        ];
        assert_eq!(
            projected(3305, &rows).unwrap(),
            "F 3255\n5 skill 1723 146028888064\nF 3281\n7 effect 1723 1676\n\
             F 3305\n7 cast_end 1723 0 6656 0\n"
        );
        refused(
            &[&rows[..2], &rows[4..]].concat(),
            "ability 224 of uid 1723 ends without a payment",
        );
        let group = r#"[953356,9,3255,5,"castSlot",1723,0,226,50,[],"AbilityParallelGroup"]"#;
        refused(
            &[&rows[..2], &[group], &rows[2..]].concat(),
            "ability 224 of uid 1723 casts without its group",
        );
    }

    /// 120-r1a.2: the attack that a random group chooses can be a group, whose children start first.
    #[test]
    fn a_random_attack_can_be_a_parallel_group() {
        const NESTED: [&str; 27] = [
            r#"[110382,2,1769,3,"castSlot",275,0,142,42,[],"RangedAttack"]"#,
            r#"[110383,2,1769,3,"cast",142,"RangedAttack",275,286,1,1,1769,"9019430912"]"#,
            r#"[110384,2,1769,3,"castSlot",275,0,143,43,[],"RangedAttack"]"#,
            r#"[110386,2,1769,3,"cast",143,"RangedAttack",275,286,1,1,1769,"9019430912"]"#,
            r#"[110387,2,1769,3,"castSlot",275,0,141,44,[],"AbilityParallelGroup"]"#,
            r#"[110388,2,1769,3,"castSlot",275,0,137,51,["attack"],"AbilityRandomGroup"]"#,
            r#"[110888,2,1795,7,"effect",142,275,286]"#,
            r#"[111635,2,1832,7,"child57",275,141,"AbilityParallelGroup",142,0,0,2]"#,
            r#"[111636,2,1832,7,"childOut57",275,141,"AbilityParallelGroup",142,0,0,1]"#,
            r#"[111637,2,1832,7,"castEnd",142,275,0,0,"8192",1,"0"]"#,
            r#"[111650,2,1832,7,"child57",275,141,"AbilityParallelGroup",143,0,0,1]"#,
            r#"[111653,2,1832,7,"castSlot",275,0,148,48,[],"RangedAttack"]"#,
            r#"[111654,2,1832,7,"cast",148,"RangedAttack",275,286,0,1,1832,"9019430912"]"#,
            r#"[111655,2,1832,7,"castSlot",275,0,149,49,[],"RangedAttack"]"#,
            r#"[111656,2,1832,7,"cast",149,"RangedAttack",275,286,0,1,1832,"9019430912"]"#,
            r#"[111657,2,1832,7,"castSlot",275,0,147,50,[],"AbilityParallelGroup"]"#,
            r#"[111658,2,1832,7,"castSlot",275,0,137,51,["attack"],"AbilityRandomGroup"]"#,
            r#"[111659,2,1832,7,"castEnd",137,275,0,0,"8192",1,"9019430912"]"#,
            r#"[111660,2,1832,7,"castEnd",141,275,0,0,"8192",1,"0"]"#,
            r#"[111661,2,1832,7,"childOut57",275,141,"AbilityParallelGroup",143,0,0,0]"#,
            r#"[111662,2,1832,7,"castEnd",143,275,0,0,"8192",1,"0"]"#,
            r#"[111786,2,1839,7,"effect",148,275,286]"#,
            r#"[112984,2,1895,7,"child57",275,147,"AbilityParallelGroup",148,0,0,2]"#,
            r#"[112985,2,1895,7,"childOut57",275,147,"AbilityParallelGroup",148,0,0,1]"#,
            r#"[112986,2,1895,7,"castEnd",148,275,0,0,"8192",1,"0"]"#,
            r#"[112999,2,1895,7,"child57",275,147,"AbilityParallelGroup",149,0,0,1]"#,
            r#"[113010,2,1895,7,"childOut57",275,147,"AbilityParallelGroup",149,0,0,0]"#,
        ];
        let written = projected(1895, &NESTED).unwrap();
        assert_eq!(written.matches(" cast 275 286").count(), 4, "{written}");
        assert_eq!(written.matches("effect 275 286").count(), 2, "{written}");
        let beside = "uid 275 casts a skill beside another";
        let wrong = unrefused(
            &NESTED,
            &[
                // Without the random group nothing has chosen it.
                (5..6, r#""castSlot""#, r#""gone""#, beside),
                (5..6, "1769,3", "1769,5", beside),
                (4..5, r#""castSlot""#, r#""gone""#, beside),
                // Each child has a cast, and its end is heard by this group.
                (3..4, "1,1,1769", "1,0,0", beside),
                (10..11, "141,", "140,", beside),
            ],
        );
        assert_eq!(wrong, [""; 0]);
    }

    /// 120-r2b.2: the attack that a skill registers in the place of another can be a group.
    #[test]
    fn a_replaced_attack_can_be_a_parallel_group() {
        let rows = [
            r#"[262700,2,2200,3,"sp52",222,"0x300000000"]"#,
            r#"[262760,2,2213,3,"sp52",222,"0x0"]"#,
            r#"[262761,2,2213,3,"damage",222,"0","0",222,"12884901888",1,2,0,0,"12884901888","12884901888",1,"-12884901888",0,"0","0"]"#,
            r#"[262762,2,2213,3,"abilityIn","DoAttach",222,165,37,0,0,"0"]"#,
            r#"[262763,2,2213,3,"abilityIn","DoAttach",222,166,35,0,0,"0"]"#,
            r#"[262765,2,2213,3,"abilityIn","DoAttach",222,167,36,0,0,"0"]"#,
            r#"[262767,2,2213,3,"replace55",222,165,"AbilityParallelGroup","0","5583457280","5120",null]"#,
            r#"[262768,2,2213,3,"castSlot",222,0,166,35,[],"ActiveBuffAbility"]"#,
            r#"[262769,2,2213,3,"cast",166,"ActiveBuffAbility",222,211,0,1,2213,"773094113280000"]"#,
            r#"[262770,2,2213,3,"castSlot",222,0,167,36,[],"MultiMeleeAttack"]"#,
            r#"[262771,2,2213,3,"cast",167,"MultiMeleeAttack",222,211,0,1,2213,"3006477056"]"#,
            r#"[262772,2,2213,3,"castSlot",222,0,165,37,[],"AbilityParallelGroup"]"#,
            r#"[262794,2,2214,7,"child57",222,165,"AbilityParallelGroup",166,0,0,2]"#,
            r#"[262795,2,2214,7,"childOut57",222,165,"AbilityParallelGroup",166,0,0,1]"#,
            r#"[262796,2,2214,7,"castEnd",166,222,0,0,"773093970114560",1,"773093970114560"]"#,
            r#"[262868,2,2222,7,"effect",167,222,211]"#,
            r#"[262990,2,2234,7,"child57",222,165,"AbilityParallelGroup",167,0,0,1]"#,
        ];
        let written = projected(2234, &rows).unwrap();
        assert_eq!(written.matches(" cast 222 211").count(), 2, "{written}");
        assert!(written.contains("7 effect 222 211"), "{written}");
        let other = "ability 166 of uid 222 casts, expected its replaced attack to be Some(165)";
        let wrong = unrefused(
            &rows,
            &[
                (
                    16..17,
                    r#""child57""#,
                    r#""gone""#,
                    "casts, expected its replaced attack",
                ),
                (11..12, r#""castSlot""#, r#""gone""#, other),
                (11..12, "165,37", "164,37", other),
                (
                    9..10,
                    r#""castSlot""#,
                    r#""gone""#,
                    "casts, expected its replaced attack",
                ),
                (10..11, "1,2213,", "0,0,", other),
            ],
        );
        assert_eq!(wrong, [""; 0]);
    }

    /// SwitchMode detaches a selected attack that still casts, which then never ends (120-r2a.5).
    #[test]
    fn a_selected_attack_can_go_with_its_mode() {
        let rows = [
            r#"[506891,5,2223,3,"castSlot",760,1,150,37,[],"RangedAttackWithExtraActions"]"#,
            r#"[506892,5,2223,3,"cast",150,"RangedAttackWithExtraActions",760,768,0,1,2223,"10932643839"]"#,
            r#"[506893,5,2223,3,"castSlot",760,1,148,39,["attack"],"AbilitySelectableGroup"]"#,
            r#"[507002,5,2237,7,"effect",150,760,768]"#,
            r#"[507729,5,2298,3,"abilityIn","DoDetach",760,148,39,0,1,"351416321"]"#,
            r#"[507731,5,2298,3,"abilityIn","DoDetach",760,150,37,0,1,"351416321"]"#,
        ];
        assert!(projected(2298, &rows).unwrap().contains("7 effect 760 768"));
        let missing = "group attack without a child cast in this step";
        let wrong = unrefused(
            &rows,
            &[
                (4..5, r#""abilityIn""#, r#""gone""#, missing),
                (5..6, r#""abilityIn""#, r#""gone""#, missing),
                (5..6, "37,0,1", "37,0,0", missing),
                (4..5, "39,0,1", "39,1,1", missing),
                (5..6, "2298,3", "2298,5", missing),
            ],
        );
        assert_eq!(wrong, [""; 0]);
        let end = r#"[507700,5,2290,7,"castEnd",150,760,0,0,"0",1,"0"]"#;
        refused(&[&rows[..4], &[end], &rows[4..]].concat(), missing);
    }

    /// 120-r2a.6 and 120-r2b.6: two more nodes cast what belongs to no skill.
    #[test]
    fn a_node_can_cast_at_selected_targets_or_an_enemy_skill() {
        let selects = [
            r#"[597621,6,3155,7,"node57",597620,0,"TriggerAbilityUseSelector",79,1,63,907,885]"#,
            r#"[597622,6,3155,7,"gate57",597620,0,1,1]"#,
            r#"[597623,6,3155,7,"castSlot",907,0,209,63,[],"RangedAttack"]"#,
            r#"[597624,6,3155,7,"cast",209,"RangedAttack",907,882,1,1,3155,"3006477056"]"#,
            r#"[597625,6,3155,7,"return57",597620,0,1]"#,
        ];
        let enemy = [
            r#"[724880,6,2878,3,"node57",724822,8,"TriggerEnemySkill",145,1,63,846,846]"#,
            r#"[724881,6,2878,3,"gate57",724822,8,1,1]"#,
            r#"[724888,6,2878,3,"castSlot",846,1,222,187,[],"AnimatedActionToOwnerAbility"]"#,
            r#"[724891,6,2878,3,"cast",222,"AnimatedActionToOwnerAbility",846,846,0,1,2878,"4724464128"]"#,
            r#"[724892,6,2878,3,"castSlot",846,1,223,188,[],"MeleeAttack"]"#,
            r#"[724895,6,2878,3,"cast",223,"MeleeAttack",846,846,0,1,2878,"4294967296"]"#,
            r#"[724904,6,2878,3,"castSlot",846,1,220,191,[],"AbilityParallelGroup"]"#,
            r#"[724910,6,2878,3,"return57",724822,8,1]"#,
            r#"[727550,6,2908,7,"child57",846,220,"AbilityParallelGroup",223,0,0,5]"#,
            r#"[727551,6,2908,7,"childOut57",846,220,"AbilityParallelGroup",223,0,0,4]"#,
            r#"[727552,6,2908,7,"castEnd",223,846,0,0,"4096",1,"0"]"#,
        ];
        assert!(projected(3155, &selects).unwrap().contains("cast 907 882"));
        assert_eq!(
            projected(2908, &enemy)
                .unwrap()
                .matches("cast 846 846")
                .count(),
            2
        );
        let wrong = [
            unrefused(
                &selects,
                &[
                    (0..1, "907,885]", "908,885]", "casts within seq 597621"),
                    (0..1, "TriggerAbilityUse", "FindUse", "does not end"),
                ],
            ),
            unrefused(
                &enemy,
                &[
                    (0..1, "846,846]", "847,847]", "casts within seq 724880"),
                    (
                        0..1,
                        "TriggerEnemySkill",
                        "LogEnemySkill",
                        "casts without its group",
                    ),
                ],
            ),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    /// 120-r1b.8: what the end of one child starts detaches the group, which still hears of the other one.
    #[test]
    fn a_detached_group_hears_of_its_other_child() {
        let rows = [
            r#"[110382,2,1769,3,"castSlot",275,0,142,42,[],"RangedAttack"]"#,
            r#"[110383,2,1769,3,"cast",142,"RangedAttack",275,286,1,1,1769,"9019430912"]"#,
            r#"[110384,2,1769,3,"castSlot",275,0,143,43,[],"RangedAttack"]"#,
            r#"[110386,2,1769,3,"cast",143,"RangedAttack",275,286,1,1,1769,"9019430912"]"#,
            r#"[110387,2,1769,3,"castSlot",275,0,141,44,[],"AbilityParallelGroup"]"#,
            r#"[110388,2,1769,3,"castSlot",275,0,137,51,["attack"],"AbilityRandomGroup"]"#,
            r#"[111635,2,1832,7,"child57",275,141,"AbilityParallelGroup",142,0,0,2]"#,
            r#"[111636,2,1832,7,"childOut57",275,141,"AbilityParallelGroup",142,0,0,1]"#,
            r#"[111637,2,1832,7,"castEnd",142,275,0,0,"8192",1,"0"]"#,
            r#"[111640,2,1832,7,"abilityIn","DoDetach",275,137,51,0,1,"8192"]"#,
            r#"[111641,2,1832,7,"abilityIn","DoDetach",275,141,44,0,1,"8192"]"#,
            r#"[111642,2,1832,7,"abilityIn","DoDetach",275,143,43,0,0,"8192"]"#,
            r#"[111650,2,1832,7,"child57",275,141,"AbilityParallelGroup",143,0,0,1]"#,
            r#"[111661,2,1832,7,"childOut57",275,141,"AbilityParallelGroup",143,0,0,0]"#,
            r#"[111662,2,1832,7,"castEnd",143,275,0,0,"8192",1,"0"]"#,
        ];
        let written = projected(1832, &rows).unwrap();
        assert_eq!(written.matches("cast_end 275 0").count(), 2, "{written}");
        let alone = "group 141 of uid 275 hears of 143 without their casts";
        let wrong = unrefused(
            &rows,
            &[
                (10..11, "1832,7", "1831,7", alone),
                (11..12, "0,0,", "0,1,", alone),
            ],
        );
        assert_eq!(wrong, [""; 0]);
    }

    /// AbilityRandomGroup._SelectAbilityForRandomWithConfigurableProb (30667B8), 120-r1b.2.
    #[test]
    fn a_weighted_choice_of_an_attack_has_no_record() {
        let rows = [
            r#"[278798,2,887,3,"rng",0,"Sample",[],[1076101212,1070727214],226066192,[],0,1]"#,
            r#"[278799,2,887,3,"rng",0,"NextDouble",[],[1076101212,1070727214],62097728,[],0,1]"#,
            r#"[278800,2,887,3,"castSlot",465,0,143,42,[],"RangedAttack"]"#,
            r#"[278801,2,887,3,"cast",143,"RangedAttack",465,464,1,1,887,"9019430912"]"#,
            r#"[278802,2,887,3,"castSlot",465,0,144,43,[],"RangedAttack"]"#,
            r#"[278804,2,887,3,"cast",144,"RangedAttack",465,464,1,1,887,"9019430912"]"#,
            r#"[278805,2,887,3,"castSlot",465,0,142,44,[],"AbilityParallelGroup"]"#,
            r#"[278806,2,887,3,"castSlot",465,0,138,51,["attack"],"AbilityRandomGroup"]"#,
        ];
        let records = |rows: &[String]| {
            let rows: Vec<_> = rows.iter().map(String::as_str).collect();
            let battle = sample(950, &rows).unwrap();
            draw_records(&battle, |_| true)
                .map(|records| records.len())
                .map_err(|e| e.to_string())
        };
        assert_eq!(records(&rows.map(String::from)), Ok(0));
        for (at, from, to) in [
            (7, "AbilityRandomGroup", "AbilitySelectableGroup"),
            (7, "465,0,138", "466,0,138"),
            (7, "887,3", "887,5"),
            (2, "278800", "278797"),
            (2, "castSlot", "gone"),
            (1, "62097728", "62097732"),
            (1, "[],0,1", r#"["Range:1"],0,1"#),
            (0, "[],0,1", r#"["Range:1"],0,1"#),
        ] {
            let mut other = rows.map(String::from);
            other[at] = rows[at].replacen(from, to, 1);
            assert_ne!(other[at], rows[at]);
            assert!(records(&other).is_err(), "{from} -> {to}");
        }
    }

    /// SummonEnemiesFollowMyRoute and its coroutine (120-r1b.6, F1166 and F1167).
    #[test]
    fn a_summoned_enemy_has_a_runtime_route_and_no_spawn() {
        let rows = [
            r#"0,"pre","routeIndex",15,false,17"#,
            r#"1166,7,"node57",530204,2,"SummonEnemiesFollowMyRoute",42,1,63,1051,1051"#,
            r#"1166,7,"gate57",530204,2,1,1"#,
            r#"1166,7,"rng",0,"Sample",[],[3458460860,1068627549],226066192,["Range:53144632"],0,1"#,
            r#"1166,7,"rng",0,"NextDouble",[],[3458460860,1068627549],62097728,["Range:53144632"],0,1"#,
            r#"1166,7,"iterOut",0,1,"SpawnSummonedEnemyTrackedInGameMode",0,1,1,"<WaitForFixedSeconds>d__5",[4,4,0,4,0,0,0,0,0]"#,
            r#"1166,7,"return57",530204,2,1"#,
            r#"1167,7,"allocate",1065,"PropLikeEnemy",true,false,109942440"#,
            r#"1167,7,"foot",1065,[0,1061997772],[0,1065353216],[0,3192704208]"#,
            r#"1167,7,"CreateEnemy",1065,"enemy_1198_msfshu",5,17,[0,1065353216],[1,0],[3,7],[0,0,1,0,5,1,null,0],6,0"#,
            r#"1167,7,"spawnOut",1065,[3,4,0,5,0,1,1,0,0]"#,
            r#"1167,7,"rng",0,"Sample",[],[1298333305,1071742780],226066192,["Range:44296148"],1,2"#,
            r#"1167,7,"rng",0,"NextDouble",[],[1298333305,1071742780],62097728,["Range:44296148"],1,2"#,
            r#"1167,7,"rng",0,"Sample",[],[2679152759,1071140923],226066192,["Range:44296532"],2,3"#,
            r#"1167,7,"rng",0,"NextDouble",[],[2679152759,1071140923],62097728,["Range:44296532"],2,3"#,
            r#"1167,7,"iterOut",0,1,"SpawnSummonedEnemyTrackedInGameMode",1,-1,0,"<WaitForFixedSeconds>d__5",[4,5,0,5,0,1,1,0,0]"#,
            r#"1231,7,"OnRecycle",1065,null,-1,4,[1090364480,1064615016],[3,6,0,7,0,1,1,0,0]"#,
            r#"1231,7,"_OnEnemyRecycled",0,1,"PropLikeEnemy",null,[3,6,0,7,0,1,1,0,0],[3,5,0,7,0,1,1,0,0]"#,
        ];
        let run = |rows: &[String]| -> Result<Records> {
            let lines = rows.iter().enumerate();
            let text: Vec<_> = lines
                .map(|(at, row)| format!("[{},0,{row}]", at + 1))
                .collect();
            let b = read_run(text.join("\n").as_bytes(), 0, &["a"])?.remove(0)?;
            let in_battle = |row: &Row| row.frame() > 0;
            let mut spawns = HashMap::new();
            let mut records = spawn_records(&b, in_battle, &mut spawns)?;
            let start = row(json!([1, 0, 0, "pre", "StartGame"]));
            records.extend(recycle_records(&b, &start, &spawns)?);
            assert!(draw_records(&b, in_battle)?.is_empty());
            Ok(records)
        };
        let rows = rows.map(String::from);
        let records = run(&rows).unwrap();
        let events: Vec<_> = records.iter().map(|(_, record)| &record.event).collect();
        assert!(matches!(
            events[..],
            [
                Event::Foot { uid: 1065, .. },
                Event::Recycle { uid: 1065, .. }
            ]
        ));
        let counts = "[4,5,0,5,0,1,1,0,0]";
        for (at, from, to) in [
            (15, counts, "[3,5,0,5,0,1,1,0,0]"),
            (15, counts, "[3,4,0,5,0,1,1,0,0]"),
            (15, "1,-1,0", "1,1,1"),
            (15, "SpawnSummonedEnemyTrackedInGameMode", "_DoSpawn"),
            (15, "1167", "1168"),
            (1, "SummonEnemiesFollowMyRoute", "SummonEnemies"),
            (5, "0,1,1", "1,-1,0"),
            (10, "spawnOut", "gone"),
            (13, "44296532", "44296148"),
            (14, "[2679152759", "[2679152758"),
            (17, "PropLikeEnemy", "Character"),
        ] {
            let mut other = rows.clone();
            other[at] = rows[at].replacen(from, to, 1);
            assert_ne!(other[at], rows[at]);
            assert!(run(&other).is_err(), "{at}: {from} -> {to}");
        }
    }

    /// 120-r2a.1 and 120-r1a.8: a battle can end before a cast does.
    #[test]
    fn a_skill_can_outlast_the_battle() {
        let buffs = [
            r#"[189211,1,2551,3,"sp52",135,"0x1d00000000"]"#,
            r#"[210881,1,2707,5,"castSlot",135,0,204,47,[],"ActiveBuffAbility"]"#,
            r#"[210882,1,2707,5,"sp52",135,"0x0"]"#,
            r#"[210883,1,2707,5,"damage",135,"7627861908096","0",135,"124554051584",1,2,0,0,"124554051584","124554051584",1,"-124554051584",0,"7627861908096","0"]"#,
            r#"[210899,1,2707,7,"add54",1,135,135,"thorns_s_2","thorns_s_2","154618822656","154618822656",1,135]"#,
        ];
        let wraps = [
            r#"[948141,8,5750,3,"sp52",1598,"0x1f400000000"]"#,
            r#"[948201,8,5751,3,"castSlot",1598,0,97,120,[],"ActiveAbilityWrapper"]"#,
            r#"[948202,8,5751,3,"sp52",1598,"0x0"]"#,
            r#"[948203,8,5751,3,"damage",1598,"429496729600","0",1598,"2147483648000",1,2,0,0,"2147483648000","2147483648000",1,"-2147483648000",0,"429496729600","0"]"#,
            r#"[948256,8,5751,7,"abilityIn","DoAttach",1598,98,119,0,0,"0"]"#,
        ];
        assert!(projected(2719, &buffs).unwrap().contains("skill 135"));
        assert!(projected(6760, &wraps).unwrap().contains("skill 1598"));
        let running = "the cast of a skill does not end";
        let until = |frame, rows: &[&str]| {
            let error = projected(frame, rows).unwrap_err().to_string();
            assert!(error.contains(running), "{error}");
        };
        // 36 seconds are 1080 frames.
        assert!(projected(2707 + 1079, &buffs).is_ok());
        until(2707 + 1081, &buffs);
        until(2719, &buffs[..4]);
        until(2719, &[buffs[1], buffs[4]]);
        until(6760, &wraps[..4]);
        until(6760, &[wraps[1], wraps[4]]);
        let detached = r#"[948300,8,5800,7,"abilityIn","DoDetach",1598,98,119,0,0,"0"]"#;
        until(6760, &[&wraps[..], &[detached]].concat());
        let later = wraps[4].replace("5751,7", "5752,7");
        until(6760, &[&wraps[..4], &[&*later]].concat());
    }

    /// 120-r2a.7: what a deployment casts can be a passive.
    #[test]
    fn a_deployment_may_cast_a_passive() {
        let rows = [
            r#"[961061,7,4380,5,"castSlot",1391,0,253,72,[],"PassiveBuffAbility"]"#,
            r#"[961062,7,4380,5,"deploy",2147483850,0,[2,7],1,0,1391,"Character",[0,0,0,1056964608,1065353216,1065353216]]"#,
            r#"[961125,7,4381,7,"castEnd",253,1391,0,0,"0",1,"0"]"#,
        ];
        assert!(
            projected(4381, &rows)
                .unwrap()
                .contains("7 cast_end 1391 0 0 0")
        );
        refused(
            &[rows[0], rows[2]],
            "ability 253 of uid 1391 ends without a cast",
        );
    }

    /// 120-r1a.9: a buff of loading has a number at or below that of the last one before StartGame.
    #[test]
    fn a_buff_of_loading_can_end_in_the_battle() {
        let on = r#"[991577,9,0,"pre","add54",2349,2013,2013,"bell_inactive","bell_inactive","-4294967296","-4294967296",1,2013]"#;
        let off = r#"[1002281,9,243,3,"mark54",2349,"-4294967296"]"#;
        let again = r#"[1002286,9,243,3,"mark54",2349,"-4294967296"]"#;
        let run = |rows: &[&str]| {
            let mut b = sample(243, rows)?;
            b.rows.get_mut("StartGame").unwrap()[0].0[0] = json!(991628);
            b.buffs = 2362;
            Ok::<_, Box<dyn Error>>(project(&b, Input::default())?.to_string())
        };
        let written = run(&[on, off, again]).unwrap();
        let number = 2349u32.wrapping_sub(2362);
        assert_eq!(
            written
                .matches(&format!("buff_off 2013 {number}\n"))
                .count(),
            1,
            "{written}"
        );
        assert!(!written.contains("buff_on"), "{written}");
        let gone = r#"[991600,9,0,"pre","mark54",2349,"-4294967296"]"#;
        for rows in [&[off][..], &[on, gone, off]] {
            let error = run(rows).unwrap_err().to_string();
            assert!(error.contains("buff 2349 without add54"), "{error}");
        }
    }

    /// _GetUniqueIdByPlayerId 2BDC26C counts the cards of the level from 1 (120-r1b.1, a trap_001_crate).
    #[test]
    fn a_level_may_bring_its_own_token_cards() {
        let run = |level: &str, cards: &[Value]| {
            let (mut b, case, troop) = paired();
            b.rows.get_mut("StartGame").unwrap()[0].0[5] = json!(level);
            let opening = b.rows.get_mut("card").unwrap();
            for (at, id) in cards.iter().enumerate() {
                let seq = 1101998 + at;
                opening.push(row(json!([
                    seq,
                    9,
                    0,
                    "pre",
                    "card",
                    id,
                    0,
                    1,
                    ["21474836480", "0"],
                    0
                ])));
            }
            convert(&b, &case, &troop)
        };
        let level = "Obt/Main/level_main_01-06";
        assert!(run(level, &[json!(1)]).unwrap().contains("card 1 0 1"));
        for cards in [
            &[json!(2)][..],
            &[json!(1), json!(1)],
            &[json!(1), json!(2)],
        ] {
            assert!(run(level, cards).is_err(), "{cards:?}");
        }
        assert!(run("Obt/Main/level_main_01-01", &[json!(1)]).is_err());
        assert!(run("Obt/Main/no_such_level", &[json!(1)]).is_err());
        let (mut b, case, troop) = paired();
        b.rows.get_mut("StartGame").unwrap()[0].0[5] = json!(level);
        let opening = b.rows.get_mut("card").unwrap();
        opening.insert(
            2,
            row(json!([
                1101950,
                9,
                0,
                "pre",
                "card",
                1,
                0,
                1,
                ["21474836480", "0"],
                0
            ])),
        );
        assert!(convert(&b, &case, &troop).is_err());
    }

    /// 120-r1b.6: ApplyModifier refuses the SP of a unit that has left, and so does the node (31D6A90).
    #[test]
    fn a_node_can_fail_to_grant_sp() {
        let rows = [
            r#"[556126,6,3240,5,"node57",556125,0,"ModifySp",148,1,63,1073,1073]"#,
            r#"[556127,6,3240,5,"gate57",556125,0,1,1]"#,
            r#"[556128,6,3240,5,"damage",1073,"7322919239680","0",1073,"38654705664",1,1,0,0,"38654705664","38654705664",0,"0",0,"7322919239680","0"]"#,
            r#"[556129,6,3240,5,"return57",556125,0,0]"#,
        ];
        assert_eq!(
            projected(3240, &rows).unwrap(),
            "F 3240\n5 cancel 1073 1073 0\n"
        );
        let damage = "seq 556128 damage: target type 1";
        let wrong = unrefused(
            &rows,
            &[
                (3..4, "0,0]", "0,1]", damage),
                (3..4, r#""return57""#, r#""gone""#, damage),
                (2..3, r#"0,"0",0"#, r#"0,"4294967296",0"#, damage),
            ],
        );
        assert_eq!(wrong, [""; 0]);
        let written = r#"[556127,6,3240,5,"sp52",1073,"0x900000000"]"#;
        refused(&[rows[0], written, rows[2], rows[3]], damage);
    }

    /// 120-r2a.5: SwitchMode restarts the state in which the payment has found its unit.
    #[test]
    fn an_attachment_can_switch_the_mode_in_any_state() {
        let rows = [
            r#"[514205,5,2961,3,"sp52",792,"0x1e00000000"]"#,
            r#"[514206,5,2961,3,"sp52",792,"0x0"]"#,
            r#"[514207,5,2961,3,"damage",792,"9448928051200","0",792,"128849018880",1,2,0,0,"128849018880","128849018880",1,"-128849018880",0,"9448928051200","0"]"#,
            r#"[514208,5,2961,3,"abilityIn","DoAttach",792,221,65,0,0,"0"]"#,
            r#"[514216,5,2961,3,"state",792,2,-1]"#,
            r#"[514217,5,2961,3,"state",792,-1,2]"#,
            r#"[514224,5,2961,3,"add54",1,792,792,"pinecn_s_2[a]","pinecn_s_2[a]","85899345920","85899345920",1,792]"#,
        ];
        assert!(
            projected(2961, &rows)
                .unwrap()
                .contains("3 skill 792 128849018880")
        );
        let unpaid = "seq 514207 damage: target type 1";
        let wrong = unrefused(
            &rows,
            &[
                (4..5, "2,-1", "2,1", unpaid),
                (5..6, "-1,2", "-1,1", unpaid),
                (4..6, "792", "793", unpaid),
            ],
        );
        assert_eq!(wrong, [""; 0]);
    }

    /// IfReasonIsDeath (2B88AB0) holds for HP_ZERO_WITH_NO_SOURCE too (120-r2a.6). And 2B8D194: an enemy that
    /// harms nobody (Options.unharmful) takes no life at its exit (120-r1a.8).
    #[test]
    fn an_enemy_can_die_without_a_source_or_leave_without_harm() {
        let run = |reason: u8, unharmful: bool, life: bool| {
            let mut rows = vec![
                format!(r#"[10,0,5,7,"FinishMe",882,{reason},3,2,[1,2],[7,8,0,24,0,17,17,0,0]]"#),
                format!(r#"[11,0,5,7,"OnFinish",882,{reason},-1,2,[1,2],[7,8,0,24,0,17,17,0,0]]"#),
            ];
            if life {
                rows.push(r#"[12,0,5,7,"SetLifePoint",2,0,0,[0,[[0,3]]],1]"#.into());
                rows.push(r#"[13,0,5,7,"lifeOut",[0,[[0,2]]],[6,8,0,24,0,18,17,1,0]]"#.into());
            }
            let rows: Vec<_> = rows.iter().map(String::as_str).collect();
            let spawn = Spawn {
                frame: 1,
                key: "enemy".into(),
                route_index: Some(0),
                position: (0, 0),
                unharmful,
            };
            finish_records(&sample(5, &rows)?, &HashMap::from([(882, spawn)]))
        };
        for reason in [2, 8] {
            let records = run(reason, false, false).unwrap();
            assert!(matches!(records[0].1.event, Event::Death { uid: 882, .. }));
        }
        for reason in [0, 3, 4, 5, 6, 7, 9, 10, 11, 12] {
            assert!(run(reason, false, false).is_err(), "{reason}");
        }
        let records = run(1, false, true).unwrap();
        assert!(matches!(records[0].1.event, Event::Finish { life: 2, .. }));
        assert!(run(1, true, false).unwrap().is_empty());
        for (unharmful, life, expected) in [
            (false, false, "missing SetLifePoint"),
            (true, true, "unmatched life change"),
        ] {
            let error = run(1, unharmful, life).err().unwrap().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }

    /// 2A36748-2A367F8: the exit of a harmful summoned enemy raises validMissed alone (120-r1b.6).
    #[test]
    fn a_summoned_enemy_that_leaves_is_missed_but_not_finished() {
        let rows = [
            r#"[583991,6,4908,7,"CreateEnemy",1245,"enemy_1198_msfshu",5,67,[0,1065353216],[1,0],[3,7],[0,0,1,0,70,1,null,0],6,0]"#,
            r#"[592185,6,5150,3,"FinishMe",1245,1,7,5,[1088422098,1077742351],[19,21,0,73,0,14,14,0,0]]"#,
            r#"[592187,6,5150,3,"OnFinish",1245,1,-1,5,[1088422098,1077742351],[19,21,0,73,0,14,14,0,0]]"#,
            r#"[592188,6,5150,3,"SetLifePoint",2,0,0,[0,[[0,3]]],40819064]"#,
            r#"[592189,6,5150,3,"lifeOut",[0,[[0,2]]],[18,21,0,73,0,14,14,1,0]]"#,
        ];
        let run = |rows: &[&str]| {
            let spawn = Spawn {
                frame: 4908,
                key: "enemy_1198_msfshu".into(),
                route_index: None,
                position: (0, 1065353216),
                unharmful: false,
            };
            finish_records(&sample(5150, rows)?, &HashMap::from([(1245, spawn)]))
        };
        let records = run(&rows).unwrap();
        assert!(
            matches!(&records[0].1.event, Event::Finish { life: 2, counts, .. } if counts.finished_enemies_cnt == 14)
        );
        for (i, from, to) in [
            (0, "70,1,null", "70,0,null"),
            (0, "[0,0,1,0,70", "[1,0,1,0,70"),
            (0, "1245", "1246"),
            (4, "14,14,1,0", "14,14,0,0"),
            (4, "14,14,1,0", "15,14,1,0"),
        ] {
            assert!(rows[i].contains(from));
            let changed = rows[i].replace(from, to);
            let mut other = rows;
            other[i] = &changed;
            let error = run(&other).err().unwrap().to_string();
            assert!(error.contains("validMissed"), "{from} -> {to}: {error}");
        }
        // The exit counts from its own row on, not before.
        let death = |seq: u32| {
            let finish =
                format!(r#"[{seq},6,5150,3,"FinishMe",1245,2,7,5,[0,0],[18,21,0,73,0,14,14,1,0]]"#);
            let battle = sample(5150, &[rows[0], rows[2], &finish]).unwrap();
            battle.counts(&battle.rows("FinishMe")[0]).is_ok()
        };
        assert_eq!([592186, 592190].map(death), [false, true]);
    }

    /// _BuildAtInternal (2B5ED40) makes the trap that a stage places like an operator (120-r2b.7).
    #[test]
    fn a_trap_placed_in_the_battle_is_allocated() {
        let allocate = r#"[995552,7,1049,7,"allocate",1220,"Trap",false,true,109942440]"#;
        let preset = r#"[995554,7,1049,7,"preset",1220,"Trap","trap_004_iceblock"]"#;
        let run = |rows: &[&str]| {
            let battle = sample(1049, rows).unwrap();
            spawn_records(&battle, |_| true, &mut HashMap::new())
        };
        let records = run(&[allocate, preset]).unwrap();
        assert!(matches!(records[0].1.event, Event::Allocate { uid: 1220 }));
        for other in [
            preset.replace("1220", "1221"),
            preset.replace(r#"1220,"Trap""#, r#"1220,"Token""#),
            preset.replace("1049,7", "1050,7"),
        ] {
            assert!(run(&[allocate, &other]).is_err(), "{other}");
        }
        assert!(run(&[&allocate.replace("Trap", "BossHudTrap"), preset]).is_err());
    }

    /// 120-r2b.8: SwitchMode attaches the attack that a group selects in the same step.
    #[test]
    fn a_selected_attack_can_have_just_been_attached() {
        let rows = [
            r#"[1107841,8,2268,3,"abilityIn","DoAttach",1391,109,24,0,0,"8160441344"]"#,
            r#"[1107843,8,2268,3,"abilityIn","DoAttach",1391,111,22,0,0,"0"]"#,
            r#"[1107849,8,2268,3,"castSlot",1391,0,111,22,[],"RangedAttack"]"#,
            r#"[1107852,8,2268,3,"cast",111,"RangedAttack",1391,1395,1,1,2268,"12025908224"]"#,
            r#"[1107853,8,2268,3,"castSlot",1391,0,109,24,["attack"],"AbilitySelectableGroup"]"#,
            r#"[1108126,8,2293,7,"effect",111,1391,1395]"#,
            r#"[1108762,8,2352,7,"castEnd",109,1391,0,0,"11264",1,"12025908224"]"#,
            r#"[1108763,8,2352,7,"castEnd",111,1391,0,0,"11264",1,"12025908224"]"#,
        ];
        let written = projected(2352, &rows).unwrap();
        assert!(written.contains("3 cast 1391 1395"), "{written}");
        assert_eq!(written.matches("cast_end 1391").count(), 2, "{written}");
        let other = rows[4].replace("1391,0,109", "1392,0,109");
        refused(
            &[&rows[..4], &[&*other], &rows[5..]].concat(),
            "group attack without a child cast",
        );
    }

    /// 100-p57-k: ClearCharacterSp of an operator without a skill.
    #[test]
    fn a_node_that_clears_the_sp_changes_nothing_without_any() {
        let clear = [
            r#"[87664,0,1007,7,"node57",87643,3,"ClearCharacterSp",24,1,63,33,33]"#,
            r#"[87666,0,1007,7,"sp52",33,"0x0"]"#,
            r#"[87667,0,1007,7,"damage",33,"4294967296","0",33,"0",1,1,0,0,"0","0",0,"0",0,"4294967296","0"]"#,
            r#"[87668,0,1007,7,"return57",87643,3,1]"#,
        ];
        let cancelled = "F 1007\n7 cancel 33 33 0\n";
        assert_eq!(projected(1007, &clear).unwrap(), cancelled);
        refused(&clear[1..], "seq 87667 damage: target type 1");
        let some = clear[1].replace("0x0", "0x100000000");
        refused(
            &[clear[0], &some, clear[2]],
            "seq 87667 damage: target type 1",
        );
    }

    /// 100-p57-k, F1069. The entry into the first state has no record.
    #[test]
    fn an_operator_whose_state_starts_again_enters_it_twice() {
        let rows = [
            r#"[71259,0,830,5,"deploy",2147483802,3,[3,5],1,0,33,"Character",[0,0,0,1056964608,1065353216,1065353216]]"#,
            r#"[71260,0,830,5,"state",33,-1,7]"#,
            r#"[74300,0,861,3,"state",33,7,1]"#,
            r#"[93769,0,1069,3,"state",33,1,-1]"#,
            r#"[93770,0,1069,3,"state",33,-1,1]"#,
        ];
        let states = projected(1069, &rows).unwrap();
        let (_, states) = states.split_once("F 861\n").unwrap();
        let expected = "3 char_state 33 7 1\nF 1069\n3 char_state 33 1 -1\n3 char_state 33 -1 1\n";
        assert_eq!(states, expected);
    }

    /// 100-p57-k, F1047 to F1069: buff 1 has no lifetime.
    #[test]
    fn a_buff_without_a_lifetime_takes_a_number_and_leaves_no_record() {
        let start = r#"[91355,0,1047,7,"buff56","OnStart",1,33,33,33,0,"kazema_stand_damage","kazema_stand_damage","0","0",0,0,[["ability_name",0,"1"]],0]"#;
        let mark = r#"[91368,0,1047,7,"mark54",1,"0"]"#;
        let next = r#"[93767,0,1069,3,"add54",2,33,33,"kazema_standin[switch]","kazema_standin[switch]","85899345920","85899345920",1,33]"#;
        assert_eq!(
            projected(1069, &[start, mark, next]).unwrap(),
            "F 1069\n3 buff_on 33 2 33 kazema_standin[switch]\n"
        );
        let lasts = start.replace("\"0\",\"0\"", "\"4096\",\"4096\"");
        refused(&[&lasts, next], "seq 93767 add54: buff 2, expected 1");
        refused(&[&lasts, mark], "seq 91368 mark54: buff 1 without add54");
    }

    #[test]
    fn a_modifier_that_is_neither_hp_nor_a_skill_payment_is_refused_by_its_type() {
        // DoApplyModifier writes only HP, SP and EP (27C2934).
        for kind in [2, 3, 4, 6, 7, 8] {
            let other = ELEMENT_LOSS.replace(",5,2,", &format!(",{kind},2,"));
            let expected = format!("seq 232875 damage: target type {kind}, expected HP (0)");
            refused(&[&other], &expected);
        }
        // 56-b battle 2, an enemy that pays for a skill.
        let enemy = r#"[468885,2,152,3,"damage",293,"25769803776000","0",293,"21474836480",1,2,0,0,"21474836480","21474836480",1,"-21474836480",0,"25769803776000","0"]"#;
        refused(
            &[enemy],
            "seq 468885 damage: target type 1, expected HP (0)",
        );
        // The payment without its cast, that of another class or unit, and SP that do not add up.
        let mut rows = SKILL;
        rows[1] = rows[7];
        refused(&rows[..4], "seq 46351 damage: target type 1");
        for (of, to) in [
            ("ActiveBuffAbility", "AbilitySequenceGroup"),
            ("14,0,18", "15,0,18"),
        ] {
            let other = SKILL[1].replace(of, to);
            let rows = [SKILL[0], &other, SKILL[2], SKILL[3], SKILL[4]];
            refused(&rows, "seq 46351 damage: target type 1");
        }
        let short = SKILL[0].replace("0x28", "0x27");
        let rows = [&short, SKILL[1], SKILL[2], SKILL[3], SKILL[4]];
        refused(&rows, "seq 46351 damage: target type 1");
    }

    /// 60-p53 battle 1.
    const ELEMENT_LOSS: &str = r#"[232875,1,844,7,"damage",84,"9882719834400","0",88,"424729304106",5,2,0,0,"424729304106","424729304106",1,"-424729304106",0,"9882719834400","0"]"#;

    /// 27C267C-2704: the row of a loss of EP has the HP that ApplyModifier has met and left.
    #[test]
    fn a_loss_of_ep_is_a_damage_with_the_hp_around_it() {
        assert_eq!(
            projected(844, &[ELEMENT_LOSS]).unwrap(),
            "F 844\n7 damage 84 88 9882719834400 424729304106 -424729304106 9882719834400\n"
        );
        // At an immune unit it returns 0 before the write (27C2684).
        let immune = ELEMENT_LOSS.replace(r#"1,"-424729304106",0,"98"#, r#"0,"0",0,"98"#);
        assert_eq!(
            projected(844, &[&immune]).unwrap(),
            "F 844\n7 cancel 84 88 0\n"
        );
        let differs = "seq 232875 damage: expected a loss of EP";
        let changes = [
            (0..1, ",5,2,", ",5,1,", differs),
            (0..1, ",5,2,", ",5,0,", differs),
            (0..1, r#""-424729304106""#, r#""424729304106""#, differs),
            (0..1, r#""-424729304106""#, r#""-424729304107""#, differs),
            (
                0..1,
                r#""-424729304106",0"#,
                r#""-424729304106",1"#,
                differs,
            ),
        ];
        assert_eq!(unrefused(&[ELEMENT_LOSS], &changes), [""; 0]);
        let changes = [
            (0..1, r#"0,"0",0,"98"#, r#"0,"-1",0,"98"#, differs),
            (0..1, ",5,2,", ",5,1,", differs),
        ];
        assert_eq!(unrefused(&[&immune], &changes), [""; 0]);
    }

    /// 27BE174-2B0: the loss that takes the last EP is cut there, and the break within the call hurts.
    #[test]
    fn a_loss_of_ep_changes_the_hp_only_by_a_write_within_it() {
        let rows = [
            r#"[232871,1,844,7,"hpIn56",84,"9882719834400","9878424867104",0,0,0,41690700]"#,
            r#"[232872,1,844,7,"hpOut56",84,"9878424867104"]"#,
            r#"[232873,1,844,7,"damage",84,"9882719834400","0",0,"4294967296",0,2,2,0,"4294967296","4294967296",1,"-4294967296",0,"9878424867104","0"]"#,
            r#"[232875,1,844,7,"damage",84,"9882719834400","0",88,"424729304106",5,2,0,0,"424729304106","424729304106",1,"-4294967296",0,"9878424867104","0"]"#,
        ];
        assert_eq!(
            projected(844, &rows).unwrap(),
            "F 844\n\
             7 damage 84 0 9882719834400 4294967296 -4294967296 9878424867104\n\
             7 damage 84 88 9882719834400 424729304106 -4294967296 9878424867104\n"
        );
        let unseen = "seq 232875 damage: expected the writes of the HP within a loss of EP";
        refused(&rows[2..], unseen);
        refused(&rows[1..], unseen);
        let changes = [
            (0..2, r#"56",84"#, r#"56",85"#, unseen),
            (0..2, "844,7", "843,7", unseen),
            (0..1, r#""9882719834400""#, r#""9882719834401""#, unseen),
            (1..2, r#""9878424867104""#, r#""9878424867103""#, unseen),
        ];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
    }

    /// Buff.Reset 273F364 copies the key of an inline BuffData as it is. An empty one is no missing one.
    #[test]
    fn a_buff_can_have_an_empty_key() {
        let add = SKILL[4].replace("spot_s_1", "");
        let rows = [&SKILL[..4], &[&add], &SKILL[5..]].concat();
        let text = projected(1416, &rows).unwrap();
        assert!(text.contains("7 buff_on 14 1 14 \nF 966\n"), "{text}");
        let missing = SKILL[4].replacen(r#""spot_s_1""#, "null", 1);
        let rows = [&SKILL[..4], &[&missing], &SKILL[5..]].concat();
        refused(&rows, "seq 46370 add54: field 8: expected a string");
        // Another token than one word stays out.
        let two = SKILL[4].replace("spot_s_1", "spot s_1");
        let rows = [&SKILL[..4], &[&two], &SKILL[5..]].concat();
        let trace = project(&sample(1416, &rows).unwrap(), Input::default()).unwrap();
        assert!(Trace::parse(&trace.to_string()).is_err());
    }

    #[test]
    fn a_battle_whose_buffs_the_rows_do_not_tell_is_refused() {
        // 60-p53 has the skill and no buff rows at all.
        let rows = [&SKILL[..4], &SKILL[5..6]].concat();
        refused(
            &rows,
            "seq 46454 castEnd: ability 18 of uid 14 ends without the add54 row of its buff",
        );
        refused(&SKILL[6..], "seq 81607 mark54: buff 1 without add54");
        // 70-p54 battle 2.
        let row = r#"[423989,2,552,3,"inject54","windup",149,149,"peak_performance[attack_speed]",[["attack_speed",1120403456,null]]]"#;
        refused(&[row], "seq 423989 inject54: the probe changed this battle");
    }

    #[test]
    fn a_cast_end_belongs_to_the_one_cast_of_its_unit() {
        // 60-p53 battle 1: ability 74 of UID 88 has no cast row.
        let cast = r#"[234556,1,868,7,"cast",76,"MeleeAttack",88,84,0,1,868,"5153960960"]"#;
        let other = r#"[234558,1,868,7,"castEnd",74,88,0,0,"5120",1,"5153960960"]"#;
        let own = r#"[234559,1,868,7,"castEnd",76,88,0,0,"5120",1,"5153960960"]"#;
        refused(
            &[cast, other, own],
            "ability 74 of uid 88 ends without a cast",
        );
        let beside = cast.replace("234556", "234557").replace("76,", "74,");
        refused(&[cast, &beside], "ability 74 of uid 88 casts beside 76");
        // The next cast of one ability begins before the last one ends.
        let first = cast.replace("234556", "234000").replace(",868", ",832");
        let last = own.replace("234559", "237000").replace(",868", ",904");
        assert!(projected(1000, &[&first, cast, own, &last]).is_ok());

        // 70-p54 battle 0: the heal of F1396 is dropped with its mode, and the melee casts next.
        let heal = r#"[80064,0,1396,3,"cast",20,"RangedHeal",14,19,1,1,1396,"10737418240"]"#;
        let detach = r#"[81444,0,1414,3,"abilityIn","DoDetach",14,20,6,0,1,"3985730924"]"#;
        let melee = r#"[81500,0,1420,3,"cast",19,"MeleeAttack",14,26,1,1,1420,"5153960960"]"#;
        assert!(projected(1500, &[heal, detach, melee]).is_ok());
        refused(&[heal, melee], "ability 19 of uid 14 casts beside 20");
    }

    /// The start frame that a refused CastToTarget leaves: 0 without a running cast, else that of it.
    #[test]
    fn a_refused_cast_leaves_no_record_and_changes_no_running_cast() {
        let slot = r#"[233999,1,832,7,"castSlot",88,0,76,14,["combat"],"MeleeAttack"]"#;
        let cast = r#"[234000,1,832,7,"cast",76,"MeleeAttack",88,84,1,1,832,"5153960960"]"#;
        let effect = r#"[234300,1,850,7,"effect",76,88,84]"#;
        let end = r#"[234559,1,868,7,"castEnd",76,88,0,0,"5120",1,"5153960960"]"#;
        // Within the end of the cast, after it, and while it runs.
        let within = r#"[234556,1,868,7,"cast",76,"MeleeAttack",88,84,0,0,0,"5120"]"#;
        let after = within.replace("234556,1,868", "234600,1,870");
        let during = within
            .replace("234556,1,868", "234100,1,840")
            .replace("0,0,0,", "0,0,832,");
        let expected = projected(1000, &[slot, cast, effect, end]).unwrap();
        assert_eq!(expected.matches(" cast 88 84 ").count(), 1);
        for rows in [
            [slot, cast, effect, within, end],
            [slot, cast, effect, end, &after],
            [slot, cast, &during, effect, end],
        ] {
            assert_eq!(projected(1000, &rows).unwrap(), expected);
        }
        // A start that nothing shows, one of a cast that has ended, and one that never ends.
        let refusal = "ability 76 of uid 88 refuses a cast";
        let other = during.replace(",832,", ",831,");
        refused(&[slot, cast, &other, effect, end], refusal);
        refused(&[cast, &during, effect, end], refusal);
        let stale = after.replace("0,0,0,", "0,0,832,");
        refused(&[slot, cast, effect, end, &stale], refusal);
        refused(&[slot, cast, effect, within], refusal);
        let late = end.replace("868,7", "869,3");
        refused(&[slot, cast, effect, within, &late], refusal);
        // Success with another start frame, and a failure that has started one.
        let expected = "expected a successful cast in the current frame";
        refused(&[&within.replace("0,0,0,", "0,1,0,")], expected);
        refused(&[&within.replace("0,0,0,", "0,0,868,")], expected);
        // Another cast runs since, whose slot no row shows.
        let next = cast
            .replace("234000,1,832", "234700,1,900")
            .replace("1,1,832", "1,1,900");
        let borrowed = during.replace("234100,1,840", "234800,1,910");
        let last = end.replace("234559,1,868", "234900,1,930");
        refused(&[slot, cast, effect, end, &next, &borrowed, &last], refusal);
    }

    #[test]
    fn a_refused_cast_is_a_complete_row() {
        let refusal = r#"[234600,1,870,7,"cast",76,"MeleeAttack",88,84,0,0,0,"5120"]"#;
        assert_eq!(projected(870, &[refusal]).unwrap(), "F 870\n");
        let changes = [
            (0..1, "870,7", "870,99", "phase 99 at F870"),
            (0..1, ",\"5120\"]", "]", "missing field 12"),
            (0..1, "\"5120\"", "5120", "field 12: expected a string"),
            (0..1, "88,84", "88,null", "field 8: expected an integer"),
        ];
        assert_eq!(unrefused(&[refusal], &changes), [""; 0]);
    }

    /// CastSkill.DoCast 2A62C4C and EnemySkill.CastToTarget 27AC0F4 give their ability a target, so one
    /// cast has both rows.
    const TARGETED: [&str; 7] = [
        r#"[43724,0,931,3,"sp52",14,"0x2800000000"]"#,
        r#"[46345,0,965,5,"castSlot",14,0,18,1,[],"MeleeAttack"]"#,
        r#"[46347,0,965,5,"cast",18,"MeleeAttack",14,30,1,1,965,"4294967296"]"#,
        r#"[46349,0,965,5,"sp52",14,"0x0"]"#,
        r#"[46351,0,965,5,"damage",14,"4456028568352","0",14,"171798691840",1,2,0,0,"171798691840","171798691840",1,"-171798691840",0,"4456028568352","0"]"#,
        r#"[46400,0,975,7,"effect",18,14,30]"#,
        r#"[46454,0,985,7,"castEnd",18,14,0,0,"4096",1,"4096"]"#,
    ];

    fn again(rows: &[&str]) -> Vec<String> {
        let later = |row: &&str| {
            let row = row.replacen("[4", "[5", 1).replace(",965", ",1165");
            row.replace(",931,", ",1131,")
                .replace(",975,", ",1175,")
                .replace(",985,", ",1185,")
        };
        rows.iter().map(later).collect()
    }

    #[test]
    fn a_skill_cast_with_its_target_ends_once_and_can_come_again() {
        let next = again(&TARGETED);
        let next: Vec<_> = next.iter().map(String::as_str).collect();
        assert_eq!(
            projected(1185, &[&TARGETED[..], &next].concat()).unwrap(),
            "F 965\n5 cast 14 30 4294967296\n5 skill 14 171798691840\n\
             F 975\n7 effect 14 30\nF 985\n7 cast_end 14 0 4096 4096\n\
             F 1165\n5 cast 14 30 4294967296\n5 skill 14 171798691840\n\
             F 1175\n7 effect 14 30\nF 1185\n7 cast_end 14 0 4096 4096\n"
        );
        refused(
            &[&TARGETED[..6], &next].concat(),
            "seq 56345 castSlot: uid 14 casts a skill beside another",
        );
        refused(&TARGETED[..6], "the cast of a skill does not end");
        let unpaid = [&TARGETED[1..3], &TARGETED[5..]].concat();
        refused(&unpaid, "the cast of a skill does not end");
    }

    /// The end of a skill that grants a buff proves its timer, which a cast within that end would hide.
    #[test]
    fn a_buff_skill_does_not_come_again_within_its_end() {
        let targeted = TARGETED[2].replace("MeleeAttack", "ActiveBuffAbility");
        let first = [SKILL[0], SKILL[1], &targeted, SKILL[2], SKILL[3]];
        let next = first.map(|row| {
            let row = row.replacen("[4", "[5", 1).replace(",931,", ",980,");
            row.replace("965,5", "985,7").replace("1,1,965", "1,1,985")
        });
        let next = next.each_ref().map(String::as_str);
        let end = SKILL[5].replace("46454,0,966", "57000,0,985");
        let grant = SKILL[4].replace("46370,0,965", "57001,0,985");
        let last = SKILL[5].replace("46454,0,966", "57100,0,986");
        let rows = [&first[..], &next, &[&*end, &grant, &last]].concat();
        let error = skill_records(&sample(1200, &rows).unwrap(), |_| true).err();
        let error = error.map(|error| error.to_string());
        let expected = "seq 56345 castSlot: uid 14 casts a skill beside another";
        assert_eq!(error.as_deref(), Some(expected));
    }

    /// 268A40C: without the switch to end it, a detached ability drops its cast.
    #[test]
    fn a_detached_skill_drops_only_a_cast_that_has_been_paid() {
        let detach = r#"[46420,0,980,3,"abilityIn","DoDetach",14,18,1,0,1,"4096"]"#;
        let next = again(&TARGETED);
        let next: Vec<_> = next.iter().map(String::as_str).collect();
        let direct = [&TARGETED[..2], &TARGETED[3..6]].concat();
        for rows in [&TARGETED[..6], &direct] {
            assert!(projected(1200, &[rows, &[detach], &next].concat()).is_ok());
            // It ends the cast itself, has none, or is another ability.
            for (of, to) in [("1,0,1,", "1,1,1,"), ("1,0,1,", "1,0,0,"), ("18,1", "19,1")] {
                let other = detach.replace(of, to);
                assert_ne!(other, detach);
                refused(
                    &[rows, &[&*other], &next].concat(),
                    "casts a skill beside another",
                );
            }
        }
        let unpaid = [TARGETED[1], detach];
        refused(&unpaid, "the cast of a skill does not end");
        // Another instance, whatever the mode of its skill.
        let other = detach.replace("18,1,", "18,2,");
        let mode = TARGETED[1].replace("14,0,18", "14,1,18");
        for slot in [TARGETED[1], &mode] {
            refused(
                &[&TARGETED[..1], &[slot], &TARGETED[2..6], &[&*other]].concat(),
                "seq 46420 abilityIn: ability 18 of uid 14 is not the instance that casts",
            );
        }
    }

    /// StartCastingInternal (268C370) writes the slot, and CastToTarget (268D79C) the cast on its return.
    #[test]
    fn a_slot_without_its_cast_tells_nothing_of_another() {
        let slot = r#"[46410,0,976,5,"castSlot",14,0,18,2,["attack"],"MeleeAttack"]"#;
        let refusal = r#"[46415,0,977,5,"cast",18,"MeleeAttack",14,30,0,0,976,"4096"]"#;
        let detach = r#"[46420,0,980,3,"abilityIn","DoDetach",14,18,2,0,1,"4096"]"#;
        let missing = "seq 46410 castSlot: expected its own successful cast in this step";
        let none = [(0..0, "", "", missing)];
        let paid = &TARGETED[..6];
        // The cast after it is of another slot, or none of this one.
        let attack = [
            r#"[46410,0,976,5,"castSlot",88,0,76,14,["combat"],"MeleeAttack"]"#,
            r#"[46412,0,976,5,"cast",76,"MeleeAttack",88,84,1,1,976,"5153960960"]"#,
        ];
        assert!(projected(976, &attack).is_ok());
        let again = attack[0].replace("46410", "46411");
        let wrong = [
            unrefused(&[paid, &[slot, refusal, detach]].concat(), &none),
            unrefused(&[paid, &[slot, detach]].concat(), &none),
            unrefused(&[attack[0], &again, attack[1]], &none),
            unrefused(
                &attack,
                &[
                    (1..2, "1,1,976", "1,0,0", missing),
                    (1..2, "976,5", "976,7", missing),
                    (1..2, "MeleeAttack", "RangedAttack", missing),
                    (1..2, "88,84", "89,84", missing),
                ],
            ),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    /// An ability that no CastToTarget starts has only the row of its slot, which is not of another cast.
    #[test]
    fn a_running_cast_keeps_its_own_slot() {
        let running = [
            r#"[233999,1,832,7,"castSlot",88,0,76,14,["combat"],"RangedHeal"]"#,
            r#"[234000,1,832,7,"cast",76,"RangedHeal",88,84,1,1,832,"5153960960"]"#,
        ];
        let direct = r#"[234050,1,840,7,"castSlot",88,0,76,15,[],"MultiRangedAttack"]"#;
        let refusal = r#"[234100,1,841,7,"cast",76,"RangedHeal",88,84,0,0,840,"5120"]"#;
        let detach = r#"[234200,1,842,7,"abilityIn","DoDetach",88,76,15,0,1,"5120"]"#;
        let refuses = "seq 234100 cast: ability 76 of uid 88 refuses a cast";
        let instance = "ability 76 of uid 88 is not the instance that casts";
        let wrong = [
            unrefused(
                &[&running[..], &[direct, refusal]].concat(),
                &[(0..0, "", "", refuses)],
            ),
            unrefused(
                &[&running[..], &[direct, detach]].concat(),
                &[(0..0, "", "", instance)],
            ),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
        let right = [
            refusal.replace("0,0,840", "0,0,832"),
            detach.replace("76,15", "76,14"),
        ];
        let right = right.each_ref().map(String::as_str);
        assert!(projected(842, &[&running[..], &[direct], &right].concat()).is_ok());
    }

    /// TryReduceSp 27AC234 takes nothing for a skill without a cost, which only an enemy casts unpaid.
    #[test]
    fn an_enemy_casts_a_free_skill_at_its_target() {
        let records = |rows: &[&str]| skill_records(&sample(1200, rows).unwrap(), |_| true);
        let free = [&TARGETED[1..3], &TARGETED[5..]].concat();
        let enemy = r#"[40000,0,900,7,"allocate",14,"Enemy",1,0,0]"#;
        let next = again(&free);
        let next: Vec<_> = next.iter().map(String::as_str).collect();
        assert!(records(&[&[enemy], &free[..], &next].concat()).is_ok());
        // The end of one starts the next.
        let end = free[3]
            .replace("46454,0,985", "59000,0,1165")
            .replace(",7,", ",5,");
        let within = [&[enemy], &free[..3], &next[..2], &[&*end], &next[2..]].concat();
        assert!(records(&within).is_ok());
        for (rows, expected) in [
            (free.clone(), "the cast of a skill does not end"),
            (
                [&[enemy], &free[..3], &next].concat(),
                "casts a skill beside another",
            ),
            // The row `cast` tells that EnemySkill has cast it.
            (vec![enemy, free[0], free[3]], "ends without a payment"),
        ] {
            let error = records(&rows).err().unwrap().to_string();
            assert!(error.contains(expected), "{expected}\n{error}");
        }
        // An enemy from before the battle, and one that comes after the cast.
        let late = enemy.replace("40000,0,900", "46360,0,966");
        let cast = "the cast of a skill does not end";
        let errors = [
            ([&[enemy], &free[..]].concat(), 40001),
            ([&free[..2], &[&*late], &free[2..]].concat(), 0),
        ]
        .map(|(rows, from)| {
            let battle = sample(1200, &rows).unwrap();
            let error = skill_records(&battle, |row| row.seq() >= from).err();
            error.map(|error| error.to_string())
        });
        assert_eq!(
            errors,
            [(); 2].map(|()| Some(format!("seq 46345 castSlot: {cast}")))
        );
    }

    /// Enemy.OnRecycle 2B8D364 ends the unit of this UID.
    #[test]
    fn a_recycled_enemy_casts_no_free_skill() {
        let free = [&TARGETED[1..3], &TARGETED[5..]].concat();
        let enemy = r#"[40000,0,900,7,"allocate",14,"Enemy",1,0,0]"#;
        let recycle = r#"[46000,0,960,7,"OnRecycle",14]"#;
        let error = |recycle: &str| {
            let rows = [&[enemy, recycle], &free[..]].concat();
            let error = skill_records(&sample(1200, &rows).unwrap(), |_| true).err();
            error.map(|error| error.to_string())
        };
        assert_eq!(error(&recycle.replace(",14]", ",15]")), None);
        let unended = "seq 46345 castSlot: the cast of a skill does not end";
        assert_eq!(error(recycle).as_deref(), Some(unended));
    }

    /// 120-r2b battle 0: a node casts the ability at F2437 and finds it still casting at F2458.
    #[test]
    fn a_node_refuses_to_cast_what_still_runs() {
        let rows = [
            r#"[33641,0,2437,7,"node57",33634,2,"TriggerAbility",39,1,63,38,38]"#,
            r#"[33643,0,2437,7,"castSlot",38,1,122,26,[],"MeleeAttack"]"#,
            r#"[33651,0,2437,7,"cast",122,"MeleeAttack",38,38,1,1,2437,"3221225472"]"#,
            r#"[33652,0,2437,7,"return57",33634,2,1]"#,
            r#"[33964,0,2452,7,"effect",122,38,58]"#,
            r#"[34129,0,2458,7,"node57",34122,2,"TriggerAbility",39,1,63,38,38]"#,
            r#"[34131,0,2458,7,"cast",122,"MeleeAttack",38,38,1,0,2437,"214751232"]"#,
            r#"[34132,0,2458,7,"return57",34122,2,1]"#,
            r#"[34172,0,2460,7,"castEnd",122,38,0,0,"0",1,"0"]"#,
        ];
        assert_eq!(
            projected(2460, &rows).unwrap(),
            "F 2437\n7 cast 38 38 3221225472\nF 2452\n7 effect 38 58\n\
             F 2460\n7 cast_end 38 0 0 0\n"
        );
        let mut other = rows;
        let started = rows[6].replace(",2437,", ",2436,");
        other[6] = &started;
        refused(
            &other,
            "seq 34131 cast: ability 122 of uid 38 refuses a cast",
        );
    }

    /// 120-r1b battle 0: a talent replaces one attack of UID 48.
    #[test]
    fn an_attack_that_a_talent_replaces_is_no_skill() {
        let rows = [
            r#"[13055,0,1568,3,"abilityIn","DoAttach",48,192,40,0,0,"0"]"#,
            r#"[13056,0,1568,3,"castSlot",48,0,192,40,[],"RangedAttack"]"#,
            r#"[13057,0,1568,3,"cast",192,"RangedAttack",48,37,1,1,1568,"4294967296"]"#,
            r#"[13178,0,1580,7,"effect",192,48,37]"#,
            r#"[13443,0,1598,7,"abilityIn","DoDetach",48,192,40,0,0,"0"]"#,
            r#"[13446,0,1598,7,"castSlot",48,0,196,44,["attack"],"RangedAttack"]"#,
            r#"[13447,0,1598,7,"cast",196,"RangedAttack",48,37,0,1,1598,"4294967296"]"#,
            r#"[13448,0,1598,7,"castEnd",192,48,0,0,"4096",1,"0"]"#,
        ];
        assert_eq!(
            projected(1598, &rows).unwrap(),
            "F 1568\n3 cast 48 37 4294967296\nF 1580\n7 effect 48 37\n\
             F 1598\n7 cast 48 37 4294967296\n7 cast_end 48 0 4096 0\n"
        );
        // Attached before, for another unit, another ability, or gone again; and without its own cast.
        let expected = "seq 13056 castSlot: the cast of a skill does not end";
        for (at, of, to) in [
            (0, "1568,3", "1567,3"),
            (0, "1568,3", "1568,2"),
            (0, "48,192", "49,192"),
            (0, "48,192", "48,193"),
            (0, "DoAttach", "DoDetach"),
            (2, "1568,3", "1568,5"),
        ] {
            let other = rows[at].replace(of, to);
            assert_ne!(other, rows[at]);
            let mut rows = rows;
            rows[at] = &other;
            refused(&rows, expected);
        }
        refused(&rows[..2], expected);
        let unended = [&rows[..7], &[]].concat();
        refused(&unended, "ability 196 of uid 48 casts beside 192");
        // Another instance than the attached one, and a cast of another class.
        let changes = [
            (0..1, "192,40", "192,41", expected),
            (2..3, "RangedAttack", "MeleeAttack", expected),
        ];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
    }

    /// 120-r1a battle 3 and 120-r2a battle 3: AppearSkill and a paid skill cast the wrapper of others.
    #[test]
    fn a_wrapper_casts_until_the_abilities_it_attaches_go() {
        let appear = [
            r#"[166020,3,3271,3,"castSlot",479,0,240,110,[],"ActiveAbilityWrapper"]"#,
            r#"[166021,3,3271,3,"state",479,7,1]"#,
            r#"[166024,3,3271,7,"abilityIn","DoAttach",479,241,109,1,0,"0"]"#,
            r#"[169126,3,3571,7,"abilityIn","DoDetach",479,241,109,1,0,"0"]"#,
            r#"[169127,3,3571,7,"castEnd",240,479,0,0,"40960",1,"0"]"#,
        ];
        let text = projected(3571, &appear).unwrap();
        assert!(text.ends_with("7 cast_end 479 0 40960 0\n"), "{text}");
        let paid = [
            r#"[344320,3,4056,3,"sp52",451,"0x4600000000"]"#,
            r#"[344323,3,4057,5,"castSlot",451,0,231,50,[],"ActiveAbilityWrapper"]"#,
            r#"[344324,3,4057,5,"sp52",451,"0x0"]"#,
            r#"[344325,3,4057,5,"damage",451,"3818225947744","0",451,"300647710720",1,2,0,0,"300647710720","300647710720",1,"-300647710720",0,"3818225947744","0"]"#,
            r#"[415240,3,4927,7,"castEnd",231,451,0,0,"118784",1,"0"]"#,
        ];
        assert_eq!(
            projected(4927, &paid).unwrap(),
            "F 4057\n5 skill 451 300647710720\nF 4927\n7 cast_end 451 0 118784 0\n"
        );
        let records = |rows: &[&str]| skill_records(&sample(5000, rows).unwrap(), |_| true);
        for (rows, expected) in [
            // Neither appears nor pays, appears in another step, and never starts or ends.
            (vec![appear[0], appear[4]], "ends without a payment"),
            (
                vec![appear[0], &appear[1].replace("3271,3", "3271,5"), appear[4]],
                "ends without a payment",
            ),
            (
                appear[1..].to_vec(),
                "ability 240 of uid 479 ends without a cast",
            ),
            (appear[..4].to_vec(), "the cast of a skill does not end"),
            // Only what it wraps can take effect.
            (
                vec![
                    appear[0],
                    appear[1],
                    r#"[166100,3,3300,7,"effect",240,479,477]"#,
                ],
                "ability 240 of uid 479 takes effect without a cast",
            ),
        ] {
            let error = records(&rows).err().unwrap().to_string();
            assert!(error.contains(expected), "{expected}\n{error}");
        }
        // Not even with a cast of its own.
        let cast =
            r#"[344330,3,4057,5,"cast",231,"ActiveAbilityWrapper",451,477,1,1,4057,"118784"]"#;
        let effect = r#"[344400,3,4100,7,"effect",231,451,477]"#;
        let error = records(&[&paid[..4], &[cast, effect], &paid[4..]].concat()).err();
        let error = error.map(|error| error.to_string());
        let expected = "seq 344400 effect: ability 231 of uid 451 takes effect without a cast";
        assert_eq!(error.as_deref(), Some(expected));
    }

    /// OnSpellStart 306D6E4 only attaches others, whatever has cast it.
    #[test]
    fn a_wrapper_that_a_node_casts_takes_no_effect() {
        let effect = r#"[91400,0,1048,7,"effect",73,33,33]"#;
        let rows = [&CALLED[10..14], &[effect], &CALLED[14..15]].concat();
        assert!(projected(1049, &rows).is_ok());
        let expected = "seq 91400 effect: ability 73 of uid 33 takes effect without a cast";
        let changes = [(1..3, "ActiveBuffAbility", "ActiveAbilityWrapper", expected)];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
    }

    /// 120-r2b battle 1 and 120-cla battle 7, there by a projectile.
    #[test]
    fn a_passive_takes_effect_on_the_target_of_its_own_actions() {
        let shot = [
            r#"[985042,7,2760,5,"abilityIn","DoAttach",1396,289,82,0,0,"0"]"#,
            r#"[988025,7,2814,3,"list57",988025,0,4,0,"projectile_crossbow",1398,1384,1396,0,266,1398,53966532]"#,
            r#"[988035,7,2814,3,"effect",289,1396,1396]"#,
            r#"[988048,7,2814,3,"list57",988048,988025,2,"DoApplyActionsOnTarget","TriggerWhenTakenDamageAbility",289,1396,1396,0,289,1398,53966532]"#,
        ];
        assert_eq!(
            projected(2814, &shot).unwrap(),
            "F 2814\n3 effect 1396 1396\n"
        );
        let rows = [
            r#"[62465,1,810,5,"abilityIn","DoAttach",117,116,20,0,0,"0"]"#,
            r#"[63236,1,825,7,"list57",63236,0,2,"DoApplyActionsOnTarget","MeleeAttack",109,111,117,0,109,0,53966532]"#,
            r#"[63240,1,825,7,"effect",116,117,117]"#,
            r#"[63242,1,825,7,"list57",63242,63236,1,0,"modify_sp[start]",118,117,117,118,116,0,41196724]"#,
            r#"[63253,1,825,7,"list57",63253,63236,2,"DoApplyActionsOnTarget","TriggerWhenTakenDamageAbility",116,117,117,0,116,0,53966532]"#,
        ];
        assert_eq!(projected(825, &rows).unwrap(), "F 825\n7 effect 117 117\n");
        let expected = "seq 63240 effect: ability 116 of uid 117 takes effect without a cast";
        for (at, from, to) in [
            (0, "117,116", "118,116"),
            (0, "117,116", "117,115"),
            (0, "DoAttach", "DoDetach"),
            (0, "62465", "63241"),
            (4, "TakenDamage", "DealDamage"),
            (4, "OnTarget", "OnTile"),
            (4, "116,117,117", "115,117,117"),
            (4, "116,117,117", "116,118,117"),
            (4, "116,117,117", "116,117,118"),
            (4, "0,116,0", "0,115,0"),
            (4, "825,7", "825,9"),
            (4, "63253,63236", "63252,63236"),
        ] {
            let other = rows[at].replace(from, to);
            assert_ne!(other, rows[at]);
            let mut rows = rows;
            rows[at] = &other;
            refused(&rows, expected);
        }
        refused(&rows[..4], expected);
        refused(&rows[1..], expected);
        let before = rows[4].replace("63253", "63239");
        refused(&[&rows[..2], &[&before], &rows[2..4]].concat(), expected);
        // An ability that casts at any time is none.
        let cast = r#"[62500,1,811,3,"castSlot",117,0,116,20,["attack"],"MeleeAttack"]"#;
        let own = r#"[62501,1,811,3,"cast",116,"MeleeAttack",117,111,1,1,811,"0"]"#;
        let end = r#"[62600,1,815,3,"castEnd",116,117,0,0,"0",1,"0"]"#;
        refused(&[&[rows[0], cast, own, end], &rows[1..]].concat(), expected);
        // One list is of one effect.
        let early = rows[2].replace("63240", "63241");
        refused(&[&rows[..3], &[&early], &rows[3..]].concat(), expected);
        let late = rows[2].replace("63240", "63254");
        refused(&[&rows[..], &[&late]].concat(), "seq 63254 effect");
        let twice = rows[4].replace("63253", "63254");
        refused(&[&rows[..], &[&twice]].concat(), expected);
        // The list runs within one from before the effect, or none, and OnCastOnTarget has called it.
        let changes = [
            (4..5, "63253,63236", "63253,63253", expected),
            (4..5, "63253,63236", "63253,63242", expected),
            (4..5, "53966532", "41196724", expected),
            (4..5, ",53966532]", "]", expected),
        ];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
        // Runs nest by calls (3377290), so the outer one is a list of the same step.
        let changes = [
            (4..5, "63253,63236", "63253,62465", expected),
            (4..5, "63253,63236", "63253,63235", expected),
            (1..2, "63236,0", "63235,0", expected),
            (1..2, "825,7", "825,5", expected),
        ];
        assert_eq!(unrefused(&rows, &changes), [""; 0]);
    }

    /// 120-r2b battle 4 and 120-r2a battle 6.
    #[test]
    fn a_launch_is_of_a_projectile_whose_flight_the_probe_sees() {
        let bounce = [
            r#"[378324,4,3014,7,"allocate",615,"BounceProjectile",false,false,43924136]"#,
            r#"[378327,4,3014,7,"launch","projectile_chr_pudd_s2",581,"-",142,615,"BounceProjectile",0]"#,
        ];
        let lasso = [
            r#"[573554,6,2453,7,"allocate",890,"LassoProjectile",false,false,43924136]"#,
            r#"[573557,6,2453,7,"launch","projectile_enemy_duspfr",882,"-",143,890,"LassoProjectile",0]"#,
        ];
        assert_eq!(
            projected(3014, &bounce).unwrap(),
            "F 3014\n7 allocate 615\n7 launch 615 581 projectile_chr_pudd_s2\n"
        );
        assert_eq!(
            projected(2453, &lasso).unwrap(),
            "F 2453\n7 allocate 890\n7 launch 890 882 projectile_enemy_duspfr\n"
        );
        // NetCatcherProjectile.OnTick 29DFC30 does not call the hooked one.
        let class = [lasso[0], lasso[1]].map(|row| row.replace("Lasso", "NetCatcher"));
        refused(
            &[&class[0], &class[1]],
            "launch: class NetCatcherProjectile",
        );
        refused(&[&class[0]], "allocate: class NetCatcherProjectile");
        // CreateProjectile (26DF3B8) takes a mount or an entity, whose row has its UID.
        let target = "seq 573557 launch: expected a mount-targeted projectile";
        let graphic = "seq 573557 launch: expected a projectile without graphic UID";
        let changes = [
            (1..2, "\"-\"", "862", target),
            (1..2, "\"-\"", "\"862\"", target),
            (1..2, "\"-\"", "null", target),
            (1..2, "\",0]", "\",891]", graphic),
        ];
        assert_eq!(unrefused(&lasso, &changes), [""; 0]);
        let expected = "expected the allocation of this projectile";
        refused(&lasso[1..], expected);
        for (of, to) in [
            ("890", "891"),
            ("Lasso", "Bounce"),
            ("2453,7", "2453,3"),
            ("573554", "573558"),
        ] {
            refused(&[&lasso[0].replace(of, to), lasso[1]], expected);
        }
    }

    #[test]
    fn a_projectile_is_launched_once() {
        let allocate =
            r#"[378324,4,3014,7,"allocate",615,"BounceProjectile",false,false,43924136]"#;
        let launch = r#"[378327,4,3014,7,"launch","projectile_chr_pudd_s2",581,"-",142,615,"BounceProjectile",0]"#;
        refused(
            &[allocate, launch, &launch.replace("378327", "378328")],
            "seq 378328 launch: expected one launch of this projectile",
        );
    }

    /// StopMe 29E22F4 recycles within the OnTick in which the time is over, reached or not.
    #[test]
    fn a_projectile_that_stops_early_ends_its_flight_when_it_is_recycled() {
        let stop = r#"[500,0,40,3,"projStop",301]"#;
        let recycle = r#"[501,0,40,3,"projRecycle",301]"#;
        let fly = r#"[502,0,40,3,"fly",301,[0,0],1,0,"4294967296"]"#;
        let text = "F 40\n3 proj_stop 301\n3 proj_recycle 301\n3 fly_end 301 4294967296\n";
        assert_eq!(projected(40, &[stop, recycle, fly]).unwrap(), text);
        let expected = "expected live or stopped and reached projectile";
        refused(&[fly], expected);
        refused(&[stop, fly], expected);
        refused(&[recycle, fly], expected);
        for (of, to) in [
            ("301", "302"),
            ("40,3", "39,3"),
            ("40,3", "40,7"),
            ("501", "503"),
        ] {
            refused(&[stop, &recycle.replace(of, to), fly], expected);
        }
        refused(&[&stop.replace("500", "503"), recycle, fly], expected);
        refused(&[stop, recycle, &fly.replace("1,0,", "2,0,")], expected);
        // One that reaches its target needs no more than before.
        let reached = fly.replace("1,0,", "1,1,");
        assert_eq!(
            projected(40, &[&reached]).unwrap(),
            "F 40\n3 fly_end 301 4294967296\n"
        );
        // One recycling ends one flight.
        let again = fly.replace("[502", "[503");
        refused(
            &[stop, recycle, fly, &again],
            &format!("seq 503 fly: {expected}"),
        );
    }

    /// BObject.OnRecycle takes the UID away (273C2A8), so it stops and goes only once.
    #[test]
    fn a_stop_ends_one_flight() {
        let rows = [
            r#"[500,0,40,3,"projStop",301]"#,
            r#"[501,0,40,3,"projRecycle",301]"#,
            r#"[502,0,40,3,"fly",301,[0,0],1,0,"4294967296"]"#,
            r#"[503,0,40,3,"projRecycle",301]"#,
            r#"[504,0,40,3,"fly",301,[0,0],1,0,"4294967296"]"#,
        ];
        let first = "seq 502 fly: expected live or stopped and reached projectile";
        let second = "seq 504 fly: expected live or stopped and reached projectile";
        let stopped = rows[0].replace("[500", "[503");
        let recycled = rows[3].replace("[503", "[504");
        let ended = rows[4].replace("[504", "[505");
        let fly = rows[2].replace("[502", "[501").replace("],1,0,", "],0,0,");
        let recycle = rows[1].replace("[501", "[502");
        let end = rows[4].replace("[504", "[503");
        let wrong = [
            unrefused(&rows, &[(0..0, "", "", second)]),
            unrefused(
                &[rows[0], rows[1], rows[2], &stopped, &recycled, &ended],
                &[(0..0, "", "", "seq 505 fly: expected live or stopped")],
            ),
            unrefused(
                &[rows[0], &fly, &recycle, &end],
                &[(0..0, "", "", "seq 503 fly: expected live or stopped")],
            ),
            unrefused(
                &[
                    rows[0],
                    rows[1],
                    &rows[1].replace("[501", "[5015"),
                    &rows[2].replace("[502", "[5020"),
                ],
                &[(0..0, "", "", &first.replace("502", "5020"))],
            ),
        ];
        assert_eq!(wrong.concat(), [""; 0]);
    }

    #[test]
    fn a_skill_cast_pays_once_and_its_buff_is_its_own() {
        // SP given to the unit after its payment, in the shape of 56-b battle 2 #470938.
        let more = r#"[46352,0,965,5,"sp52",14,"0x100000000"]"#;
        let gift = r#"[46353,0,965,5,"damage",14,"4456028568352","0",14,"4294967296",1,1,0,0,"4294967296","4294967296",1,"4294967296",0,"4456028568352","0"]"#;
        let mut rows = SKILL[..4].to_vec();
        rows.extend([more, gift]);
        rows.extend(&SKILL[4..]);
        refused(&rows, "seq 46353 damage: target type 1");
        // A gift instead of the payment, and a second payment.
        let first = SKILL[0].replace("0x2800000000", "0x0");
        let gift = gift.replace("46353", "46351");
        let before = more.replace("46352", "46350");
        let instead = [&first, SKILL[1], &before, &gift, SKILL[4]];
        refused(&instead, "seq 46351 damage: target type 1");
        let again = SKILL[3].replace("46351", "46354");
        let back = [
            r#"[46352,0,965,5,"sp52",14,"0x2800000000"]"#,
            r#"[46353,0,965,5,"sp52",14,"0x0"]"#,
            &again,
        ];
        let mut rows = SKILL[..4].to_vec();
        rows.extend(back);
        rows.extend(&SKILL[4..]);
        refused(&rows, "seq 46354 damage: target type 1");

        // The buff of another unit or for another one, one that came before the payment, one that
        // lasts otherwise than the ability counts, and two that could be it.
        let end = "seq 46454 castEnd: ability 18 of uid 14 ends without the add54 row of its buff";
        for (of, to) in [
            (
                "spot_s_1\",\"64424509440\",\"64424509440\",1,14]",
                "aura\",\"64424509440\",\"64424509440\",1,19]",
            ),
            ("\"add54\",1,14,", "\"add54\",1,19,"),
            ("[46370,0,965,7", "[46346,0,965,5"),
            ("[46370,0,965,7", "[46400,0,966,3"),
            ("64424509440", "4294967296"),
        ] {
            let other = SKILL[4].replace(of, to);
            assert_ne!(other, SKILL[4]);
            let mut rows = SKILL;
            rows[4] = &other;
            refused(&rows, end);
        }
        let twin = SKILL[4]
            .replace("46370", "46371")
            .replace("add54\",1", "add54\",2");
        let mut rows = SKILL[..5].to_vec();
        rows.push(&twin);
        rows.extend(&SKILL[5..]);
        refused(
            &rows,
            "seq 46371 add54: second buff of uid 14 for the skill cast at seq 46345",
        );
        // One that never ends.
        refused(
            &SKILL[..5],
            "seq 46345 castSlot: the cast of a skill does not end",
        );
    }

    #[test]
    fn an_effect_belongs_to_the_ability_that_casts() {
        // 60-p53 battle 1: #234556 casts ability 76; 74 is the group that holds it.
        let cast = r#"[234556,1,868,7,"cast",76,"MeleeAttack",88,84,0,1,868,"5153960960"]"#;
        let effect = r#"[235000,1,880,7,"effect",76,88,84]"#;
        let end = r#"[237000,1,904,7,"castEnd",76,88,0,0,"5120",1,"5153960960"]"#;
        let text = projected(1000, &[cast, effect, end]).unwrap();
        assert!(text.contains("7 effect 88 84\n"), "{text}");
        let foreign = effect.replace("76,88", "74,88");
        let expected = "effect: ability 74 of uid 88 takes effect without a cast";
        refused(&[cast, &foreign, end], &format!("seq 235000 {expected}"));
        // After its end, and after its mode has gone (70-p54 battle 0, F1414).
        let late = effect.replace("235000", "237001").replace("880", "904");
        refused(&[cast, effect, end, &late], "seq 237001 effect: ability 76");
        let heal = r#"[80064,0,1396,3,"cast",20,"RangedHeal",14,19,1,1,1396,"10737418240"]"#;
        let detach = r#"[81444,0,1414,3,"abilityIn","DoDetach",14,20,6,0,1,"3985730924"]"#;
        let orphan = r#"[81500,0,1414,7,"effect",20,14,19]"#;
        refused(
            &[heal, detach, orphan],
            "seq 81500 effect: ability 20 of uid 14",
        );
    }

    /// 80-p55 battle 2: UID 607 ends a cast whose ability its own end has detached meanwhile.
    #[test]
    fn a_detach_within_the_end_of_a_cast_does_not_drop_it() {
        let cast = r#"[234556,1,868,7,"cast",76,"MeleeAttack",88,84,0,1,868,"5153960960"]"#;
        let detach = r#"[236999,1,904,7,"abilityIn","DoDetach",88,76,14,0,0,"5120"]"#;
        let end = r#"[237000,1,904,7,"castEnd",76,88,0,0,"5120",1,"5153960960"]"#;
        assert!(projected(1000, &[cast, detach, end]).is_ok());
    }

    /// 94-p56c battle 3: the end of Meteor's attack starts the replaced one, whose target dies before
    /// the spell. She gets the SP back, and the end of that cast pays for the next.
    const LOST_TARGET: [&str; 17] = [
        r#"[2099939,3,5372,7,"cast",59,"RangedAttack",166,356,0,1,5372,"4294967296"]"#,
        r#"[2103488,3,5389,7,"sp52",166,"0x400000000"]"#,
        r#"[2106368,3,5402,7,"sp52",166,"0x0"]"#,
        r#"[2106370,3,5402,7,"damage",166,"3401614098432","0",166,"17179869184",1,2,0,0,"17179869184","17179869184",1,"-17179869184",0,"3401614098432","0"]"#,
        r#"[2106374,3,5402,7,"replace55",166,57,"RangedAttack","0","4294967296","0","6442450944"]"#,
        r#"[2106377,3,5402,7,"castSlot",166,0,57,16,[],"RangedAttack"]"#,
        r#"[2106386,3,5402,7,"cast",57,"RangedAttack",166,356,0,1,5402,"4294967296"]"#,
        r#"[2106387,3,5402,7,"castEnd",59,166,0,0,"4096",1,"0"]"#,
        r#"[2110572,3,5419,7,"sp52",166,"0x400000000"]"#,
        r#"[2110574,3,5419,7,"damage",166,"3401614098432","0",166,"17179869184",1,1,0,0,"17179869184","17179869184",1,"17179869184",0,"3401614098432","0"]"#,
        r#"[2110578,3,5419,7,"abilityIn","DoDetach",166,57,16,0,0,"0"]"#,
        r#"[2110590,3,5419,7,"sp52",166,"0x0"]"#,
        r#"[2110592,3,5419,7,"damage",166,"3401614098432","0",166,"17179869184",1,2,0,0,"17179869184","17179869184",1,"-17179869184",0,"3401614098432","0"]"#,
        r#"[2110596,3,5419,7,"replace55",166,57,"RangedAttack","0","4294967296","0","6442450944"]"#,
        r#"[2110599,3,5419,7,"castSlot",166,0,57,16,[],"RangedAttack"]"#,
        r#"[2110608,3,5419,7,"cast",57,"RangedAttack",166,386,0,1,5419,"4294967296"]"#,
        r#"[2110609,3,5419,7,"castEnd",57,166,3,0,"1861154816",1,"4294967296"]"#,
    ];

    #[test]
    fn a_replacement_losing_its_target_after_a_shot_gets_no_refund() {
        let shot = r#"[2107000,3,5410,7,"effect",57,166,356]"#;
        let end = r#"[2110609,3,5419,7,"castEnd",57,166,3,0,"1861154816",1,"0"]"#;
        let rows = [&LOST_TARGET[..8], &[shot, LOST_TARGET[10], end]].concat();
        assert!(projected(5419, &rows).is_ok());
        let refunded = [&LOST_TARGET[..8], &[shot], &LOST_TARGET[8..]].concat();
        refused(&refunded, "expected a refund");
    }

    #[test]
    fn a_replaced_attack_starts_within_the_end_of_another_and_gives_its_sp_back() {
        let text = projected(5419, &LOST_TARGET).unwrap();
        let from = text.find("F 5402").unwrap();
        assert_eq!(
            text[from..],
            *"F 5402\n\
              7 skill 166 17179869184\n\
              7 cast 166 356 4294967296\n\
              7 cast_end 166 0 4096 0\n\
              F 5419\n\
              7 skill 166 17179869184\n\
              7 cast 166 386 4294967296\n\
              7 cast_end 166 3 1861154816 4294967296\n"
        );
        // Without the end that explains the second cast, and with a later one.
        let beside = "seq 2106386 cast: ability 57 of uid 166 casts beside 59";
        let mut rows = LOST_TARGET.to_vec();
        rows.remove(7);
        refused(&rows, beside);
        let late = LOST_TARGET[7].replace("5402,7", "5403,3");
        rows.insert(7, &late);
        refused(&rows, beside);
        // Another amount, a cast that has kept its target, and one that gives nothing back.
        let sp = LOST_TARGET[8].replace("0x4", "0x1");
        let other = LOST_TARGET[9].replace("17179869184", "4294967296");
        let mut rows = LOST_TARGET;
        (rows[8], rows[9]) = (&sp, &other);
        refused(&rows, "seq 2110574 damage: target type 1");
        let hit = LOST_TARGET[16].replace("166,3,", "166,0,");
        let mut rows = LOST_TARGET;
        rows[16] = &hit;
        refused(&rows, "seq 2110574 damage: expected a refund");
        let rows = [&LOST_TARGET[..8], &[LOST_TARGET[10], LOST_TARGET[16]]].concat();
        refused(&rows, "seq 2110609 castEnd: expected a refund");
    }

    /// 94-p56c battle 3: the first call is that of a heal, the second that of the lower maximum.
    #[test]
    fn a_lower_maximum_that_cuts_the_hp_is_a_recovery() {
        let rows = [
            r#"[1597959,3,1480,7,"hpIn56",161,"4294967296","18032849733760",0,0,0,41690968]"#,
            r#"[1597962,3,1480,7,"hpOut56",161,"18028554766464"]"#,
            r#"[1597965,3,1480,7,"hpIn56",161,"18028554766464","7211422014044",0,0,0,41696124]"#,
            r#"[1597968,3,1480,7,"hpOut56",161,"7211422014044"]"#,
        ];
        let expected = "F 1480\n7 recover 161 18028554766464 7211422014044\n";
        assert_eq!(projected(1480, &rows).unwrap(), expected);
        let same = rows[3].replace("7211422014044", "18028554766464");
        let same = [rows[0], rows[1], rows[2], &same];
        assert_eq!(projected(1480, &same).unwrap(), "F 1480\n");
    }

    /// 80-p55 battle 2: Steward's attack of F1503 is replaced. The attack goes back, so the ability is
    /// detached, before its cast is told to have ended.
    const REPLACED: [&str; 9] = [
        r#"[898936,2,1470,7,"sp52",607,"0x500000000"]"#,
        r#"[902326,2,1503,3,"sp52",607,"0x0"]"#,
        r#"[902328,2,1503,3,"damage",607,"2542620639232","0",607,"21474836480",1,2,0,0,"21474836480","21474836480",1,"-21474836480",0,"2542620639232","0"]"#,
        r#"[902332,2,1503,3,"replace55",607,65,"RangedAttack","0","6871947776","6656","6442450944"]"#,
        r#"[902334,2,1503,3,"castSlot",607,0,65,11,[],"RangedAttack"]"#,
        r#"[902342,2,1503,3,"cast",65,"RangedAttack",607,614,0,1,1503,"6871947776"]"#,
        r#"[904178,2,1519,7,"effect",65,607,614]"#,
        r#"[905296,2,1529,7,"abilityIn","DoDetach",607,65,11,0,0,"3149646336"]"#,
        r#"[905299,2,1529,7,"castEnd",65,607,0,0,"3149646336",1,"0"]"#,
    ];

    #[test]
    fn a_replaced_attack_is_its_payment_and_the_cast_of_the_registered_ability() {
        assert_eq!(
            projected(1529, &REPLACED).unwrap(),
            "F 1503\n\
             3 skill 607 21474836480\n\
             3 cast 607 614 6871947776\n\
             F 1519\n\
             7 effect 607 614\n\
             F 1529\n\
             7 cast_end 607 0 3149646336 0\n"
        );
        // A registration that the end of the battle or of the unit overtakes has been paid all the same.
        assert!(projected(1600, &REPLACED[..4]).is_ok());

        let unpaid = "seq 902332 replace55: ability 65 replaces the attack of uid 607";
        for (at, of, to, expected) in [
            // The payment of nothing, or of another unit, frame or phase, and one that does not add up.
            (
                3,
                "\"replace55\",607",
                "\"stop55\",607",
                "seq 902328 damage: target type 1",
            ),
            (
                3,
                "replace55\",607",
                "replace55\",667",
                "seq 902332 replace55: ability 65",
            ),
            (3, "1503,3", "1503,7", unpaid),
            (
                3,
                "\"0\",\"6871947776\"",
                "\"4294967296\",\"6871947776\"",
                unpaid,
            ),
            (2, "\"damage\"", "\"stop55\"", unpaid),
            (0, "0x5", "0x4", "seq 902328 damage: target type 1"),
            // Its own attack instead of the registered one.
            (
                5,
                "\"cast\",65",
                "\"cast\",66",
                "seq 902342 cast: ability 66 of uid 607 casts",
            ),
        ] {
            let other = REPLACED[at].replace(of, to);
            assert_ne!(other, REPLACED[at]);
            let mut rows = REPLACED;
            rows[at] = &other;
            refused(&rows, expected);
        }

        // Once more without a payment.
        let again = REPLACED[5].replace("902342", "907636");
        let rows = [&REPLACED[..], &[&*again]].concat();
        refused(&rows, "seq 907636 cast: ability 65 of uid 607 casts");
        // A payment while the attack is replaced, and SP that come back though it ends as usual.
        let sp = r#"[902343,2,1503,3,"sp52",607,"0x500000000"]"#;
        let zero = r#"[902344,2,1503,3,"sp52",607,"0x0"]"#;
        let pay = REPLACED[2].replace("902328", "902345");
        let rows = [&REPLACED[..6], &[sp, zero, &*pay], &REPLACED[6..]].concat();
        refused(&rows, "seq 902345 damage: target type 1");
        let back = pay.replace("\"-21474836480\"", "\"21474836480\"");
        let rows = [&REPLACED[..6], &[sp, &*back], &REPLACED[6..]].concat();
        refused(&rows, "seq 902345 damage: expected a refund");
    }

    #[test]
    fn final_instant_grant_sets_the_next_battles_counter() {
        let raw = br#"[1,0,1,7,"add54",21]
[2,0,2,7,"mark54",22]
[3,0,2,7,"mark54",21]
[4,1,0,"pre","StartGame"]"#;
        let rows = read_run(&raw[..], 1, &["next"]).unwrap();
        assert_eq!(rows[0].as_ref().ok().unwrap().buffs, 22);
    }

    /// 80-p55 battle 2 begins after 20 buffs of the battles before.
    #[test]
    fn buffs_are_numbered_within_their_battle() {
        let add = r#"[942403,2,1870,7,"add54",21,595,738912224,"multi_def","multi_def","150323855360","150323855360",1,595]"#;
        let mark = r#"[1036810,2,2921,3,"mark54",21,"0"]"#;
        let records = |add: &str| {
            let parsed = |row| vec![Row(serde_json::from_str(row).unwrap())];
            let battle = Battle {
                stage: "test".into(),
                rows: HashMap::from([("add54", parsed(add)), ("mark54", parsed(mark))]),
                spawn_returns: vec![],
                ticks: 0,
                buffs: 20,
                result: None,
            };
            buff_records(&battle, |_| true)
        };
        let events: Vec<_> = records(add)
            .unwrap()
            .into_iter()
            .map(|(_, r)| r.event)
            .collect();
        assert!(matches!(
            events[..],
            [
                Event::BuffOn { buff: 1, .. },
                Event::BuffOff { buff: 1, .. }
            ]
        ));
        let missed = records(&add.replace("add54\",21", "add54\",22"));
        let error = missed.err().unwrap().to_string();
        assert!(
            error.contains("seq 942403 add54: buff 22, expected 21"),
            "{error}"
        );
    }

    /// 92-p56a battle 0, F1428: buff 2 pushes, and 3 stuns.
    #[test]
    fn a_buff_that_pushes_takes_a_number_and_leaves_no_record() {
        let push = r#"[125369,0,1428,7,"node56","Knockback",9,8,1,12,[0,0,"0","0",0,0],[]]"#;
        let ends = r#"[125381,0,1428,7,"mark54",1,"0"]"#;
        let stun =
            r#"[125386,0,1428,7,"add54",2,8,9,"stun","stun","10737418240","10737418240",1,9]"#;
        assert_eq!(
            projected(1428, &[push, ends, stun]).unwrap(),
            "F 1428\n7 buff_on 8 2 9 stun\n"
        );
        refused(&[stun], "seq 125386 add54: buff 2, expected 1");
        refused(&[ends, stun], "seq 125381 mark54: buff 1 without add54");
    }

    /// 93-p56b battle 3, F1231: the start of 145 brings 146, whose row comes first. 146 has no end and
    /// is not the buff of the skill.
    #[test]
    fn a_buff_that_brings_others_comes_after_them() {
        let own = r#"[1288715,3,1231,7,"add54",2,467,467,"moeshd_s_1","moeshd_s_1","85899345920","85899345920",1,467]"#;
        let talent = r#"[1288711,3,1231,7,"add54",3,467,467,"moeshd_t_1[self]","moeshd_t_1[self]","-4294967296","-4294967296",1,467]"#;
        let first = talent
            .replace("1288711", "1249873")
            .replace("54\",3", "54\",1");
        let first = first.replace("1231,7", "330,5");
        assert_eq!(
            projected(1231, &[&first, talent, own]).unwrap(),
            "F 330\n5 buff_on 467 1 467 moeshd_t_1[self]\n\
             F 1231\n\
             7 buff_on 467 3 467 moeshd_t_1[self]\n\
             7 buff_on 467 2 467 moeshd_s_1\n"
        );
        let expected = "seq 1288711 add54: buff 3, expected 2";
        refused(&[&first, talent], expected);
        refused(
            &[&first, talent, &own.replace("1231,7", "1232,7")],
            expected,
        );
        let again = "seq 1288716 add54: buff 2, expected 4";
        refused(
            &[&first, talent, own, &own.replace("1288715", "1288716")],
            again,
        );
    }
}
