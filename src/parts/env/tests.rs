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

pub(super) static DATA: LazyLock<GameData> =
    LazyLock::new(|| GameData::open(Path::new("data")).unwrap());

/// The prefabs, with the effects that these environments show and that effect_index.json does not know yet.
pub(super) static INPUTS: LazyLock<PrefabData> = LazyLock::new(|| {
    use crate::parts::effect::Index;
    let mut prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let file = Path::new("prefab_data/actions/effect_index.json");
    let mut index: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let effects = index["effects"].as_object_mut().unwrap();
    for key in [
        "trap_134_End_01",
        "mapeff_v042_vapour_hit_white_01",
        "mapeff_v042_vapour_hit_pink_01",
        "trap_sglink_start",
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
            let read = crate::parts::find(ENV_MANAGERS, &script.name)?;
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
#[test]
fn fever_ensure_creates_the_manager_once_without_a_buff_owner() {
    let key = "env_033_fever";
    let ensure = node("fever_ensure", "EnsureFeverSystem", &[]).unwrap();
    let (env, _) = managers(key, &[]).unwrap();
    let (mut b, id, _) = edited_neighbours(|r| {
        Arc::make_mut(&mut r.stage.effects)
            .on_demand
            .insert(key.into(), Arc::new(env));
    });
    let mut s = b.snapshot();
    assert!(b.env(key).is_none());
    assert!(b.run_actions(&ensure, None, BUFF, &mut s));
    let uid = b.env(key).unwrap().uid;
    assert_eq!(b.fever(key), Some((false, false)));
    assert!(b.change_fever(key, id, Some(Fp::from(450))));
    assert!(b.run_actions(&ensure, None, BUFF, &mut s));
    assert_eq!(b.env(key).unwrap().uid, uid);
    assert_eq!(b.fever(key), Some((true, false)));
    let wrong = node(
        "fever_ensure",
        "EnsureFeverSystem",
        &[("_feverKey", Value::from("env_007_act27side"))],
    )
    .unwrap();
    assert!(!b.run_actions(&wrong, None, BUFF, &mut s));
}

#[test]
fn amoris_adds_fever_by_owner_even_if_the_field_says_source() {
    let key = "env_033_fever";
    let (env, _) = managers(key, &[]).unwrap();
    let (base, id, _) = edited_neighbours(|r| {
        Arc::make_mut(&mut r.stage.effects)
            .on_demand
            .insert(key.into(), Arc::new(env));
    });
    for fields in [vec![], vec![("_sourceType", Value::from("BUFF_SOURCE"))]] {
        let add = node("amoris_t_2[fever]", "AddFeverBySourceIfNotFull", &fields).unwrap();
        let mut b = base.clone();
        let mut s = b.snapshot();
        assert!(!b.run_actions(&add, None, BUFF, &mut s));
        assert!(b.env(key).is_none());
        s.buff = Some(crate::engine::BuffId { target: id, uid: 0 });
        assert!(b.run_actions(&add, None, BUFF, &mut s));
        assert!(b.change_fever(key, id, Some(Fp::from(447))));
        assert_eq!(b.fever(key), Some((false, false)));
        let mut board = Blackboard::default();
        board.put("cnt", V::Number(3.));
        let board = b.boards.insert(board);
        assert!(b.run_actions(&add, Some(&board), BUFF, &mut s));
        assert_eq!(b.fever(key), Some((true, false)));
    }
}

pub(super) fn frames(b: &mut B, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
