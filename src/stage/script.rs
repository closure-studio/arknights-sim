//! LevelScriptDataMap and the typed edges in a serialized LevelScriptData.
use crate::read::{
    Field, Fields, Log, Object, Result,
    Rule::{Data, Levels},
    every,
};
use crate::stage::{GridPosition, map::MotionMode};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

#[test]
fn opening_shipped_script_resolves_edges() {
    let root = Path::new("data");
    let graphs = Log::load(|log| {
        Index::read(log, root)?.gather(
            log,
            root,
            Sources {
                level: "activities/act44side/level_act44side_sp01",
                characters: vec![],
                enemies: vec![],
                mode: "DEFAULT",
                extra: &[],
            },
        )
    })
    .unwrap();
    assert_eq!(graphs.len(), 1);
    assert!(!graphs[0].headers.is_empty());
    assert!(!graphs[0].actions.is_empty());
}
#[derive(Default)]
pub(super) struct Index {
    characters: BTreeMap<String, Vec<String>>,
    enemies: BTreeMap<String, Vec<String>>,
    levels: BTreeMap<String, Vec<String>>,
    modes: BTreeMap<String, Vec<String>>,
    misc: Vec<String>,
}
impl Index {
    pub fn read(log: &Log, root: &Path) -> Result<Self> {
        let file = root.join("battle/level_script_table.json");
        let value = log.json(&file)?;
        let mut table = Field::root(log, &file, &value).object()?;
        let mut dict = |name| -> Result<BTreeMap<_, _>> {
            let f = table.get(name)?;
            let rows = every(f.members()?.map(|(key, list)| {
                Ok((
                    key.to_owned(),
                    every(list.items()?.map(|x| x.string().map(str::to_owned)))?,
                ))
            }))?;
            Ok(rows.into_iter().collect())
        };
        let chars = dict("levelScriptDataCharacterDict");
        let enemies = dict("levelScriptDataEnemyDict");
        let levels = dict("levelScriptDataLevelDict");
        let modes = dict("levelScriptDataGameModeDict");
        let misc = table.words("levelScriptDataMiscList");
        table.close();
        Ok(Self {
            characters: chars?,
            enemies: enemies?,
            levels: levels?,
            modes: modes?,
            misc: misc?,
        })
    }
    // 2E0908C: gather in source order. The setup of a *new* runtime registers all of them again.
    pub fn gather(&self, log: &Log, root: &Path, keys: Sources<'_>) -> Result<Vec<Arc<Graph>>> {
        let mut list = Vec::new();
        for (table, ids) in [
            (&self.characters, keys.characters),
            (&self.enemies, keys.enemies),
            (&self.levels, vec![keys.level.rsplit('/').next().unwrap()]),
            (&self.modes, vec![keys.mode]),
        ] {
            for id in ids {
                if let Some(names) = table.get(id) {
                    list.extend(names.iter().map(String::as_str));
                }
            }
        }
        list.extend(
            keys.extra
                .iter()
                .filter(|k| self.misc.contains(k))
                .map(String::as_str),
        );
        let mut seen = BTreeSet::new();
        every(list.into_iter().filter(|k| seen.insert(*k)).map(|key| {
            let dir = root.join("levelscripts/formal");
            if key.is_empty() || key.contains(['/', '\\', '\0']) {
                return Err(log.refuse(
                    &root.join("battle/level_script_table.json"),
                    key,
                    Data("require one script key"),
                ));
            }
            let path = dir.join(format!("{key}.json"));
            let json = log.json(&path)?;
            Graph::read(Field::root(log, &path, &json), key).map(Arc::new)
        }))
    }
}
pub(super) struct Sources<'a> {
    pub characters: Vec<&'a str>,
    pub enemies: Vec<&'a str>,
    pub level: &'a str,
    pub mode: &'a str,
    pub extra: &'a [String],
}
#[derive(Clone, Debug)]
pub(crate) enum Value {
    Int(i32),
    Float(f32),
    Strings(Vec<String>),
    Ints(Vec<i32>),
}
#[derive(Clone)]
pub(crate) enum Param {
    Const(f32),
    Path(String),
    Getter(i32),
}
#[derive(Clone)]
pub(crate) enum Get {
    Temp(String),
    Event(String),
    Enemy(String),
    Blocks(String),
    Index(String, i32),
    Item(String, i32),
}
#[derive(Clone)]
pub(crate) enum Op {
    Add(Param, Param),
    Mul(Param, Param),
    IntMul(Param, Param),
    Clamp(Param, Param, Param),
    Float(Param),
    Store(String, Param),
    Wait(Param),
    Branch(Param, i32, i32),
    Split(i32, i32),
    Win,
    Hide(String),
    Withdraw(String),
    Spawn(String, GridPosition, GridPosition, MotionMode),
}
pub(crate) struct Action {
    pub op: Op,
    pub next: i32,
    pub output: Option<String>,
}
pub(crate) struct Header {
    pub event: String,
    pub next: i32,
    pub ptr: Option<String>,
    pub number: Option<String>,
    pub enemy: bool,
    pub sender: Option<String>,
}
pub(crate) struct Graph {
    pub headers: Vec<Header>,
    pub actions: BTreeMap<i32, Action>,
    pub getters: BTreeMap<i32, Get>,
    pub values: BTreeMap<String, Value>,
}
fn class<'a>(o: &mut Object<'a>) -> Result<&'a str> {
    let t = o.get("$type")?;
    let name = t.string()?.split(',').next().unwrap();
    name.strip_prefix("Torappu.Battle.LevelScript.LevelScriptNodes+")
        .ok_or_else(|| t.unregistered(name))
}
fn int(o: &mut Object<'_>, k: &str, absent: i32) -> Result<i32> {
    o.optional(k)
        .map(|v| v.int())
        .transpose()
        .map(|n| n.unwrap_or(absent))
}
fn sub<'a, T>(
    o: &mut Object<'a>,
    key: &str,
    f: impl FnOnce(&mut Object<'a>) -> Result<T>,
) -> Result<T> {
    let mut child = o.get(key)?.object()?;
    let result = f(&mut child);
    child.close();
    result
}
fn word(o: &mut Object<'_>, k: &str) -> Result<String> {
    sub(o, k, |s| s.string("constValue").map(str::to_owned))
}
fn path(o: &mut Object<'_>, k: &str) -> Result<String> {
    sub(o, k, |s| {
        s.optional("paramSource").map(|v| v.int()).transpose()?;
        s.string("path").map(str::to_owned)
    })
}
fn param(o: &mut Object<'_>, k: &str) -> Result<Param> {
    sub(o, k, |s| match int(s, "paramSource", 0)? {
        0 => Ok(Param::Const(
            s.optional("constValue")
                .map(|x| {
                    if x.value.is_boolean() {
                        x.bool().map(|v| i32::from(v) as f32)
                    } else {
                        x.float()
                    }
                })
                .transpose()?
                .unwrap_or(0.),
        )),
        1 => {
            if let Some(v) = s.optional("path") {
                v.string()?;
            }
            Ok(Param::Getter(int(s, "idRef", 0)?))
        }
        100 => Ok(Param::Path(s.string("path")?.into())),
        _ => Err(s.reject(
            "paramSource",
            Levels("require a registered script parameter source"),
        )),
    })
}
fn getter_id(o: &mut Object<'_>, key: &str) -> Result<i32> {
    if let Param::Getter(id) = param(o, key)? {
        Ok(id)
    } else {
        Err(o.reject(key, Levels("require a getter edge")))
    }
}
fn grid(o: &mut Object<'_>, k: &str) -> Result<GridPosition> {
    sub(o, k, |p| {
        sub(p, "constValue", |v| {
            Ok(GridPosition::from_vector_position(
                v.float("x")?,
                v.float("y")?,
            ))
        })
    })
}
type Reader<T> = fn(&mut Object<'_>) -> Result<T>;
fn custom(o: &mut Object<'_>, enemy: bool, integer: bool) -> Result<Header> {
    Ok(Header {
        event: word(o, if enemy { "eventKey" } else { "_eventKey" })?,
        next: int(o, "nextId", 0)?,
        ptr: Some(path(o, if enemy { "enemyPtr" } else { "_characterPtr" })?),
        number: integer.then(|| path(o, "integer")).transpose()?,
        enemy,
        sender: None,
    })
}
const HEADERS: &[(&str, Reader<Header>)] = &[
    ("OnCustomLevelEventEnemyPtrWithInteger", |o| {
        custom(o, true, true)
    }),
    ("OnCustomLevelEventEnemyPtr", |o| custom(o, true, false)),
    ("OnCustomLevelEventCharacterPtr", |o| {
        custom(o, false, false)
    }),
    ("OnEnemyDie", |o| {
        Ok(Header {
            event: "ON_ANY_ENEMY_DIE".into(),
            next: int(o, "nextId", 0)?,
            ptr: None,
            number: None,
            enemy: true,
            sender: Some(word(o, "_enemy")?),
        })
    }),
];
const GETTERS: &[(&str, Reader<Get>)] = &[
    ("GetEnemyId", |o| Ok(Get::Enemy(path(o, "enemyPtr")?))),
    ("GetCharacterBlockCnt", |o| {
        Ok(Get::Blocks(path(o, "_characterPtr")?))
    }),
    ("GetEventParamInt", |o| Ok(Get::Event(word(o, "key")?))),
    ("GetTempValueInt", |o| Ok(Get::Temp(word(o, "key")?))),
    ("GetTempValueFloat", |o| Ok(Get::Temp(word(o, "key")?))),
    ("GetIndexFromStringListViaKey", |o| {
        Ok(Get::Index(
            o.string("_stringListName")?.into(),
            getter_id(o, "_key")?,
        ))
    }),
    ("GetIntegerFromListViaIndex", |o| {
        Ok(Get::Item(
            o.string("_integerListName")?.into(),
            getter_id(o, "_index")?,
        ))
    }),
];
const ACTIONS: &[(&str, Reader<Op>)] = &[
    ("GetResultAdditionFloatWithFloat", |o| {
        Ok(Op::Add(
            param(o, "_inputIntegerFirst")?,
            param(o, "_inputIntegerSecond")?,
        ))
    }),
    ("GetResultMultiplyFloatWithFloat", |o| {
        Ok(Op::Mul(
            param(o, "_inputIntegerFirst")?,
            param(o, "_inputIntegerSecond")?,
        ))
    }),
    ("GetResultMultiplyIntWithInt", |o| {
        Ok(Op::IntMul(
            param(o, "_inputIntegerFirst")?,
            param(o, "_inputIntegerSecond")?,
        ))
    }),
    ("GetResultFloatLimitWithRange", |o| {
        Ok(Op::Clamp(
            param(o, "_inputFloat")?,
            param(o, "_inputFloatLimitMin")?,
            param(o, "_inputFloatLimitMax")?,
        ))
    }),
    ("TransformIntToFloat", |o| {
        Ok(Op::Float(param(o, "_inputInteger")?))
    }),
    ("ModifyTempValueFloat", |o| {
        Ok(Op::Store(
            o.string("_targetKey")?.into(),
            param(o, "_modifyValue")?,
        ))
    }),
    ("WaitForSeconds", |o| Ok(Op::Wait(param(o, "_seconds")?))),
    ("IfElse", |o| {
        Ok(Op::Branch(
            param(o, "_condition")?,
            int(o, "_onTrueID", 0)?,
            int(o, "_onFalseID", 0)?,
        ))
    }),
    ("Split2Action", |o| {
        Ok(Op::Split(int(o, "_first", 0)?, int(o, "_second", 0)?))
    }),
    ("WinGame", |_| Ok(Op::Win)),
    ("WithDrawCharacter", |o| {
        Ok(Op::Withdraw(word(o, "_character")?))
    }),
    ("HideCard", |o| Ok(Op::Hide(word(o, "_cardId")?))),
    ("SummonEnemyWithRuntimeRoute", |o| {
        Ok(Op::Spawn(
            word(o, "_enemyKey")?,
            grid(o, "_startTile")?,
            grid(o, "_endTile")?,
            sub(o, "_motionMode", |m| match int(m, "constValue", 0)? {
                0 => Ok(MotionMode::Walk),
                1 => Ok(MotionMode::Fly),
                _ => Err(m.reject("constValue", Data("require WALK or FLY"))),
            })?,
        ))
    }),
];
fn read_node<T>(o: &mut Object<'_>, table: &[(&str, Reader<T>)]) -> Result<T> {
    let name = class(o)?;
    crate::parts::find(table, name).ok_or_else(|| o.field.unregistered(name))?(o)
}
impl Graph {
    pub(crate) fn read<'a>(f: Field<'a>, key: &str) -> Result<Self> {
        let mut root = f.object()?;
        let name = root.get("key")?;
        name.require(
            name.string()? == key,
            Data("require script key to match file"),
        )?;
        let mut ids = BTreeSet::new();
        let mut nodes = |f: Field<'a>| {
            let mut o = f.object()?;
            let id = int(&mut o, "_ID", 0)?;
            if id < 0 || !ids.insert(id) {
                return Err(o.reject("_ID", Data("require a unique nonnegative node id")));
            }
            Ok((id, o))
        };
        let headers = every(root.get("headerList")?.items()?.map(|f| {
            let (_, mut o) = nodes(f)?;
            let h = read_node(&mut o, HEADERS)?;
            if let Some(v) = o.optional("_validate") {
                v.require(
                    v.dict()?.is_empty(),
                    Levels("require a registered level script validator"),
                )?;
            }
            o.close();
            Ok(h)
        }))?;
        let mut getters = BTreeMap::new();
        for f in root.get("getterList")?.items()? {
            let (id, mut o) = nodes(f)?;
            getters.insert(id, read_node(&mut o, GETTERS)?);
            o.close();
        }
        let mut actions = BTreeMap::new();
        for f in root.get("actionList")?.items()? {
            let (id, mut o) = nodes(f)?;
            let op = read_node(&mut o, ACTIONS)?;
            let output = match op {
                Op::Float(_) | Op::Add(..) => Some(path(&mut o, "_outputFloat")?),
                Op::Mul(..) | Op::IntMul(..) => Some(path(&mut o, "_outputInteger")?),
                Op::Clamp(..) => Some(path(&mut o, "_outputLimitedFloat")?),
                _ => None,
            };
            actions.insert(
                id,
                Action {
                    op,
                    output,
                    next: int(&mut o, "nextId", 0)?,
                },
            );
            o.close();
        }
        let values = sub(&mut root, "tempValues", |o| {
            let mut vars = BTreeMap::new();
            for f in o.get("value")?.items()? {
                let mut row = f.object()?;
                let k = row.string("key")?;
                let v = sub(&mut row, "value", |v| {
                    let ty = v.string("type")?;
                    let list = v.get("valueArray")?;
                    if ty == "StringList" {
                        return Ok(Value::Strings(every(list.items()?.map(|x| {
                            let mut o = x.object()?;
                            let s = o.string("valueString")?.into();
                            o.close();
                            Ok(s)
                        }))?));
                    }
                    let numbers = every(list.items()?.map(|x| {
                        let mut o = x.object()?;
                        let n = o
                            .optional("valueBit64")
                            .map(|x| x.i64())
                            .transpose()?
                            .unwrap_or(0);
                        o.close();
                        Ok(n as i32)
                    }))?;
                    match (ty, numbers.as_slice()) {
                        ("IntList", _) => Ok(Value::Ints(numbers)),
                        ("Int", [n]) => Ok(Value::Int(*n)),
                        ("Float", [n]) if f32::from_bits(*n as u32).is_finite() => {
                            Ok(Value::Float(f32::from_bits(*n as u32)))
                        }
                        _ => Err(v.reject("valueArray", Data("require a typed script value"))),
                    }
                })?;
                if vars.insert(k.to_owned(), v).is_some() {
                    return Err(row.reject("key", Data("require a unique script variable")));
                }
                row.close();
            }
            Ok(vars)
        })?;
        for next in headers
            .iter()
            .map(|h| h.next)
            .chain(actions.values().map(|a| a.next))
        {
            if next != -1 && !actions.contains_key(&next) {
                return Err(root.reject("nextId", Data("require an action id or -1")));
            }
        }
        for g in getters.values() {
            // Enforce the types of getter edges here: a getter must never recurse through itself.
            let valid = match g {
                Get::Index(_, id) => matches!(getters.get(id), Some(Get::Enemy(_))),
                Get::Item(_, id) => matches!(getters.get(id), Some(Get::Index(..))),
                _ => true,
            };
            if !valid {
                return Err(root.reject(
                    "getterList",
                    Data("require an enemy id for a list lookup and an index for an integer list"),
                ));
            }
        }
        let edge = |n: &i32| *n == -1 || actions.contains_key(n);
        for a in actions.values() {
            let input = |p: &Param| !matches!(p,Param::Getter(id) if !getters.contains_key(id));
            let ok = match &a.op {
                Op::Branch(p, t, f) => input(p) && edge(t) && edge(f),
                Op::Split(x, y) => edge(x) && edge(y),
                Op::Add(x, y) | Op::Mul(x, y) | Op::IntMul(x, y) => input(x) && input(y),
                Op::Float(p) | Op::Wait(p) | Op::Store(_, p) => input(p),
                Op::Clamp(p, x, y) => input(p) && input(x) && input(y),
                _ => true,
            };
            if !ok {
                return Err(root.reject(
                    "actionList",
                    Data("require registered getter and action references"),
                ));
            }
        }
        // Split starts synchronously. A path back to a split would recurse before the VM can yield.
        for (&id, a) in &actions {
            if let Op::Split(x, y) = a.op {
                let mut queue = vec![x, y];
                let mut visited = BTreeSet::new();
                while let Some(pc) = queue.pop() {
                    if pc == id {
                        return Err(root
                            .reject("actionList", Data("require nonrecursive parallel actions")));
                    }
                    if !visited.insert(pc) {
                        continue;
                    }
                    if let Some(node) = actions.get(&pc) {
                        queue.push(node.next);
                        match node.op {
                            Op::Split(x, y) | Op::Branch(_, x, y) => queue.extend([x, y]),
                            _ => {}
                        }
                    }
                }
            }
        }
        root.close();
        Ok(Self {
            headers,
            actions,
            getters,
            values,
        })
    }
}
