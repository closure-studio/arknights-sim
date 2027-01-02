use super::{
    BattleController as B,
    ability_component_tests::{animated, install, owner, spec},
    ability_tests::load,
    side_tests::{DATA, start},
};
use crate::engine::{
    Arg, BattleEvent, Blackboard,
    BlackboardValue::{Number, String as Text},
    BuffId, Fp, GameMode, LegacyRandom, Listener, ObjectPtr,
    PlayerSide::{self, SideA, SideB},
    action::{ActionList, BUFF},
    context::Snapshot,
    scheduler::{self, MAIN},
};
use crate::parts::{
    NODES,
    ability::listener::{Attach, LISTENERS, Setting},
    buff::BuffTable,
    effect::Index,
    mode::{Firework, Rogue, Sandbox},
    node::{Templates, User},
    tile::TILES,
};
use crate::read::{Field, Log, Table};
use crate::stage::{
    BattleInput, GridPosition as Grid, Input, PrefabData, Run, StoryState, prefab::shipped,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, LazyLock},
};

mod action_effects;

const G: Grid = Grid { row: 2, col: 2 };
const H: Grid = Grid { row: 2, col: 3 };
const FX: &str = "enemy_nhapos_attack_range_end";
const TEMPLATE: &str = "data/gamedata/battle/buff_template_data.json";
static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(TEMPLATE.into()));
fn node(key: &str, path: &str) -> Value {
    Log::load(|log| {
        Ok(TABLE.get(log, key)?.unwrap()["eventToActions"]
            .pointer(path)
            .unwrap()
            .clone())
    })
    .unwrap()
}
fn read(p: &PrefabData, v: Value) -> Result<ActionList, crate::stage::LoadError> {
    let root = Path::new("data/gamedata");
    let file = Path::new(TEMPLATE);
    Log::load(|log| {
        let empty = BTreeMap::new();
        let buffs = BuffTable::new(root);
        let breaks = BTreeMap::new();
        let mut t = Templates::new(NODES, &empty, (&buffs, &breaks), (root, p));
        t.ability_actions(
            Field::root(log, file, &v),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "eventToActions",
            },
        )
    })
}
pub(super) fn action(key: &str, path: &str) -> ActionList {
    read(&DATA.1, json!([node(key, path)])).unwrap()
}
fn snapshot(b: &B, id: crate::engine::InstanceId) -> Snapshot {
    Snapshot {
        target: Some(id),
        source: Some(id),
        buff: Some(BuffId { target: id, uid: 0 }),
        tile: Some(G),
        ..b.snapshot()
    }
}
struct Layers;
impl GameMode for Layers {
    fn multi_layer(&self) -> bool {
        true
    }
    fn sub_schedulers(&self, _: &mut B) -> Vec<scheduler::Input> {
        [(7, SideA), (8, SideB)]
            .map(|(index, layer)| scheduler::Input {
                index,
                layer,
                ..Default::default()
            })
            .to_vec()
    }
}

static INDEXED: LazyLock<PrefabData> = LazyLock::new(|| {
    let mut p = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let turn = json!({"$type":"EffectRandomRotate","_ignoreOwnerValid":true,"_rotateAlongXAxis":true,"_minRotateAngleAlongXAxis":0,"_maxRotateAngleAlongXAxis":1,"_rotateAlongYAxis":false,"_rotateAlongZAxis":false});
    let group = json!({"$type":"EmitterRandomGroup","_dontCheckOwner":true,"_useMainEffectPos":false,"_selfExcluded":true,"_effectPickFrom":["spin","enemy_vtsk_skill_01_range_01"]});
    let v = json!({"effects":{(FX):[group],"enemy_vtsk_skill_01_range_01":[turn.clone()],"spin":[turn.clone()],"turn":[turn],"fail":null,"common_empty":[]},"replace":{(super::ability_tests::SPOT):{"original":"turn"}},"whitelist":{(super::ability_tests::SPOT):[FX,"spin","enemy_vtsk_skill_01_range_01"]}});
    p.effects = Some(Arc::new(
        Log::load(|log| Index::read(Field::root(log, Path::new("effects/index.json"), &v))).unwrap(),
    ));
    p
});

fn conveyor(b: &mut B, id: crate::engine::InstanceId) -> crate::entity::AbilityRef {
    let part = Log::load(|log| {
        let v = json!({"_useCasterFacing":true,"_invert":true,"_direction":3,"_speed":1.0});
        let mut row =
            Field::root(log, Path::new("character/char_4235_thumpy.json"), &v).object()?;
        let belt =
            crate::parts::find(LISTENERS, "ConveyorEnemyTileListener").unwrap()(&mut row, None)?;
        row.close();
        Ok(belt)
    })
    .unwrap();
    Arc::make_mut(&mut b.running_game().run).effects = INDEXED.effects.clone();
    let a = install(
        b,
        id,
        spec(Attach {
            base: animated(),
            listeners: vec![part],
            duration: 0.,
            duration_key: String::new(),
            fixed_target: true,
            fixed_direct: true,
            clear: true,
            guard: true,
            settings: vec![Setting {
                count: 1,
                key: "original".into(),
                start: String::new(),
                end: String::new(),
            }],
        }),
    );
    let selector = super::search_tests::tiles(json!({}), json!({})).give(b, id);
    b.ability_mut(&a).selector = Some(selector);
    a
}
