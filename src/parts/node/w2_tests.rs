use super::{BuffTable, Field, Log, Path, Subject, Templates, User};
use crate::engine::{
    BattleController, Blackboard, BlackboardValue, BuffEvent, By, Fp, InstanceId, Modifier,
    ObjectPtr,
    ability::Channel,
    action::{ActionList, BUFF, FROM_ABILITY},
    context::{AttackInfo, Snapshot},
    edited_neighbours,
};
use crate::entity::{Attribute, BUFF_ATTACK, DamageType, Flag, MELEE, NORMAL, Provider, RANGED};
use crate::parts::NODES;
use crate::read::Table;
use crate::stage::{GameData, Parameters, UnitRef, prefab::shipped::LEVEL_INPUTS};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub(super) fn talent(character: &str, index: usize, candidate: usize) -> Blackboard {
    const FILE: &str = "data/gamedata/excel/character_table.json";
    static CHARS: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let row = CHARS.get(log, character)?.unwrap();
        let board = &row["talents"][index]["candidates"][candidate]["blackboard"];
        Blackboard::read(&Field::root(log, Path::new(FILE), board))
    })
    .unwrap()
}

static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());

pub(super) fn enemy(key: &str, talent: &str) -> Blackboard {
    let row = DATA
        .assemble(&LEVEL_INPUTS, UnitRef::Enemy { key, level: 0 })
        .unwrap();
    let Parameters::Enemy(data) = row.parameters else {
        unreachable!()
    };
    data.talent.blackboard.talent(talent)
}

fn equipment(key: &str) -> Blackboard {
    const FILE: &str = "data/gamedata/excel/battle_equip_table.json";
    static EQUIP: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let row = EQUIP.get(log, key)?.unwrap();
        let part = &row["phases"][0]["parts"][0];
        let board = &part["overrideTraitDataBundle"]["candidates"][0]["blackboard"];
        Blackboard::read(&Field::root(log, Path::new(FILE), board))
    })
    .unwrap()
}

fn parent(b: &BattleController, id: InstanceId) -> Snapshot {
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = Some(
        b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone)
            .next()
            .unwrap(),
    );
    s
}

pub(super) fn templates(
    names: &[&str],
    board: &Blackboard,
) -> Result<BTreeMap<String, super::BuffTemplate>, crate::read::LoadError> {
    const FILE: &str = "data/gamedata/battle/buff_template_data.json";
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let root = Path::new("data/gamedata");
        let mut raw = BTreeMap::new();
        for &name in names {
            raw.insert(name.to_owned(), TABLE.get(log, name)?.unwrap());
        }
        let buffs = BuffTable::new(root);
        let rows = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
        let user = User {
            log,
            file: Path::new(FILE),
            path: names[0],
        };
        t.read(&[(names[0], Subject { own: true })], board, user)?;
        if names.contains(&"empty") && !t.read.contains_key("empty") {
            t.read(&[("empty", Subject { own: false })], board, user)?;
        }
        Ok(t.read)
    })
}

fn load(
    names: &[&str],
    event: BuffEvent,
    board: &Blackboard,
) -> (BattleController, InstanceId, InstanceId, ActionList) {
    let loaded = templates(names, board).unwrap();
    let list = loaded[names[0]].lists[&event].clone();
    let (b, from, to) = edited_neighbours(|run| run.templates.extend(loaded));
    (b, from, to, list)
}

fn slow_from(b: &mut BattleController, source: InstanceId, target: InstanceId) -> Snapshot {
    let key = "sluggish[inf]";
    let slow = Log::load(|log| {
        BuffTable::new(Path::new("data/gamedata")).entry(
            User {
                log,
                file: Path::new("data/gamedata/buff_table.json"),
                path: key,
            },
            key,
            &Blackboard::default(),
            |_, _| {},
        )
    })
    .unwrap();
    let mut s = b.snapshot();
    s.source = Some(source);
    s.target = Some(target);
    s.buff = Some(
        b.create_buff((target, s.source), &slow, Blackboard::default(), None, None)
            .unwrap(),
    );
    s
}

fn skill(key: &str) -> Blackboard {
    Log::load(|log| {
        let file = Path::new("data/gamedata/excel/skill_table.json");
        let row = Table::new(file.into()).get(log, key)?.unwrap();
        Blackboard::read(&Field::root(log, file, &row["levels"][0]["blackboard"]))
    })
    .unwrap()
}

fn first_enemy(b: &mut BattleController) -> InstanceId {
    while b.enemies().next().is_none() {
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    }
    b.enemies().next().unwrap().0
}
