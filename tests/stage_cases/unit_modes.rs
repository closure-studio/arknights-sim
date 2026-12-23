use crate::common::{
    CUT, DB, ID, LEVEL, MIRROR, PREFAB_DIR, PREFABS, Root, SABER, SLIME, export, replay,
};
use crate::modes::{add, copy, object};
use arknights_sim::stage::{
    Ability, GameData, GridPosition, Input, LoadError, Member, Operation, PrefabData,
    ReferenceError, ReferenceProblem, Run, UnitMode, UnitRef,
};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};

const SPOT: &str = "char_284_spot";
const RANG: &str = "char_503_rang";
const BUBBLE: &str = "char_381_bubble";
const DURIN: &str = "char_501_durin";
pub(super) const YOKAI: &str = "enemy_1005_yokai";
const NCBOW: &str = "enemy_1003_ncbow_2";
const SGSHOT: &str = "enemy_10011_sgshot";
const MOCOCK: &str = "enemy_1028_mocock";
const HIGHLAND: GridPosition = GridPosition { row: 5, col: 7 };
const GROUND: GridPosition = GridPosition { row: 3, col: 5 };
const MODE: &str = "Torappu.Battle.UnitMode";

pub(super) fn read(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

static FIELDS: LazyLock<BTreeMap<String, Vec<String>>> = LazyLock::new(|| {
    let schema = read(&format!("{PREFAB_DIR}/schema.json"));
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let names = |t: &Value| {
        let fields = t["tree"][3].as_array().unwrap();
        fields.iter().map(|f| text(&f[1])).collect()
    };
    let types = schema.as_array().unwrap().iter();
    types.map(|t| (text(&t["type"]), names(t))).collect()
});

pub(super) fn field<'a>(object: &'a mut Value, name: &str) -> &'a mut Value {
    let fields = &FIELDS[object[1].as_str().unwrap()];
    let index = fields.iter().position(|f| f == name).unwrap();
    &mut object[2][index]
}

fn index(record: &Value, id: &Value) -> usize {
    let objects = record.as_array().unwrap();
    objects.iter().position(|o| o[0] == *id).unwrap()
}

/// The UnitMode object of mode 0.
pub(super) fn mode0(record: &mut Value) -> &mut Value {
    let objects = record.as_array_mut().unwrap();
    let unit = objects
        .iter_mut()
        .find(|o| FIELDS[o[1].as_str().unwrap()].contains(&"_modes".into()))
        .unwrap();
    let id = field(unit, "_modes")[0][1].clone();
    objects.iter_mut().find(|o| o[0] == id).unwrap()
}

pub(super) fn record(kind: &str, key: &str) -> Value {
    read(&format!("{PREFAB_DIR}/{kind}/{key}.json"))
}

/// The real export, limited to some enemies, with the records that `edit` returns replaced.
pub(super) fn exported(enemies: &[&str], edit: impl Fn(&str, &str) -> Option<Value>) -> Root {
    let root = Root::new();
    let mut manifest = read(&format!("{PREFAB_DIR}/manifest.json"));
    std::fs::copy(
        format!("{PREFAB_DIR}/schema.json"),
        root.0.join("schema.json"),
    )
    .unwrap();
    manifest["prefabs"].as_array_mut().unwrap().retain_mut(|e| {
        let (k, name) = (e["kind"].as_str().unwrap(), e["key"].as_str().unwrap());
        if k == "enemy" && !enemies.contains(&name) {
            return false;
        }
        let file = format!("{k}/{name}.json");
        std::fs::create_dir_all(root.0.join(k)).unwrap();
        if let Some(record) = edit(k, name) {
            export::replace(&root, e, &record.to_string());
        } else {
            std::fs::copy(format!("{PREFAB_DIR}/{file}"), root.0.join(file)).unwrap();
        }
        true
    });
    export::save(&root, &manifest);
    root
}

pub(super) fn edited(
    enemies: &[&str],
    kind: &str,
    key: &str,
    record: &Value,
) -> (Root, PrefabData) {
    let root = exported(enemies, |k, name| {
        ((k, name) == (kind, key)).then(|| record.clone())
    });
    let data = PrefabData::open(&root.0).unwrap();
    (root, data)
}

fn squad(character: &str, tile: GridPosition, frame: u32) -> Input {
    Input {
        squad: vec![Member {
            card: 1,
            character: character.into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: -1,
            skill_level: 0,
        }],
        operations: vec![Operation {
            stamp: (frame as f32 / 30.).to_bits(),
            op: 0,
            card: 1,
            tile,
            direction: 2,
        }],
    }
}

fn class(name: &str) -> &str {
    name.rsplit('.').next().unwrap()
}

/// `(path ID, class)` of a definition.
fn ability(a: &Option<Arc<Ability>>) -> Option<(i64, &str)> {
    let a = a.as_ref()?;
    assert_eq!(a.blackboard_prefix, "");
    Some((a.path_id, class(&a.class)))
}

fn trigger(mode: &UnitMode) -> Option<(i64, &str, i64, &str)> {
    let t = mode.trigger.as_ref()?;
    let s = t.selector.as_ref().unwrap();
    Some((t.path_id, class(&t.class), s.path_id, class(&s.class)))
}

#[test]
fn slots_resolve_by_reference_in_mode_order() {
    let [normal, healing] = PREFABS.modes(SPOT).unwrap() else {
        panic!("Spot has two modes");
    };
    assert_eq!(
        [normal.path_id, healing.path_id],
        [-7984899911328358582, -707985822415282358]
    );
    assert_eq!((&normal.combat, &healing.combat), (&None, &None));
    assert_eq!(
        ability(&normal.attack),
        Some((1013394806942179146, "MeleeAttack"))
    );
    assert_eq!(
        ability(&healing.attack),
        Some((6405633531981111114, "RangedHeal"))
    );
    assert_eq!(
        trigger(normal),
        Some((
            6637445599861186378,
            "SelectorTrigger",
            68963335715200842,
            "BlockedOrAdvancedSelector"
        ))
    );
    assert_eq!(
        trigger(healing),
        Some((
            2388518524990299978,
            "SelectorTrigger",
            -8234804663772930230,
            "AdvancedSelector"
        ))
    );
    let bubble = PREFABS.modes("char_381_bubble").unwrap();
    assert_eq!(bubble.len(), 2);
    assert_ne!(bubble[0].attack, bubble[1].attack);
    assert!(PREFABS.modes("enemy_missing").is_err());
}

#[test]
fn enemy_slots_keep_empty_shared_and_distinct_abilities_apart() {
    for (key, combat, attack) in [
        (SLIME, Some((-7262636693534017418, "MeleeAttack")), None),
        (
            YOKAI,
            Some((-502061844266288287, "EmptyAnimatedAbility")),
            None,
        ),
        (
            MOCOCK,
            Some((-7761116255947224646, "RangedAttack")),
            Some((-7761116255947224646, "RangedAttack")),
        ),
        (
            NCBOW,
            Some((2792975598212785165, "MeleeAttack")),
            Some((6484061600346907661, "RangedAttack")),
        ),
        (
            SGSHOT,
            Some((5780360633700452936, "RangedAttack")),
            Some((-9155541395427554744, "RangedAttack")),
        ),
    ] {
        let [mode] = PREFABS.modes(key).unwrap() else {
            panic!("{key} has one mode");
        };
        assert_eq!(ability(&mode.combat), combat, "{key}");
        assert_eq!(ability(&mode.attack), attack, "{key}");
        assert_eq!(mode.trigger.is_some(), attack.is_some(), "{key}");
    }
    let shared = &PREFABS.modes(MOCOCK).unwrap()[0];
    assert!(Arc::ptr_eq(
        shared.combat.as_ref().unwrap(),
        shared.attack.as_ref().unwrap()
    ));
}

#[test]
fn every_real_unit_resolves() {
    for key in PREFABS.enemy_keys() {
        assert!(!PREFABS.modes(key).unwrap().is_empty(), "{key}");
    }
}

/// Everything the reader makes of the units, and a battle that uses the loaded run.
fn observed(root: &Root) -> Vec<String> {
    let data = PrefabData::open(&root.0).unwrap();
    // Phase 1 unlocks the talents of the first two.
    let members = [(SPOT, 1), (BUBBLE, 1), (RANG, 0), (DURIN, 0)].map(|(character, phase)| {
        let mut m = squad(character, GROUND, 160).squad.remove(0);
        m.phase = phase;
        m
    });
    let enemies = ENEMIES.map(|key| UnitRef::Enemy { key, level: 0 });
    let units = members.iter().map(UnitRef::Member).chain(enemies);
    let mut seen: Vec<_> = units
        .map(|unit| format!("{:?}", MIRROR.assemble(&data, unit).unwrap()))
        .map(|text| text.replace(root.0.to_str().unwrap(), ""))
        .collect();
    for key in ENEMIES {
        seen_admission(&data, key);
    }
    let input = squad(SPOT, GridPosition { row: 2, col: 2 }, 160);
    let run = Run::load(&MIRROR, ID, &data, &input).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 2300);
    let records = battle.trace().unwrap().iter().map(|r| format!("{r:?}"));
    seen.extend(records);
    seen
}

/// Admission walks components and nodes in order too.
fn seen_admission(data: &PrefabData, key: &str) {
    let text = |data: &PrefabData| {
        data.admit_enemy(key).map_err(|e| {
            let text = e.to_string();
            text[text.find(key).unwrap()..].to_owned()
        })
    };
    assert_eq!(text(data), text(&PREFABS), "{key}");
}

const ENEMIES: [&str; 8] = [
    SLIME,
    SABER,
    NCBOW,
    SGSHOT,
    YOKAI,
    MOCOCK,
    "enemy_1515_bsnake",
    "enemy_1528_manfri",
];

#[test]
fn record_order_changes_neither_the_assembly_nor_the_run() {
    let prefab = |kind: &str| !matches!(kind, "bake" | "spine");
    let permuted = |permute: &dyn Fn(&mut Vec<Value>)| {
        let root = exported(&ENEMIES, |kind, key| {
            let mut r = prefab(kind).then(|| record(kind, key))?;
            permute(r.as_array_mut().unwrap());
            Some(r)
        });
        observed(&root)
    };
    let expected = permuted(&|_| {});
    assert!(expected.len() > 1000);
    // The last ability of each record, which a slot, a list or a talent refers to.
    let ability_first = |objects: &mut Vec<Value>| {
        let is_ability = |o: &Value| FIELDS[o[1].as_str().unwrap()].contains(&"_metadata".into());
        if let Some(at) = objects.iter().rposition(is_ability) {
            let ability = objects.remove(at);
            objects.insert(0, ability);
        }
    };
    let shuffle = |objects: &mut Vec<Value>| {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        for i in (1..objects.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            objects.swap(i, (state >> 33) as usize % (i + 1));
        }
    };
    for permute in [
        &ability_first as &dyn Fn(&mut Vec<Value>),
        &|o| o.reverse(),
        &shuffle,
    ] {
        assert!(permuted(permute) == expected);
    }
}

#[track_caller]
fn broken(key: &str, record: &Value, expected: (&str, i32, i64, ReferenceProblem)) -> String {
    let (root, data) = edited(&[key, SLIME], "enemy", key, record);
    let Err(error @ LoadError::Reference(_)) = data.modes(key) else {
        panic!("{key}: expected a reference error");
    };
    let message = error.to_string();
    let LoadError::Reference(e) = error else {
        unreachable!()
    };
    let (path, file_id, path_id, problem) = expected;
    assert_eq!(
        e,
        ReferenceError {
            file: root.0.join(format!("enemy/{key}.json")),
            path: path.into(),
            file_id,
            path_id,
            problem,
        }
    );
    // Every query about the unit reports it, and it stays with the unit.
    assert_eq!(data.admit_enemy(key).unwrap_err().to_string(), message);
    let unit = UnitRef::Enemy { key, level: 0 };
    let unit = MIRROR.assemble(&data, unit).unwrap();
    assert!(unit.unresolved.iter().any(|u| u.to_string() == message));
    data.modes(SLIME).unwrap();
    message
}

#[test]
fn broken_references_name_field_and_target_without_a_substitute() {
    const ATTACK: i64 = 6484061600346907661;
    let source = record("enemy", NCBOW);
    let slot = |name: &str, target: Value| {
        let mut r = source.clone();
        *field(mode0(&mut r), name) = target;
        r
    };
    let path = |name: &str| {
        let mode = mode0(&mut source.clone())[0].clone();
        format!("objects[{}].{MODE}.{name}", index(&source, &mode))
    };
    let class = |expected, actual: &str| ReferenceProblem::Class {
        expected,
        actual: actual.into(),
    };

    let mut deleted = source.clone();
    let at = index(&deleted, &json!(ATTACK));
    let owner = field(&mut deleted[at], "m_GameObject")[1].clone();
    let owner = index(&deleted, &owner);
    let links = deleted[owner][2][0].as_array_mut().unwrap();
    links.retain(|pair| pair[0][1] != ATTACK);
    deleted.as_array_mut().unwrap().remove(at);
    let message = broken(
        NCBOW,
        &deleted,
        (&path("_attack"), 0, ATTACK, ReferenceProblem::Missing),
    );
    assert!(message.contains("6484061600346907661"), "{message}");

    // Neighbours of a real ID in binary64, and an ID nothing uses.
    for id in [ATTACK + 1, ATTACK - 1, 7] {
        broken(
            NCBOW,
            &slot("_attack", json!([0, id])),
            (&path("_attack"), 0, id, ReferenceProblem::Missing),
        );
    }
    let message = broken(
        NCBOW,
        &slot("_combat", json!([3, ATTACK])),
        (&path("_combat"), 3, ATTACK, ReferenceProblem::External),
    );
    assert!(message.contains("[3,6484061600346907661]"), "{message}");

    let animator = "Torappu.Battle.SingleSpineAnimator";
    let objects = source.as_array().unwrap();
    let id = |class: &str| objects.iter().find(|o| o[1] == class).unwrap()[0].clone();
    for (name, expected, actual) in [
        ("_attack", "Ability", animator),
        ("_combat", "Ability", "GameObject"),
        ("_attackTrigger", "TargetTrigger", animator),
    ] {
        let target = id(actual);
        let message = broken(
            NCBOW,
            &slot(name, json!([0, target])),
            (
                &path(name),
                0,
                target.as_i64().unwrap(),
                class(expected, actual),
            ),
        );
        assert!(message.contains(expected) && message.contains(actual));
    }

    for target in [json!([0, 0]), json!([0, ATTACK])] {
        let mut r = source.clone();
        let unit = index(&r, &id("Torappu.Battle.Enemy"));
        *field(&mut r[unit], "_modes") = json!([target]);
        let id = target[1].as_i64().unwrap();
        let problem = if id == 0 {
            ReferenceProblem::Missing
        } else {
            class("UnitMode", "Torappu.Battle.Abilities.RangedAttack")
        };
        let field = format!("objects[{unit}].Torappu.Battle.Enemy._modes[0]");
        broken(NCBOW, &r, (&field, 0, id, problem));
    }
}

/// Only the record goes, so the first link to it is reported.
#[test]
fn a_deleted_record_is_reported_by_the_link_that_names_it() {
    let source = record("enemy", NCBOW);
    let objects = source.as_array().unwrap();
    let position = |class: &str, nth: usize| {
        let mut all = (0..objects.len()).filter(|&i| objects[i][1] == class);
        all.nth(nth).unwrap()
    };
    let melee = position("Torappu.Battle.Abilities.MeleeAttack", 0);
    let (child, child_transform) = (position("GameObject", 1), position("Transform", 1));
    let root_transform = position("Transform", 0);
    let pointer = |i: usize| json!([0, objects[i][0]]);
    let owner = objects[melee][2][0][1].clone();
    let owner = index(&source, &owner);
    let links = objects[owner][2][0].as_array().unwrap();
    let link = links.iter().position(|l| l[0] == pointer(melee)).unwrap();
    for (deleted, holder, field) in [
        (
            melee,
            owner,
            format!("GameObject.m_Component[{link}].component"),
        ),
        (child, child_transform, "Transform.m_GameObject".into()),
        (
            child_transform,
            root_transform,
            "Transform.m_Children[0]".into(),
        ),
        (root_transform, child_transform, "Transform.m_Father".into()),
    ] {
        let mut r = source.clone();
        r.as_array_mut().unwrap().remove(deleted);
        // A child of the deleted Transform may be read before the list that names it.
        let (holder, field) = if deleted == child_transform {
            let mut all = (0..objects.len()).filter(|&i| objects[i][1] == "Transform");
            let named = |i: &usize| objects[*i][2][5] == pointer(deleted);
            all.find(named)
                .map_or((holder, field), |i| (i, "Transform.m_Father".into()))
        } else {
            (holder, field)
        };
        let path = format!(
            "objects[{}].{field}",
            holder - usize::from(deleted < holder)
        );
        let id = objects[deleted][0].as_i64().unwrap();
        broken(NCBOW, &r, (&path, 0, id, ReferenceProblem::Missing));
    }

    // A record without a unit fails the open with the same error.
    let mut skin = record("skin", "char_284_spot_defaultskin");
    let last = skin.as_array_mut().unwrap().pop().unwrap();
    let root = exported(&[SLIME], |kind, key| {
        ((kind, key) == ("skin", "char_284_spot_defaultskin")).then(|| skin.clone())
    });
    let Err(LoadError::Reference(e)) = PrefabData::open(&root.0) else {
        panic!("expected a reference error");
    };
    assert_eq!(json!(e.path_id), last[0]);
}

#[test]
fn a_run_reports_the_broken_slot_instead_of_another_melee_attack() {
    let mut r = record("enemy", SLIME);
    *field(mode0(&mut r), "_combat") = json!([0, 7]);
    let (_root, data) = edited(&[SLIME, SABER], "enemy", SLIME, &r);
    let error = Run::load(&MIRROR, ID, &data, &Input::default());
    let error = error.err().unwrap().to_string();
    assert!(
        error.contains(SLIME) && error.contains("_combat") && error.contains("[0,7]"),
        "{error}"
    );
}

#[test]
fn unsupported_classes_in_a_used_slot_are_rejected_by_name() {
    // Only the `_attack` of an operator may heal.
    let mut r = record("character", SPOT);
    *field(mode0(&mut r), "_combat") = json!([0, 6405633531981111114i64]);
    let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, &r);
    let error = Run::load(&MIRROR, ID, &data, &squad(SPOT, GROUND, 30));
    let error = error.err().unwrap().to_string();
    assert!(
        error.contains("_combat Torappu.Battle.Abilities.RangedHeal"),
        "{error}"
    );
    let heal = object(&mut r, 6405633531981111114).clone();
    let mut r = record("enemy", YOKAI);
    let mode = mode0(&mut r);
    *field(mode, "_attack") = json!([0, 1]);
    let owner = field(mode, "m_GameObject")[1].as_i64().unwrap();
    add(&mut r, heal, 1, owner);
    let (_root, data) = edited(&YOKAI_ENEMIES, "enemy", YOKAI, &r);
    let unit = UnitRef::Enemy {
        key: YOKAI,
        level: 0,
    };
    let unit = MIRROR.assemble(&data, unit).unwrap();
    let error = unit.modes[0].unsupported.as_ref().unwrap().to_string();
    assert!(
        error.contains("_attack Torappu.Battle.Abilities.RangedHeal"),
        "{error}"
    );

    // Only `_combat` may hold an empty ability.
    let mut r = record("enemy", YOKAI);
    let mode = mode0(&mut r);
    *field(mode, "_attack") = field(mode, "_combat").clone();
    let (_root, data) = edited(&YOKAI_ENEMIES, "enemy", YOKAI, &r);
    let error = Run::load(&MIRROR, YOKAI_STAGE, &data, &Input::default());
    let error = error.err().unwrap().to_string();
    assert!(
        error.contains("_attack Torappu.Battle.Abilities.EmptyAnimatedAbility"),
        "{error}"
    );
}

const YOKAI_STAGE: &str = "main_00-05";
const YOKAI_ENEMIES: [&str; 4] = ["enemy_1000_gopro", YOKAI, SLIME, "enemy_1027_mob"];

#[test]
fn an_unreferenced_melee_attack_does_not_constrain_yokai() {
    let mut r = record("enemy", YOKAI);
    assert_eq!(r[28][1], "Torappu.Battle.Abilities.MeleeAttack");
    *field(&mut r[28], "_faceToTarget") = json!(0);
    let (_root, data) = edited(&YOKAI_ENEMIES, "enemy", YOKAI, &r);
    let input = squad(RANG, HIGHLAND, 30);
    Run::load(&MIRROR, YOKAI_STAGE, &data, &input).unwrap();
}

#[test]
fn a_unit_that_never_attacks_needs_no_attack_clip() {
    let mut bake = record("bake", YOKAI);
    bake["events"] = json!([]);
    let (_root, data) = edited(&YOKAI_ENEMIES, "bake", YOKAI, &bake);
    let input = squad(RANG, HIGHLAND, 30);
    let run = Run::load(&MIRROR, YOKAI_STAGE, &data, &input).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 2900);
    let events = || battle.trace().unwrap().iter().map(|r| &r.event);
    let yokai: Vec<_> = events()
        .filter_map(|e| match e {
            Event::Spawn {
                uid, prefab_key, ..
            } if prefab_key == YOKAI => Some(*uid),
            _ => None,
        })
        .collect();
    assert!(
        events().any(|e| matches!(e, Event::Damage { uid, .. } if yokai.contains(uid))),
        "yokai must stay hittable"
    );
    assert!(!events().any(|e| matches!(e, Event::Cast { uid, .. } if yokai.contains(uid))));

    // A unit whose slot does attack still needs its events.
    let mut bake = record("bake", SLIME);
    bake["events"] = json!([]);
    let (_root, data) = edited(&YOKAI_ENEMIES, "bake", SLIME, &bake);
    let error = Run::load(&MIRROR, YOKAI_STAGE, &data, &input);
    let error = error.err().unwrap().to_string();
    assert!(error.contains("Attack.events"), "{error}");
}

#[test]
fn a_talent_reports_what_its_ability_receives() {
    // No real talent's ability has a prefix, so this one gets it.
    let key = "enemy_10028_vtswd";
    let keys = |data: &PrefabData| {
        let unit = MIRROR.assemble(data, UnitRef::Enemy { key, level: 0 });
        let mut talents = unit.unwrap().talents.into_iter();
        let talent = talents.find(|t| t.definition.key == "2").unwrap();
        let received = talent
            .received
            .into_iter()
            .map(|p| p.key)
            .collect::<Vec<_>>();
        (
            received,
            talent.definition.ability.as_ref().unwrap().path_id,
        )
    };
    let (whole, ability) = keys(&PREFABS);
    assert_eq!(
        whole,
        ["atk", "vtswd.atk", "vtswd.dynamic", "vtswd.damage_scale"]
    );
    let mut r = record("enemy", key);
    let at = index(&r, &json!(ability));
    field(&mut r[at], "_metadata")[1] = json!("vtswd.");
    let (_root, data) = edited(&[key], "enemy", key, &r);
    assert_eq!(keys(&data).0, ["atk", "dynamic", "damage_scale"]);
}

#[test]
fn an_enemy_no_stage_admits_is_unsupported_in_every_mode() {
    let unsupported = |data: &PrefabData| {
        let unit = UnitRef::Enemy {
            key: SABER,
            level: 0,
        };
        let mut unit = MIRROR.assemble(data, unit).unwrap();
        unit.modes.remove(0).unsupported.map(|e| e.to_string())
    };
    assert_eq!(unsupported(&PREFABS), None);
    let mut r = record("enemy", SABER);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Enemy");
    *field(unit.unwrap(), "_idleWhenBorn") = json!(1);
    let (_root, data) = edited(&[SABER], "enemy", SABER, &r);
    let error = data.admit_enemy(SABER).unwrap_err().to_string();
    assert_eq!(unsupported(&data), Some(error));
}

#[test]
fn an_operator_with_a_combat_slot_is_rejected() {
    // No exported operator has one, in any mode.
    for key in ["char_284_spot", BUBBLE, "char_501_durin", RANG] {
        let modes = PREFABS.modes(key).unwrap();
        assert!(modes.iter().all(|mode| mode.combat.is_none()), "{key}");
    }
    let mut r = record("character", BUBBLE);
    let id = |mode: &UnitMode| mode.attack.as_ref().unwrap().path_id;
    let [attack, other] = [0, 1].map(|i| id(&PREFABS.modes(BUBBLE).unwrap()[i]));
    copy(&mut r, attack, 1);
    let [attack, combat, other] = [attack, 1, other].map(|id| json!([0, id]));
    let load = |r: &Value| {
        let (_root, data) = edited(&[SLIME, SABER], "character", BUBBLE, r);
        let input = squad(BUBBLE, GROUND, 30);
        Run::load(&MIRROR, ID, &data, &input).map_err(|e| e.to_string())
    };
    let expected = format!("{BUBBLE}._modes[0]._combat: require an empty slot on an operator");
    for slot in [attack, combat] {
        *field(mode0(&mut r), "_combat") = slot;
        let error = load(&r).err().unwrap();
        assert!(error.contains(&expected), "{error}");
    }
    // The object of the second mode is off while the first one is current (2BCBB70).
    *field(mode0(&mut r), "_combat") = other;
    let error = load(&r).err().unwrap();
    let inactive = format!("{BUBBLE}._modes[0]._combat.m_IsActive: require ");
    assert!(error.contains(&inactive), "{error}");
    // Nothing switches the object of a mode that the unit does not list.
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Character");
    let modes = field(unit.unwrap(), "_modes").as_array_mut().unwrap();
    modes.truncate(1);
    let error = load(&r).err().unwrap();
    assert!(error.contains(&expected), "{error}");
}

/// The cut of [`ID`] with the tables a squad needs and enough cost.
pub(super) fn squad_cut() -> Value {
    let mut cut = CUT.clone();
    for file in [
        "excel/character_table.json",
        "excel/range_table.json",
        "excel/favor_table.json",
        "map_camera_views/summary.json",
    ] {
        cut[file] = read(&format!("data/{file}"));
    }
    cut[LEVEL]["options"]["initialCost"] = json!(98);
    cut
}

#[test]
fn an_enemy_without_an_attack_slot_never_attacks_from_move() {
    let mut cut = squad_cut();
    for enemy in cut[DB]["enemies"].as_array_mut().unwrap() {
        enemy["value"][0]["enemyData"]["rangeRadius"] = json!({"m_defined": true, "m_value": 9.0});
    }
    let root = Root::write(&cut);
    let data = GameData::open(Path::new(&root.0)).unwrap();
    let run = Run::load(
        &data,
        ID,
        &PREFABS,
        &squad(RANG, GridPosition { row: 1, col: 7 }, 30),
    )
    .unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 1500);
    let events = || battle.trace().unwrap().iter().map(|r| &r.event);
    assert!(events().any(|e| matches!(e, Event::Spawn { .. })));
    // ATTACK is state 2; only a move search enters it.
    assert!(!events().any(|e| matches!(e, Event::EnemyState { to: 2, .. })));
}

#[test]
fn talent_switches_in_the_prefab_decide_who_takes_part() {
    let mut r = record("character", SPOT);
    let mut objects = r.as_array().unwrap().iter();
    let at = objects
        .position(|o| o[1] == "Torappu.Battle.Talent")
        .unwrap();
    *field(&mut r[at], "_checkValidBySkillIndex") = json!([0]);
    *field(&mut r[at], "_overwriteTalentKey") = json!("1");
    *field(&mut r[at], "_attackBlackboardModeIndex") = json!(1);
    let mut m = squad(SPOT, GROUND, 30).squad.remove(0);
    (m.phase, m.level) = (1, 1);
    // Each switch joins the talent's board with the skill's.
    for switch in [
        "_influenceSkillBlackboard",
        "_applyTalentScale",
        "_applyBlackboardBySkill",
        "_applyStrBlackboardBySkill",
    ] {
        let mut r = r.clone();
        *field(&mut r[at], switch) = json!(1);
        let (_root, data) = edited(&[SLIME], "character", SPOT, &r);
        (m.skill, m.skill_level) = (-1, 0);
        let unit = MIRROR.assemble(&data, UnitRef::Member(&m)).unwrap();
        assert!(unit.talents.is_empty() && unit.unresolved.is_empty());

        (m.skill, m.skill_level) = (0, 1);
        let unit = MIRROR.assemble(&data, UnitRef::Member(&m)).unwrap();
        assert_eq!(unit.talents[0].definition.attack_modes, [1]);
        let errors: Vec<_> = unit.unresolved.iter().map(|e| e.to_string()).collect();
        let expected = format!("{switch}: require 0 beside a skill");
        assert!(errors.iter().any(|e| e.contains(&expected)), "{errors:?}");
    }
}

#[test]
fn a_run_rejects_an_ability_it_would_not_execute() {
    let m = squad(SPOT, GROUND, 30);
    let name = |field: &str| format!("{field} Torappu.Battle.Abilities.RangedHeal [0,");
    let original = record("character", SPOT);
    let heal = original.as_array().unwrap().iter();
    let mut heal = heal.filter(|o| o[1] == "Torappu.Battle.Abilities.RangedHeal");
    let heal = json!([0, heal.next().unwrap()[0]]);

    let mut general = original.clone();
    *field(mode0(&mut general), "_generalAbilities") = json!([[0, 0], heal]);
    let mut common = original.clone();
    let mut objects = common.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Character");
    *field(unit.unwrap(), "_commonAbilities") = json!([[0, 0], heal]);
    let mut own = original.clone();
    let mut objects = own.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Character");
    *field(unit.unwrap(), "_traitAbility") = heal.clone();
    for (record, at) in [
        (&own, name("_traitAbility")),
        (&general, name("_modes[0]._generalAbilities")),
        (&common, name("_commonAbilities[1]")),
    ] {
        let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, record);
        let error = Run::load(&MIRROR, ID, &data, &m).err().unwrap().to_string();
        assert!(error.contains(&at), "{error}");
    }
    let mut null = original;
    *field(mode0(&mut null), "_generalAbilities") = json!([[0, 0]]);
    let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, &null);
    Run::load(&MIRROR, ID, &data, &m).unwrap();
}

#[test]
fn a_run_rejects_a_missing_skill_prefab_even_if_the_slot_prefix_drops_its_entries() {
    let (chars, skills) = ("excel/character_table.json", "excel/skill_table.json");
    let mut cut = CUT.clone();
    cut[chars][SPOT] = read(&format!("data/{chars}"))[SPOT].take();
    cut[skills]["skchr_spot_1"] = read(&format!("data/{skills}"))["skchr_spot_1"].take();
    cut[skills]["skchr_spot_1"]["levels"][0]["blackboard"] =
        json!([{"key": "attack@x", "value": 1}]);
    for table in ["excel/favor_table.json", "excel/range_table.json"] {
        cut[table] = read(&format!("data/{table}"));
    }
    let root = Root::write(&cut);

    const MELEE: &str = "Torappu.Battle.Abilities.MeleeAttack";
    let schema = read(&format!("{PREFAB_DIR}/schema.json"));
    let melee = schema
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["type"] == MELEE);
    let mut fields = melee.unwrap()["tree"][3].as_array().unwrap().iter();
    let metadata = fields.find(|f| f[1] == "_metadata").unwrap()[3].as_array();
    let prefix = metadata
        .unwrap()
        .iter()
        .position(|f| f[1] == "blackboardPrefix");
    let mut r = record("character", SPOT);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let attack = objects.find(|o| o[1] == MELEE).unwrap();
    field(attack, "_metadata")[prefix.unwrap()] = json!("other.");
    let (_prefabs, data) = edited(&[SLIME, SABER], "character", SPOT, &r);

    let mut m = squad(SPOT, GROUND, 30);
    (m.squad[0].skill, m.squad[0].skill_level) = (0, 1);
    let game = GameData::open(&root.0).unwrap();
    let error = Run::load(&game, ID, &data, &m).err().unwrap().to_string();
    let expected = format!("{SPOT}.skchr_spot_1 level 1 type Manual prefab skchr_spot_1: require");
    assert!(error.contains(&expected), "{error}");
}

#[test]
fn units_of_one_key_share_configuration_but_not_battle_state() {
    let modes = |_| {
        let unit = UnitRef::Enemy {
            key: SLIME,
            level: 0,
        };
        let unit = MIRROR.assemble(&PREFABS, unit).unwrap();
        Arc::clone(unit.modes[0].definition.combat.as_ref().unwrap())
    };
    let [a, b] = [0, 1].map(modes);
    assert!(Arc::ptr_eq(&a, &b));

    let input = squad(SPOT, GridPosition { row: 2, col: 2 }, 160);
    let run = Run::load(&MIRROR, ID, &PREFABS, &input).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 2300);
    let mut slimes = BTreeMap::<u32, Vec<i64>>::new();
    for r in battle.trace().unwrap() {
        match &r.event {
            Event::Spawn {
                uid, prefab_key, ..
            } if prefab_key == SLIME => {
                slimes.insert(*uid, Vec::new());
            }
            Event::Damage { uid, before, .. } => {
                if let Some(hits) = slimes.get_mut(uid) {
                    hits.push(*before);
                }
            }
            _ => {}
        }
    }
    let hit: Vec<_> = slimes.values().filter(|h| h.len() > 1).collect();
    assert!(hit.len() > 1, "{slimes:?}");
    // Each starts at full HP although an earlier one was already damaged.
    assert!(
        hit.iter().all(|h| h[0] == hit[0][0] && h[1] < h[0]),
        "{slimes:?}"
    );
}
