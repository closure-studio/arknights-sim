//! Shipped environments in a battle of main_01-01, on the road of its row 3 and columns 4 and 5.
use super::*;
use crate::engine::{
    BlackboardValue as V,
    action::{ActionList, BUFF},
    edited_neighbours,
};
use crate::parts::NODES;
use crate::parts::buff::BuffTable;
use crate::parts::node::{Templates, User};
use crate::read::{LoadError, Log};
use crate::stage::{
    Run,
    prefab::shipped::{LEVEL_INPUTS, pick},
};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, sync::LazyLock};

static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());

/// The prefabs, with the effects that these environments show and that effect_index.json does not know yet.
static INPUTS: LazyLock<PrefabData> = LazyLock::new(|| {
    use crate::parts::effect::Index;
    let mut prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let file = Path::new("prefab_data/actions/effect_index.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let effects = index["effects"].as_object_mut().unwrap();
    for key in [
        "trap_134_End_01",
        "mapeff_v042_vapour_hit_white_01",
        "mapeff_v042_vapour_hit_pink_01",
    ] {
        effects.entry(key).or_insert(Value::Null);
    }
    let index = Log::load(|log| Index::read(Field::root(log, file, &index)));
    prefabs.action_effects = Some(Arc::new(index.unwrap()));
    prefabs
});

type Loaded = std::result::Result<(Env, Effects), LoadError>;
/// The managers of an environment without its executors.
pub(super) fn managers(key: &str, board: &[(&str, V)]) -> Loaded {
    // Some of them have several entries of a key.
    let bb = board
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()));
    let bb: Blackboard = bb.collect();
    let mut effects = Effects::default();
    let managers = Log::load(|log| {
        let kind = crate::stage::AssetKind::EnvSystem;
        let (file, scripts) = INPUTS.scripts(log, kind, key)?;
        let mut load = Load {
            data: &DATA,
            p: &INPUTS,
            effects: &mut effects,
            bb: &bb,
        };
        let own = scripts.iter().filter_map(|script| {
            // The gems are not registered yet.
            let gems = (script.name == "Act35SideBattleManager").then_some(gems::gems as _);
            let read = crate::parts::find(ENV_MANAGERS, &script.name).or(gems)?;
            Some((script, read))
        });
        every(own.map(|(script, read)| {
            let mut item = script.object(log, file)?;
            let manager = read(&mut item, &mut load)?;
            item.close();
            Ok(manager)
        }))
    })?;
    let env = Env {
        key: key.into(),
        side: BattleSide::Neutral,
        defaults: Blackboard::default(),
        input: bb,
        managers,
        executors: Vec::new(),
        release: None,
    };
    Ok((env, effects))
}
/// An operator on (3, 5) and one on the wall at (4, 5).
pub(super) fn neighbours(
    (env, effects): (Env, Effects),
    edit: impl FnOnce(&mut Run),
) -> (B, Id, Id) {
    edited_neighbours(|run| {
        run.templates.extend(effects.templates);
        Arc::make_mut(&mut run.stage.effects)
            .env
            .push(Arc::new(env));
        edit(run);
    })
}
/// The first `class` of a shipped template, with these fields.
pub(super) fn node(
    template: &str,
    class: &str,
    fields: &[(&str, Value)],
) -> std::result::Result<ActionList, LoadError> {
    static TABLE: LazyLock<Value> = LazyLock::new(|| {
        let file = std::fs::read("data/battle/buff_template_data.json").unwrap();
        serde_json::from_slice(&file).unwrap()
    });
    let mut own = pick(&TABLE[template], class).unwrap().clone();
    for (field, value) in fields {
        assert!(own.get(field).is_some(), "{field}");
        own[field] = value.clone();
    }
    let raw = BTreeMap::new();
    let (buffs, breaks) = (BuffTable::new(&DATA.root), BTreeMap::new());
    let tables = (&buffs, &breaks);
    let mut t = Templates::new(NODES, &raw, tables, (&DATA.root, &LEVEL_INPUTS));
    Log::load(|log| {
        let (file, own) = (Path::new("template"), Value::Array(vec![own]));
        let user = User {
            log,
            file,
            path: template,
        };
        t.ability_actions(Field::root(log, file, &own), &Blackboard::default(), user)
    })
}
/// Whether the actions of a buff on `id` succeed, and what they write.
pub(super) fn run(b: &mut B, id: Id, list: &ActionList, board: &[(&str, V)]) -> (bool, Blackboard) {
    let mut own = Blackboard::default();
    for (key, value) in board {
        own.put(key, value.clone());
    }
    let own = b.boards.insert(own);
    let mut s = b.snapshot();
    let buff = crate::engine::Buff {
        key: "test".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.add_buff(id, Some(id), buff).unwrap();
    s.source = Some(id);
    s.target = Some(id);
    s.tile = b.root_tile(id);
    let done = b.run_actions(list, Some(&own), BUFF, &mut s);
    (done, b.board(Some(&own)).clone())
}
pub(super) fn frames(b: &mut B, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
