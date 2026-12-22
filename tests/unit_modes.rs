mod common;

use arknights_sim::stage::{
    Ability, GameData, GridPosition, Input, LoadError, Member, Operation, PrefabData,
    ReferenceError, ReferenceProblem, Run, UnitMode, UnitRef,
};
use arknights_sim::trace::Event;
use common::{CUT, DB, ID, LEVEL, MIRROR, PREFAB_DIR, PREFABS, Root, SABER, SLIME, export, replay};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};

const SPOT: &str = "char_284_spot";
const RANG: &str = "char_503_rang";
const YOKAI: &str = "enemy_1005_yokai";
const NCBOW: &str = "enemy_1003_ncbow_2";
const SGSHOT: &str = "enemy_10011_sgshot";
const MOCOCK: &str = "enemy_1028_mocock";
const HIGHLAND: GridPosition = GridPosition { row: 5, col: 7 };
const GROUND: GridPosition = GridPosition { row: 3, col: 5 };
const MODE: &str = "Torappu.Battle.UnitMode";

fn read(path: &str) -> Value {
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

fn field<'a>(object: &'a mut Value, name: &str) -> &'a mut Value {
    let fields = &FIELDS[object[1].as_str().unwrap()];
    let index = fields.iter().position(|f| f == name).unwrap();
    &mut object[2][index]
}

fn index(record: &Value, id: &Value) -> usize {
    let objects = record.as_array().unwrap();
    objects.iter().position(|o| o[0] == *id).unwrap()
}

/// The UnitMode object of mode 0.
fn mode0(record: &mut Value) -> &mut Value {
    let objects = record.as_array_mut().unwrap();
    let unit = objects
        .iter_mut()
        .find(|o| FIELDS[o[1].as_str().unwrap()].contains(&"_modes".into()))
        .unwrap();
    let id = field(unit, "_modes")[0][1].clone();
    objects.iter_mut().find(|o| o[0] == id).unwrap()
}

fn record(kind: &str, key: &str) -> Value {
    read(&format!("{PREFAB_DIR}/{kind}/{key}.json"))
}

/// The real export, limited to some enemies, with one record replaced.
fn edited(enemies: &[&str], kind: &str, key: &str, record: &Value) -> (Root, PrefabData) {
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
        if (k, name) == (kind, key) {
            export::replace(&root, e, &record.to_string());
        } else {
            std::fs::copy(format!("{PREFAB_DIR}/{file}"), root.0.join(file)).unwrap();
        }
        true
    });
    export::save(&root, &manifest);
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

/// Reverses siblings at every level; the record stays in pre-order.
fn mirror(record: &Value, go: usize, out: &mut Vec<Value>) {
    let mut links = record[go][2][0].as_array().unwrap().iter();
    let start = out.len();
    out.push(record[go].clone());
    let ids = links.by_ref().map(|pair| &pair[0][1]);
    out.extend(ids.map(|id| record[index(record, id)].clone()));
    let transform = out[start..]
        .iter()
        .position(|o| o[1] == "Transform")
        .unwrap();
    let children = field(&mut out[start + transform], "m_Children");
    children.as_array_mut().unwrap().reverse();
    for child in children.as_array().unwrap().clone() {
        let mut transform = record[index(record, &child[1])].clone();
        let owner = field(&mut transform, "m_GameObject")[1].clone();
        mirror(record, index(record, &owner), out);
    }
}

#[test]
fn record_order_does_not_change_the_modes() {
    for (kind, key) in [
        ("character", SPOT),
        ("enemy", NCBOW),
        ("enemy", SGSHOT),
        ("enemy", YOKAI),
    ] {
        let source = record(kind, key);
        let mut objects = Vec::new();
        mirror(&source, 0, &mut objects);
        let mirrored = Value::from(objects);
        let modes = |r: &Value| -> Vec<Value> {
            let all = r.as_array().unwrap().iter();
            let of_mode = all.filter(|o| o[1] != "GameObject" && o[1] != "Transform");
            of_mode.map(|o| o[0].clone()).collect()
        };
        assert_ne!(modes(&source), modes(&mirrored), "{key}");
        let (_root, data) = edited(&[NCBOW, SGSHOT, YOKAI], kind, key, &mirrored);
        assert_eq!(
            data.modes(key).unwrap(),
            PREFABS.modes(key).unwrap(),
            "{key}"
        );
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
    // The failure stays with its unit.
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
        let field = format!("objects[{unit}].Torappu.Battle.Enemy._modes[]");
        broken(NCBOW, &r, (&field, 0, id, problem));
    }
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
    let mut r = record("character", SPOT);
    *field(mode0(&mut r), "_attack") = json!([0, 6405633531981111114i64]);
    let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, &r);
    let error = Run::load(&MIRROR, ID, &data, &squad(SPOT, GROUND, 30));
    let error = error.err().unwrap().to_string();
    assert!(
        error.contains("_attack Torappu.Battle.Abilities.RangedHeal"),
        "{error}"
    );

    // An inert Attack slot would still have to search, so it is not an empty one.
    let mut r = record("enemy", YOKAI);
    let mode = mode0(&mut r);
    *field(mode, "_attack") = field(mode, "_combat").clone();
    let (_root, data) = edited(&YOKAI_ENEMIES, "enemy", YOKAI, &r);
    let error = Run::load(&MIRROR, YOKAI_STAGE, &data, &Input::default());
    let error = error.err().unwrap().to_string();
    assert!(
        error.contains("_combat Torappu.Battle.Abilities.EmptyAnimatedAbility"),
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
fn different_slots_load_without_a_squad_and_are_rejected_with_one() {
    let load = |input: &Input| Run::load(&MIRROR, "main_04-02", &PREFABS, input);
    load(&Input::default()).unwrap();
    let error = load(&squad(RANG, HIGHLAND, 30))
        .err()
        .expect("a squad cannot meet two different abilities yet")
        .to_string();
    for part in [
        NCBOW,
        "_combat [0,2792975598212785165]",
        "_attack [0,6484061600346907661]",
    ] {
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn an_enemy_without_an_attack_slot_never_attacks_from_move() {
    let mut cut = CUT.clone();
    for (file, key) in [
        ("excel/character_table.json", Some(RANG)),
        ("excel/range_table.json", None),
        ("excel/favor_table.json", None),
    ] {
        let table = read(&format!("data/{file}"));
        cut[file] = key.map_or(table.clone(), |k| json!({ k: table[k] }));
    }
    let summary = "map_camera_views/summary.json";
    cut[summary] = read(&format!("data/{summary}"));
    cut[LEVEL]["options"]["initialCost"] = json!(98);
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
    for (record, at) in [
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
    let expected = format!("{SPOT}.skchr_spot_1 level 1 prefab skchr_spot_1: require");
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
