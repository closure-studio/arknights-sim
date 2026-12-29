use super::{BuffTable, Field, Log, Path, Subject, Templates, User};
use crate::engine::{
    BattleController as Battle, Blackboard, Buff, BuffData, BuffEvent as Event, BuffId,
    CancelReason, Fp, InstanceId as Id, Modifier, ObjectPtr, action::BUFF, context::AttackInfo,
    edited_neighbours,
};
use crate::entity::{BuffTemplate, DamageType};
use crate::parts::NODES;
use crate::read::{LoadError, Table};
use crate::stage::{GameData, Parameters, UnitRef, prefab::shipped::LEVEL_INPUTS};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};

fn talent(character: &str, candidate: usize) -> Blackboard {
    let file = Path::new("data/excel/character_table.json");
    Log::load(|log| {
        let row = Table::new(file.into()).get(log, character)?.unwrap();
        let board = &row["talents"][0]["candidates"][candidate]["blackboard"];
        Blackboard::read(&Field::root(log, file, board))
    })
    .unwrap()
}

mod abilities;
mod asked;
mod grants;
mod hits;

fn skill(id: &str) -> Blackboard {
    let file = Path::new("data/excel/skill_table.json");
    Log::load(|log| {
        let row = Table::new(file.into()).get(log, id)?.unwrap();
        let level = row["levels"].as_array().unwrap().last().unwrap();
        Blackboard::read(&Field::root(log, file, &level["blackboard"]))
    })
    .unwrap()
}

fn enemy_data(key: &str) -> crate::stage::EnemyParameters {
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());
    let row = DATA
        .assemble(&LEVEL_INPUTS, UnitRef::Enemy { key, level: 0 })
        .unwrap();
    let Parameters::Enemy(data) = row.parameters else {
        unreachable!()
    };
    data
}

fn enemy(key: &str, talent: &str) -> Blackboard {
    enemy_data(key).talent.blackboard.talent(talent)
}

fn only(list: &mut Value, i: usize) {
    *list = Value::Array(vec![list[i].take()]);
}

type Loaded = BTreeMap<String, BuffTemplate>;

// Read one real event even when other events need parts from another package.
fn read(
    name: &str,
    event: Event,
    children: &[&str],
    edit: impl FnOnce(&mut Value),
) -> Result<Loaded, LoadError> {
    const FILE: &str = "data/battle/buff_template_data.json";
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let root = Path::new("data");
        let mut template = TABLE.get(log, name)?.unwrap();
        let events = template["eventToActions"].as_object_mut().unwrap();
        events.retain(|k, _| k == event.row().name);
        edit(events.get_mut(event.row().name).unwrap());
        let mut raw = BTreeMap::from([(name.to_owned(), template)]);
        for &child in children {
            raw.insert(child.to_owned(), TABLE.get(log, child)?.unwrap());
        }
        let buffs = BuffTable::new(root);
        let rows = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
        t.read(
            &[(name, Subject { own: true })],
            &Blackboard::default(),
            User {
                log,
                file: Path::new(FILE),
                path: name,
            },
        )?;
        Ok(t.read)
    })
}

fn reject(name: &str, event: Event, field: &str, edit: impl FnOnce(&mut Value)) {
    let error = read(name, event, &[], edit).err().unwrap().to_string();
    assert!(
        error.contains("buff_template_data.json") && error.contains(field),
        "{error}"
    );
}

fn attach(b: &mut Battle, owner: Id, source: Id, name: &str, board: Blackboard) -> BuffId {
    let mut data = BuffData::from(Buff {
        key: name.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.template = Some(name.into());
    b.create_buff((owner, Some(source)), &Arc::new(data), board, None, None)
        .unwrap()
}

fn damage(b: &Battle, from: Id, to: Id, value: Fp) -> Modifier {
    Modifier::damage(
        value,
        &AttackInfo::new(value, DamageType::Physical, Fp::from(1)),
        Some(ObjectPtr::new(b, from)),
        ObjectPtr::new(b, to),
    )
}

#[test]
fn red_floors_the_modifier_sources_attack_unless_immutable() {
    let key = "ensure_dmg_or_heal";
    let event = Event::OutputModifier;
    let loaded = read(key, event, &[], |_| {}).unwrap();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let bb = talent("char_144_red", 2);
    let floor = b.unit(from).atk() * Fp::from_float(bb.number("atk_scale").unwrap());
    let small = Fp::from(1);
    assert!(floor > small);
    attach(&mut b, from, to, key, bb);
    for (flags, want) in [
        (0, floor),
        (Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER, small),
    ] {
        let mut hit = damage(&b, from, to, small);
        hit.flags = flags;
        b.raise_modifier(event, from, &mut hit);
        assert_eq!(hit.value(), want);
    }
    reject(key, event, "_key", |l| l[0]["_key"] = json!(false));
}

#[test]
fn chilc_only_cancels_environment_hits_and_keeps_the_first_reason() {
    let key = "char_chilc[immune_env_dmg][include_element]";
    let event = Event::ApplyingModifier;
    let loaded = read(key, event, &[], |_| {}).unwrap();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    attach(&mut b, to, to, key, Blackboard::default());
    for env in [true, false] {
        let mut hit = damage(&b, from, to, Fp::from(10));
        if env {
            hit.flags |= Modifier::IS_ENVIRONMENT_ELEMENT_DAMAGE;
        }
        b.raise_modifier(event, to, &mut hit);
        assert_eq!(hit.is_cancelled(), env);
    }
    let sleep = "enemy_hlslp[end_sleep]";
    let list = read(sleep, Event::TakeDamage, &[], |l| {
        l.as_array_mut().unwrap().truncate(1)
    })
    .unwrap();
    let mut s = b.snapshot();
    s.modifier = damage(&b, from, to, Fp::from(10));
    s.modifier.cancel(CancelReason::Miss);
    assert!(b.run_actions(&list[sleep].lists[&Event::TakeDamage], None, BUFF, &mut s));
    assert_eq!(s.modifier.cancel_reason(), CancelReason::Miss);
    reject(key, event, "_reason", |l| {
        l[0]["_succeedNodes"][0]["_reason"] = json!("OTHER")
    });
}

#[test]
fn huang_floor_overrides_immutable_only_below_the_boundary() {
    let key = "huang_t_1[lock]";
    let event = Event::TakeDamage;
    let loaded = read(key, event, &[], |_| {}).unwrap();
    let list = loaded[key].lists[&event].clone();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    b.remove_buff_by_key(to, "moeshd_t_1[aura]");
    let bb = talent("char_017_huang", 2).talent(key);
    let floor = b.unit(to).max_hp() * Fp::from_float(bb.number("min_hp_ratio").unwrap());
    let board = b.boards.insert(bb);
    let mut s = b.snapshot();
    s.target = Some(to);
    b.unit_mut(to).hp = floor + Fp::from(100);
    for (amount, changed) in [(100, false), (101, true)] {
        s.modifier = damage(&b, from, to, Fp::from(amount));
        s.modifier.flags = Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER;
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), changed);
        assert_eq!(s.modifier.value(), Fp::from(100));
        assert!(s.modifier.has(Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER));
    }
    assert!(b.apply_modifier(to, &mut s.modifier, false));
    assert_eq!(b.unit(to).hp, floor);
    reject(key, event, "_floor", |l| l[0]["_floor"] = json!(0.9));
}
