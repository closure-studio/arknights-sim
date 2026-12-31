use super::{BuffTable, Field, Log, Path, Templates, User};
use crate::engine::{
    BattleController as Battle, Blackboard, BlackboardValue as V, By, Fp, InstanceId,
    action::{ActionList, BUFF},
    context::Snapshot,
    edited_neighbours,
};
use crate::parts::NODES;
use crate::read::{LoadError, Table};
use crate::stage::prefab::shipped::{LEVEL_INPUTS, pick};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

mod a3;
mod attributes;
mod b3;
mod boards;
mod sight;
mod skills;
mod tiles;
mod units;

const FILE: &str = "data/battle/buff_template_data.json";

fn row(key: &str, name: &str) -> Value {
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    let raw = Log::load(|log| TABLE.get(log, key)).unwrap().unwrap();
    pick(&raw, name)
        .unwrap_or_else(|| panic!("{name} in {key}"))
        .clone()
}

fn load(nodes: &[Value]) -> Result<ActionList, LoadError> {
    load_from(Path::new(FILE), nodes)
}

fn load_from(file: &Path, nodes: &[Value]) -> Result<ActionList, LoadError> {
    let root = Path::new("data");
    let buffs = BuffTable::new(root);
    let raw = BTreeMap::new();
    let breaks = BTreeMap::new();
    let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
    Log::load(|log| {
        t.ability_actions(
            Field::root(log, file, &Value::Array(nodes.to_vec())),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "actions",
            },
        )
    })
}

fn rejects(mut node: Value, field: &str, value: Value) {
    assert!(node.get(field).is_some());
    node[field] = value;
    let e = load(&[node]).unwrap_err().to_string();
    assert!(e.contains(FILE) && e.contains(field), "{e}");
}

fn owner() -> (Battle, InstanceId, Snapshot) {
    let (b, id, _) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
    assert!(s.buff.is_some());
    (b, id, s)
}

fn gate(template: &str, name: &str, field: &str) -> ActionList {
    let raw = row(template, name);
    rejects(raw.clone(), field, json!("UNSUPPORTED"));
    load(&[raw, row("enemy_dqwlpl_on_eat", "AssignValueToBB")]).unwrap()
}

fn passes(b: &mut Battle, s: &mut Snapshot, list: &ActionList, expected: bool) {
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    assert_eq!(b.run_actions(list, h, BUFF, s), expected);
    assert_eq!(b.board(h).int("one"), expected.then_some(1));
}

fn moving_enemy(b: &mut Battle) -> InstanceId {
    loop {
        if let Some((id, _)) = b.enemies().find(|(id, _)| b.moves_by_itself(*id)) {
            return id;
        }
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    }
}

fn buff_board(b: &Battle, s: &Snapshot) -> crate::engine::BoardRef {
    let buff = s.buff.unwrap();
    b.unit(buff.target).buffs.board(buff.uid).unwrap().clone()
}

fn extra(b: &mut Battle, id: InstanceId, key: &str) -> crate::engine::BoardRef {
    let buff = crate::engine::Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let own = b.add_buff(id, Some(id), buff).unwrap().unwrap();
    b.unit(id).buffs.board(own.uid).unwrap().clone()
}

#[test]
fn sp_ratio_and_current_sp_share_capacity_not_skill_cost() {
    let check = row("enemy_ltnflu[atk_boost_fx_ctlr]", "FilterByTargetSpRatio");
    let assign = row("enemy_bmbcar1_passive", "AssignCurSpToBB");
    let ratio = row("enemy_trcerb_strong_check", "AssignCurSpToBB");
    let actions = load(&[assign.clone(), ratio, check.clone()]).unwrap();
    let (mut b, id, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "sp_ratio", V::Number(1.));
    b.unit_mut(id).sp.max = 10;
    b.unit_mut(id).sp.cost = 4;
    for (sp, pass) in [(4, false), (10, true), (0, false)] {
        b.unit_mut(id).sp.set(Fp::from(sp));
        assert_eq!(b.run_actions(&actions, h, BUFF, &mut s), pass);
        assert_eq!(b.board(h).int("cur_sp"), Some(sp));
        assert_eq!(b.board(h).number("spRatio"), Some(sp as f32 / 10.));
    }
    b.unit_mut(id).sp.max = 0;
    assert_eq!(b.sp_ratio(id), Fp::from(0));
    rejects(check, "_condType", json!("NE"));
    for field in [
        "_useProgressToFull",
        "_useProgressToReady",
        "_useProgressLayer",
    ] {
        rejects(assign.clone(), field, json!(true));
    }
}
