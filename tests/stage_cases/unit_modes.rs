use crate::common::{
    CUT, DB, ID, LEVEL, MIRROR, PREFAB_DIR, PREFABS, Root, SABER, SLIME, export, only, replay,
};
use crate::modes::{add, copy, object};
use arknights_sim::stage::{
    Ability, Failure, GridPosition, Input, Member, Operation, PrefabData, ReferenceError,
    ReferenceProblem, Run, UnitMode, UnitRef,
};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;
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
    let file = std::path::Path::new(PREFAB_DIR).join(export::directory(kind)).join(format!("{key}.json"));
    read(file.to_str().unwrap())
}

/// These enemies and the records that `edit` returns, for [`Root::prefabs`] to lay over the shipped export.
pub(super) fn exported(enemies: &[&str], edit: impl Fn(&str, &str) -> Option<Value>) -> Root {
    /// An entry after its kind and key.
    type Entry = (String, String, Value);
    /// The digest of the schema, and the entries.
    static SHIPPED: LazyLock<(Value, Vec<Entry>)> = LazyLock::new(|| {
        let mut manifest = read(&format!("{PREFAB_DIR}/manifest.json"));
        let entries = manifest["prefabs"].as_array_mut().unwrap().iter_mut();
        let text = |entry: &Value, name: &str| entry[name].as_str().unwrap().to_owned();
        let entries = entries.map(|e| (text(e, "kind"), text(e, "key"), e.take()));
        let entries = entries.collect();
        (manifest["schema"].take(), entries)
    });
    let (schema, shipped) = &*SHIPPED;
    let root = Root::new();
    let mut entries = Vec::new();
    for (kind, key, entry) in shipped {
        let listed = kind == "enemy";
        if listed && !enemies.contains(&&**key) {
            continue;
        }
        let text = match edit(kind, key) {
            Some(record) => record.to_string(),
            None if listed => {
                std::fs::read_to_string(format!("{PREFAB_DIR}/prefabs/{kind}/{key}.json")).unwrap()
            }
            None => continue,
        };
        let mut entry = entry.clone();
        export::replace(&root, &mut entry, &text);
        entries.push(entry);
    }
    let manifest = export::manifest(schema.clone(), entries);
    export::save(&root, &manifest);
    root
}

/// The whole export, limited to some enemies, with the records that `edit` returns replaced: for what must
/// be missing in it, or another schema.
pub(super) fn whole_export(enemies: &[&str], edit: impl Fn(&str, &str) -> Option<Value>) -> Root {
    let root = Root::new();
    let mut manifest = read(&format!("{PREFAB_DIR}/manifest.json"));
    // Cases remove skeletons independently, so don't declare the complete snapshot's side tables.
    manifest["files"] = json!({});
    std::fs::create_dir(root.0.join("scenes")).unwrap();
    for file in ["schema.json", "scenes/heights.json"] {
        std::fs::copy(format!("{PREFAB_DIR}/{file}"), root.0.join(file)).unwrap();
    }
    let records = manifest["prefabs"].as_array_mut().unwrap();
    records.retain(|e| e["kind"] != "enemy" || enemies.contains(&e["key"].as_str().unwrap()));
    for group in records.chunk_by_mut(|a, b| a["kind"] == b["kind"]) {
        let kind = group[0]["kind"].as_str().unwrap().to_owned();
        let folder = export::directory(&kind);
        let dir = root.0.join(&folder);
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        let source = std::path::Path::new(PREFAB_DIR).join(folder);
        let edits: Vec<_> = group
            .iter()
            .map(|e| edit(&kind, e["key"].as_str().unwrap()))
            .collect();
        #[cfg(unix)]
        if edits.iter().all(Option::is_none) {
            std::os::unix::fs::symlink(source, dir).unwrap();
            continue;
        }
        std::fs::create_dir(&dir).unwrap();
        for (entry, changed) in group.iter_mut().zip(edits) {
            if let Some(record) = changed {
                export::replace(&root, entry, &record.to_string());
            } else {
                let file = format!("{}.json", entry["key"].as_str().unwrap());
                #[cfg(unix)]
                std::os::unix::fs::symlink(source.join(&file), dir.join(file)).unwrap();
                #[cfg(not(unix))]
                std::fs::copy(source.join(&file), dir.join(file)).unwrap();
            }
        }
    }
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
    let data = root.prefabs();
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
            skin: None,
            module: None,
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
fn real_unit_graphs_resolve() {
    for key in ENEMIES {
        assert!(!PREFABS.modes(key).unwrap().is_empty(), "{key}");
    }
}

/// Everything the reader makes of the units, and a battle that uses the loaded run.
fn observed(root: &Root) -> Vec<String> {
    let data = root.prefabs();
    // Phase 1 unlocks the talents of the first two.
    let members = [(SPOT, 1), (BUBBLE, 1), (RANG, 0), (DURIN, 0)].map(|(character, phase)| {
        let mut m = squad(character, GROUND, 160).squad.remove(0);
        m.phase = phase;
        m
    });
    let enemies = ENEMIES.map(|key| UnitRef::Enemy { key, level: 0 });
    let units = members.iter().map(UnitRef::Member).chain(enemies);
    let mut seen: Vec<_> = units
        .map(|unit| {
            let mut text = format!("{:?}", MIRROR.assemble(&data, unit).unwrap());
            // File offsets move with the permutation; compare the referenced pathIDs instead.
            if let UnitRef::Enemy { key, .. } = unit {
                let record: Vec<Value> =
                    serde_json::from_str(data.enemy_record(key).unwrap()).unwrap();
                for (i, object) in record.iter().enumerate() {
                    text = text.replace(
                        &format!("objects[{i}]."),
                        &format!("pathID[{}].", object[0]),
                    );
                }
            }
            text.replace(root.0.to_str().unwrap(), "")
        })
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
        data.admit_enemy(key).map_err(|error| {
            let failures = error.failures().iter().map(|failure| {
                let text = failure.to_string();
                text[text.find(key).unwrap()..].to_owned()
            });
            failures.collect::<Vec<_>>()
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
    let prefab = |kind: &str, key: &str| match kind {
        "enemy" => true,
        "character" => [SPOT, BUBBLE, RANG, DURIN].contains(&key),
        "skin" => key
            .strip_suffix("_defaultskin")
            .is_some_and(|id| [SPOT, BUBBLE, RANG, DURIN].contains(&id)),
        "tile" => matches!(
            key,
            "tile_road" | "tile_forbidden" | "tile_wall" | "tile_start" | "tile_end"
        ),
        "projectile" => matches!(key, "projectile_arrow" | "projectile_spot"),
        _ => false,
    };
    let permuted = |permute: &dyn Fn(&mut Vec<Value>)| {
        let root = exported(&ENEMIES, |kind, key| {
            let mut r = prefab(kind, key).then(|| record(kind, key))?;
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
        let actual = permuted(permute);
        assert_eq!(actual.len(), expected.len());
        for (index, (got, want)) in actual.iter().zip(&expected).enumerate() {
            assert_eq!(got, want, "observation {index}");
        }
    }
}

#[track_caller]
fn broken(key: &str, record: &Value, expected: (&str, i32, i64, ReferenceProblem)) -> String {
    let (root, data) = edited(&[key, SLIME], "enemy", key, record);
    let failure = only(data.modes(key));
    let message = failure.to_string();
    let Failure::Reference(e) = failure else {
        panic!("{key}: expected a reference error");
    };
    let (path, file_id, path_id, problem) = expected;
    assert_eq!(
        e,
        ReferenceError {
            file: root.0.join(format!("prefabs/enemy/{key}.json")),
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

    // A broken skin reports the same error on first use.
    let mut skin = record("skin", "char_284_spot_defaultskin");
    let last = skin.as_array_mut().unwrap().pop().unwrap();
    let root = exported(&[SLIME], |kind, key| {
        ((kind, key) == ("skin", "char_284_spot_defaultskin")).then(|| skin.clone())
    });
    let data = root.prefabs();
    let Failure::Reference(e) = only(data.modes(SPOT)) else {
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
fn a_slot_does_not_determine_the_class_of_its_ability() {
    // The slot and the class are independent.
    let mut r = record("character", SPOT);
    *field(mode0(&mut r), "_combat") = json!([0, 6405633531981111114i64]);
    let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, &r);
    let unit = Run::load(&MIRROR, ID, &data, &squad(SPOT, GROUND, 30));
    unit.unwrap();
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
    let mode = &unit.modes[0];
    assert!(mode.unsupported.is_none(), "{:?}", mode.unsupported);
    assert_eq!(ability(&mode.definition.attack), Some((1, "RangedHeal")));
    // As the heal that it is, it requests Skill, not Attack. Only a declared Skill needs a bake.
    let animator = crate::skills::component(&mut r, "Torappu.Battle.SingleSpineAnimator");
    field(animator, "_animations")
        .as_array_mut()
        .unwrap()
        .push(json!(["Skill", "Skill", 0, "3f800000", 0]));
    let (_root, data) = edited(&YOKAI_ENEMIES, "enemy", YOKAI, &r);
    let unit = MIRROR
        .assemble(
            &data,
            UnitRef::Enemy {
                key: YOKAI,
                level: 0,
            },
        )
        .unwrap();
    let error = unit.modes[0].unsupported.as_ref().unwrap().to_string();
    let expected = "enemy_1005_yokai.Skill.duration: require this clip";
    assert!(error.contains(expected), "{error}");

    // The same component may occupy both slots.
    let mut r = record("enemy", YOKAI);
    let mode = mode0(&mut r);
    *field(mode, "_attack") = field(mode, "_combat").clone();
    let (_root, data) = edited(&YOKAI_ENEMIES, "enemy", YOKAI, &r);
    Run::load(&MIRROR, YOKAI_STAGE, &data, &Input::default()).unwrap();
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
            Event::Create { uid, key, .. } if key == YOKAI => Some(*uid),
            _ => None,
        })
        .collect();
    assert!(
        events()
            .any(|e| matches!(e, Event::Modify { uid, target_type: 0, .. } if yokai.contains(uid))),
        "yokai must stay hittable"
    );
    assert!(!events().any(|e| matches!(e, Event::Cast { uid, .. } if yokai.contains(uid))));

    // A clip with no markers is distinct from a missing skeleton.
    let mut bake = record("bake", SLIME);
    bake["events"] = json!([]);
    let (_root, data) = edited(&YOKAI_ENEMIES, "bake", SLIME, &bake);
    let run = Run::load(&MIRROR, YOKAI_STAGE, &data, &input).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 2900);
    assert!(
        battle
            .trace()
            .unwrap()
            .iter()
            .any(|r| matches!(&r.event, Event::Create { key, .. } if key == SLIME))
    );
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
    *field(unit.unwrap(), "_specificBlockMask") = json!(8);
    let (_root, data) = edited(&[SABER], "enemy", SABER, &r);
    let error = data.admit_enemy(SABER).unwrap_err().to_string();
    assert_eq!(unsupported(&data), Some(error));
}

#[test]
fn an_operator_can_share_an_attack_with_its_combat_slot() {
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
    for slot in [attack, combat] {
        *field(mode0(&mut r), "_combat") = slot;
        load(&r).unwrap();
    }
    // A reference is resolved by PPtr, including a component under another mode.
    *field(mode0(&mut r), "_combat") = other;
    load(&r).unwrap();
    // Nothing switches the object of a mode that the unit does not list.
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Character");
    let modes = field(unit.unwrap(), "_modes").as_array_mut().unwrap();
    modes.truncate(1);
    load(&r).unwrap();
}

/// The cut of [`ID`] with the tables a squad needs and enough cost. [`Root::data`] adds the operators.
pub(super) fn squad_cut() -> Value {
    static SQUAD: LazyLock<Value> = LazyLock::new(|| {
        let mut cut = CUT.clone();
        let ranges = "excel/range_table.json";
        cut[ranges] = read(&format!("data/gamedata/{ranges}"));
        cut[LEVEL]["options"]["initialCost"] = json!(98);
        cut
    });
    SQUAD.clone()
}

#[test]
fn an_enemy_without_an_attack_slot_never_attacks_from_move() {
    let mut cut = squad_cut();
    for enemy in cut[DB]["enemies"].as_array_mut().unwrap() {
        enemy["value"][0]["enemyData"]["rangeRadius"] = json!({"m_defined": true, "m_value": 9.0});
    }
    let root = Root::write(&cut);
    let data = root.data();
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
    let enemies = events().filter_map(|e| match e {
        Event::Create { uid, .. } => Some(*uid),
        _ => None,
    });
    let enemies: Vec<_> = enemies.collect();
    assert!(!enemies.is_empty());
    // ATTACK is state 2; only a move search enters it.
    assert!(
        !events()
            .any(|e| matches!(e, Event::UnitState { uid, to: 2, .. } if enemies.contains(uid)))
    );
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
    // Each switch joins the talent's board with the skill's; the scale is one, and these two of its
    // own switches limit it.
    for (switch, scaled) in [
        ("_influenceSkillBlackboard", 0),
        ("_applyBlackboardBySkill", 0),
        ("_applyStrBlackboardBySkill", 0),
        ("_scaleCertainKeyFlag", 1),
        ("_scaleCertainMode", 1),
    ] {
        let mut r = r.clone();
        *field(&mut r[at], "_applyTalentScale") = json!(scaled);
        *field(&mut r[at], switch) = json!(1);
        let (_root, data) = edited(&[SLIME], "character", SPOT, &r);
        (m.skill, m.skill_level) = (-1, 0);
        let unit = MIRROR.assemble(&data, UnitRef::Member(&m)).unwrap();
        assert!(unit.talents.is_empty() && unit.unresolved.is_empty());

        (m.skill, m.skill_level) = (0, 1);
        let unit = MIRROR.assemble(&data, UnitRef::Member(&m)).unwrap();
        assert_eq!(unit.talents[0].definition.attack_modes, [1]);
        assert!(
            unit.unresolved.is_empty(),
            "{switch}: {:?}",
            unit.unresolved
        );
    }
}

#[test]
fn common_general_and_trait_slots_keep_their_component_and_skip_nulls() {
    let m = squad(SPOT, GROUND, 30);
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
    for record in [&general, &common, &own] {
        let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, record);
        let unit = MIRROR
            .assemble(&data, UnitRef::Member(&m.squad[0]))
            .unwrap();
        let id = heal[1].as_i64().unwrap();
        if record == &general {
            let abilities = &unit.modes[0].definition.general;
            assert_eq!(
                abilities.iter().map(|a| a.path_id).collect::<Vec<_>>(),
                [id]
            );
        } else {
            let slot = if record == &common {
                "_commonAbilities[1]"
            } else {
                "_traitAbility"
            };
            let bound = unit.abilities.iter().find(|a| a.field == slot).unwrap();
            assert_eq!(bound.ability.path_id, id);
        }
        Run::load(&MIRROR, ID, &data, &m).unwrap();
    }
    let mut null = original;
    *field(mode0(&mut null), "_generalAbilities") = json!([[0, 0]]);
    let (_root, data) = edited(&[SLIME, SABER], "character", SPOT, &null);
    Run::load(&MIRROR, ID, &data, &m).unwrap();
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
            Event::Create { uid, key, .. } if key == SLIME => {
                slimes.insert(*uid, Vec::new());
            }
            Event::Hp { uid, before, after } if after < before => {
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
