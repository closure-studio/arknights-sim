use crate::common::export::{duplicate_root_component, export, replace, save};
use crate::common::{PREFAB_DIR, PREFABS, Root, SABER, SLIME, fnv1a64, only};
use arknights_sim::stage::{
    ADMISSION_RULES, AssetKind, Failure, LoadError, PrefabData, ReferenceProblem,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[test]
fn admitted_keys_and_first_failures_match_the_census() {
    let keys: Vec<_> = PREFABS.enemy_keys().collect();
    assert_eq!(keys.len(), 2245);
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
    let mut failures = [0; ADMISSION_RULES.len()];
    let mut admitted = Vec::new();
    for key in keys {
        match PREFABS.admit_enemy(key) {
            Ok(()) => admitted.push(key),
            Err(error) => {
                let rules = error.failures().iter().map(|failure| match failure {
                    Failure::Admission { rule, .. } => *rule,
                    other => panic!("{key}: {other}"),
                });
                failures[rules.min().unwrap() - 1] += 1;
            }
        }
    }
    assert_eq!(admitted.len(), 129);
    assert_eq!(
        failures,
        [
            317, 7, 7, 3, 0, 145, 0, 4, 40, 9, 135, 3, 17, 41, 11, 0, 1, 189, 1187, 0, 0, 0
        ]
    );
}

#[test]
fn every_manifest_tile_has_a_record() {
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{PREFAB_DIR}/manifest.json")).unwrap()).unwrap();
    let mut count = 0;
    for entry in manifest["prefabs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "tile")
    {
        let key = entry["key"].as_str().unwrap();
        assert!(PREFABS.tile_record(key).is_some(), "{key}");
        count += 1;
    }
    assert_eq!(count, 124);
}

#[test]
fn real_directory_with_unread_json_opens_and_manifest_names_its_digest() {
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{PREFAB_DIR}/manifest.json")).unwrap()).unwrap();
    let unread = fs::read(format!("{PREFAB_DIR}/unread.json")).unwrap();
    assert_eq!(manifest["unread"], format!("{:016x}", fnv1a64(&unread)));
    PrefabData::open(Path::new(PREFAB_DIR)).unwrap();
}

#[test]
fn records_preserve_exact_bytes_even_when_rejected() {
    for (kind, key, text) in [
        ("enemy", SABER, PREFABS.enemy_record(SABER)),
        (
            "enemy",
            "enemy_1334_ristar",
            PREFABS.enemy_record("enemy_1334_ristar"),
        ),
        ("tile", "tile_acempty", PREFABS.tile_record("tile_acempty")),
        ("tile", "edge", PREFABS.tile_record("edge")),
    ] {
        let bytes = fs::read(format!("{PREFAB_DIR}/{kind}/{key}.json")).unwrap();
        assert_eq!(text.unwrap().as_bytes(), bytes, "{key}");
    }
    assert!(PREFABS.admit_enemy("enemy_1334_ristar").is_err());
    assert_eq!(PREFABS.enemy_record("enemy_missing"), None);
    assert_eq!(PREFABS.tile_record("tile_missing"), None);
}

#[track_caller]
fn rejected(data: &PrefabData, dir: &Path, key: &str, column: &str, expected: usize) {
    let error = data.admit_enemy(key).unwrap_err();
    match &error.failures()[0] {
        Failure::Admission {
            file, path, rule, ..
        } => {
            assert_eq!(*file, dir.join(format!("enemy/{key}.json")));
            assert_eq!(*path, format!("enemy {key} {column}"));
            assert_eq!(*rule, expected, "{key} {column}");
        }
        other => panic!("{key} {column}: expected {expected}, got {other:?}"),
    }
}

const SCRIPTS: usize = 1;
const ANIMATOR: usize = 14;
const HOLDER: usize = 16;
const BELOW: usize = 17;
const CLASSES: usize = 19;
const SIGNATURE: usize = 18;
const BODY: usize = 22;
const DELAY: usize = 6;
const MOUNT: usize = 15;

fn enemy_field(name: &str) -> usize {
    let schema: Value =
        serde_json::from_slice(&fs::read(format!("{PREFAB_DIR}/schema.json")).unwrap()).unwrap();
    let enemy = schema
        .as_array()
        .unwrap()
        .iter()
        .find(|ty| ty["type"] == "Torappu.Battle.Enemy")
        .unwrap();
    enemy["tree"][3]
        .as_array()
        .unwrap()
        .iter()
        .position(|field| field[1] == name)
        .unwrap()
}

#[test]
fn invalid_side_is_a_record_error() {
    let index = enemy_field("_sideTypeIndex");
    let mut record = saber();
    for value in [json!(-1), json!(3), json!(4), json!("1")] {
        record[2][2][index] = value;
        record_shape(&record, "objects[2].Torappu.Battle.Enemy._sideTypeIndex");
    }
    record[2][2].as_array_mut().unwrap().truncate(index);
    record_shape(&record, "objects[2].Torappu.Battle.Enemy._sideTypeIndex");
}

#[test]
fn unsupported_side_fails_rule_20() {
    let index = enemy_field("_sideTypeIndex");
    let mut record = saber();
    for side in [0, 2] {
        record[2][2][index] = json!(side);
        rejects_edit(&record, "_sideTypeIndex", 20);
    }
}

#[test]
fn special_block_configuration_fails_rule_21() {
    let yin_yang = json!([["buff_yin", "buff_yin"], ["buff_yang", "buff_yang"]]);
    for (field, value) in [
        ("_specificBlockMask", json!(2)),
        ("_ignoreBlockMode", json!(1)),
        ("_specialBlockCondition", json!([1, yin_yang, []])),
        (
            "_specialBlockCondition",
            json!([3, [], ["SANDBOX_FACTORY"]]),
        ),
        ("_specialBlockCondition", json!([1, [], []])),
        ("_specialBlockCondition", json!([0, yin_yang, []])),
        (
            "_specialBlockCondition",
            json!([0, [], ["SANDBOX_FACTORY"]]),
        ),
    ] {
        let mut record = saber();
        record[2][2][enemy_field(field)] = value;
        rejects_edit(&record, field, 21);
    }
}

#[test]
fn malformed_block_configuration_is_a_record_error() {
    for (field, value, member) in [
        ("_specificBlockMask", json!("0"), ""),
        ("_ignoreBlockMode", json!(256), ""),
        ("_specialBlockCondition", json!(["0", [], []]), "._type"),
        (
            "_specialBlockCondition",
            json!([0, 0, []]),
            "._buffKeyPairs",
        ),
        ("_specialBlockCondition", json!([0, []]), "._filterTags"),
    ] {
        let mut record = saber();
        record[2][2][enemy_field(field)] = value;
        let path = format!("objects[2].Torappu.Battle.Enemy.{field}");
        record_shape(&record, &format!("{path}{member}"));
        record[2][2]
            .as_array_mut()
            .unwrap()
            .truncate(enemy_field(field));
        // A shorter record also lacks later fields; the first one read is reported.
        record_shape(&record, &path);
    }
}

#[test]
fn real_rejections_name_the_first_failing_column_and_class() {
    for (key, column, rule) in [
        ("enemy_1334_ristar", "rootScripts", SCRIPTS),
        ("enemy_10072_mpprhd", "rootComponents", 2),
        ("enemy_1013_airdrp_2", "delayToBorn", DELAY),
        ("enemy_10015_sgbird", "signature", SIGNATURE),
        (
            "enemy_1014_rogue",
            "components Torappu.Battle.Abilities.MultiMeleeAttack",
            CLASSES,
        ),
        ("enemy_1018_aoemag", "components BoxCollider2D", CLASSES),
    ] {
        rejected(&PREFABS, Path::new(PREFAB_DIR), key, column, rule);
    }
}

fn saber() -> Value {
    serde_json::from_str(PREFABS.enemy_record(SABER).unwrap()).unwrap()
}

fn open_saber(record: &Value) -> (Root, Result<PrefabData, LoadError>) {
    let (root, mut manifest) = export(&[SABER], &[]);
    replace(&root, &mut manifest["prefabs"][0], &record.to_string());
    save(&root, &manifest);
    let data = PrefabData::open(&root.0);
    (root, data)
}

#[track_caller]
fn rejects_edit(record: &Value, column: &str, rule: usize) {
    let (root, data) = open_saber(record);
    rejected(&data.unwrap(), &root.0, SABER, column, rule);
}

#[test]
fn birth_and_link_edits_report_exact_rules() {
    // [object, 2, field, ...] slots from the saber record and schema.json.
    for (pointer, value, column, rule) in [
        ("/0/2/4", json!(false), "rootActive", 3),
        ("/1/2/1/0", json!("3f000000"), "rootRotation", 4),
        ("/1/2/3/2", json!("40000000"), "rootScale", 5),
        ("/2/2/37", json!(1), "onlyDelayToBornOnTileStart", 7),
        ("/2/2/37", json!(2), "onlyDelayToBornOnTileStart", 7),
        ("/2/2/44", json!(1), "idleWhenBorn", 8),
        ("/2/2/45", json!(1), "canNotExit", 9),
        ("/2/2/30", json!(1), "useSpecificReachExitAnim", 10),
        ("/2/2/29", json!(1), "useSpecificDeadAnim", 11),
        ("/2/2/48", json!(1), "alwaysCheckCurrentPoint", 12),
        ("/2/2/34", json!(1), "useSpineLikeHeightUpdate", 13),
        ("/13/2/3/0", json!("40000000"), "belowHolder", BELOW),
    ] {
        let mut record = saber();
        *record.pointer_mut(pointer).unwrap() = value;
        rejects_edit(&record, column, rule);
    }
}

#[test]
fn animator_and_skeleton_must_resolve_locally() {
    let mut wrong = saber();
    wrong[2][2][4] = json!([0, wrong[7][0]]);
    rejects_edit(&wrong, "animator", ANIMATOR);
    for (object, field, column, rule) in [(2, 4, "animator", ANIMATOR), (8, 11, "mount", MOUNT)] {
        let mut record = saber();
        record[object][2][field][0] = json!(1);
        let (_root, data) = open_saber(&record);
        match only(data.unwrap().admit_enemy(SABER)) {
            Failure::Reference(e) => assert_eq!(e.problem, ReferenceProblem::External),
            other => panic!("expected an external reference, got {other:?}"),
        }
        record[object][2][field] = json!([0, 0]);
        rejects_edit(&record, column, rule);
    }
}

#[test]
fn duplicate_enemy_and_unknown_script_are_not_admitted() {
    let mut duplicate = saber();
    duplicate_root_component(&mut duplicate, 2);
    rejects_edit(&duplicate, "rootScripts", SCRIPTS);

    let mut record = saber();
    // Use the complete unknown script from an exported record, on a non-root node.
    let source: Vec<Value> =
        serde_json::from_str(PREFABS.enemy_record("enemy_1579_nstmom").unwrap()).unwrap();
    let class = "md4:00000000000000000000000000000000";
    let mut script = source.into_iter().find(|o| o[1] == class).unwrap();
    script[2][0] = json!([0, record[38][0]]);
    record[38][2][0]
        .as_array_mut()
        .unwrap()
        .push(json!([[0, script[0]]]));
    record.as_array_mut().unwrap().push(script);
    rejects_edit(&record, &format!("components {class}"), CLASSES);
}

#[test]
fn mount_requires_exactly_three_nodes_below_root() {
    let mut shallow = saber();
    // Remove FaceSwitcher and connect Graphic directly to Spine.
    shallow[7][2][4] = json!([[0, shallow[13][0]]]);
    shallow[13][2][5] = json!([0, shallow[7][0]]);
    shallow[8][2][12] = json!([0, 0]);
    shallow.as_array_mut().unwrap().drain(9..12);
    rejects_edit(&shallow, "mount", MOUNT);

    let mut deep = saber();
    // Reparent Graphic under the otherwise empty Effects sibling, retaining preorder.
    assert_eq!(deep[36][2][2], "Effects");
    let effects = deep[1][2][4].as_array_mut().unwrap().remove(3);
    deep[7][2][5] = effects.clone();
    deep[37][2][4] = json!([deep[1][2][4][0]]);
    deep[1][2][4][0] = effects;
    deep.as_array_mut().unwrap()[6..38].rotate_right(2);
    rejects_edit(&deep, "mount", MOUNT);
}

#[test]
fn nonzero_spine_offset_distinguishes_exact_and_inexact_mounts() {
    let mut record = saber();
    // Graphic otherwise rotates/scales the offset before rule 17 can see it.
    record[7][2][1] = record[10][2][1].clone();
    record[7][2][3] = record[10][2][3].clone();
    open_saber(&record).1.unwrap().admit_enemy(SABER).unwrap();
    record[13][2][2][0] = json!("3dcccccd");
    rejects_edit(&record, "belowHolder", BELOW);
    record[10][2][3][0] = json!("40000000");
    rejects_edit(&record, "mount", MOUNT);
}

#[test]
fn animator_holder_must_be_the_same_graphic_not_a_namesake() {
    let mut record = saber();
    assert_eq!(record[21][2][2], "Default");
    record[21][2][2] = json!("Graphic");
    let link = record[6][2][0].as_array_mut().unwrap().remove(1);
    record[21][2][0].as_array_mut().unwrap().push(link);
    record[8][2][0] = json!([0, record[21][0]]);
    record.as_array_mut().unwrap()[8..24].rotate_left(1);
    rejects_edit(&record, "holder", HOLDER);
}

#[test]
fn signature_requires_each_shared_constant_and_a_witnessed_tuple() {
    for (object, slot, bad) in [
        (3, 6, json!("3f000000")), // _halfBodyWidth
        (2, 41, json!(2)),         // _blockVolume
        (4, 5, json!("40000000")), // m_Mass
        (5, 8, json!("3f000000")), // m_Radius
        (5, 4, json!(false)),      // m_IsTrigger
        (4, 1, json!(2)),
        (4, 1, json!(-1)),         // m_BodyType
        (3, 4, json!("40000000")), // _steeringFactor
    ] {
        let mut record = saber();
        record[object][2][slot] = bad;
        rejects_edit(&record, "signature", SIGNATURE);
    }
}

#[test]
fn a_body_that_a_push_would_move_otherwise_is_refused_by_field() {
    for (slot, bad, field) in [
        (2, json!(false), "m_Simulated"),
        (4, json!(true), "m_UseAutoMass"),
        (6, json!("3f000000"), "m_LinearDrag"),
        (8, json!("3f800000"), "m_GravityScale"),
        (10, json!(1), "m_Interpolate"),
        (13, json!(0), "m_Constraints"),
    ] {
        let mut record = saber();
        record[4][2][slot] = bad;
        rejects_edit(&record, field, BODY);
    }
    let capsule = |r: &Value| {
        let objects = r.as_array().unwrap();
        objects.iter().position(|o| o[1] == "CapsuleCollider2D")
    };
    for (slot, bad) in [
        (4, json!(true)),                     // m_IsTrigger
        (7, json!(["00000000", "00000000"])), // m_Offset
        (8, json!(["3f800000", "3f800000"])), // m_Size
        (9, json!(1)),                        // m_Direction
    ] {
        let mut record = saber();
        let index = capsule(&record).unwrap();
        record[index][2][slot] = bad;
        rejects_edit(&record, "CapsuleCollider2D", BODY);
    }
}

#[test]
fn mount_failure_precedes_wrong_holder() {
    let mut record = saber();
    // Move the animator from Graphic to FaceSwitcher, keeping component order and both links valid.
    let link = record[6][2][0].as_array_mut().unwrap().remove(1);
    record[9][2][0].as_array_mut().unwrap().push(link);
    record[8][2][0] = json!([0, record[9][0]]);
    record.as_array_mut().unwrap()[8..12].rotate_left(1);
    rejects_edit(&record, "holder", HOLDER);
    record[12][2][2] = json!("WrongSpine");
    rejects_edit(&record, "mount", MOUNT);
}

#[test]
fn signed_zero_is_numeric_for_rotation_and_links_but_bitwise_for_delay_and_holder() {
    let mut record = saber();
    for x in ["00000000", "80000000"] {
        record[1][2][1] = json!([x, x, x, "3f800000"]);
        for (i, name) in [(10usize, "FaceSwitcher"), (13, "Spine")] {
            assert_eq!(record[i][1], "Transform");
            assert_eq!(record[i - 1][1], "GameObject");
            assert_eq!(record[i - 1][2][2], name);
            assert_eq!(record[i][2][0], json!([0, record[i - 1][0]]));
            record[i][2][2] = json!([x, x, x]);
        }
        open_saber(&record).1.unwrap().admit_enemy(SABER).unwrap();
    }
    let mut birth = saber();
    birth[2][2][36] = json!("80000000");
    rejects_edit(&birth, "delayToBorn", DELAY);
    let mut holder = saber();
    holder[7][2][2][0] = json!("80000000");
    rejects_edit(&holder, "signature", SIGNATURE);
}

#[track_caller]
fn shape(result: Result<PrefabData, LoadError>, expected: &Path, field: &str) -> &'static str {
    match only(result) {
        Failure::Shape {
            file,
            path,
            expected: forms,
        } => {
            assert_eq!(file, expected);
            assert_eq!(path, field);
            forms
        }
        Failure::Unread { file, path } => {
            assert_eq!(file, expected);
            assert_eq!(path, field);
            "known field"
        }
        other => panic!("{expected:?}:{field}: expected Shape, got {other:?}"),
    }
}

fn missing(root: &Root, file: &Path) {
    fs::remove_file(file).unwrap();
    match only(PrefabData::open(&root.0)) {
        Failure::Read { path, source } => {
            assert_eq!(path, file);
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("expected Read, got {other:?}"),
    }
}

#[test]
fn missing_manifest_and_schema_report_the_unreadable_file() {
    for file in ["manifest.json", "schema.json"] {
        let (root, manifest) = export(&[SABER], &[]);
        save(&root, &manifest);
        missing(&root, &root.0.join(file));
    }
}

#[test]
fn missing_corrupt_and_rehashed_invalid_json_are_distinct() {
    let (root, mut manifest) = export(&[SABER], &[]);
    save(&root, &manifest);
    let record = root.0.join(format!("enemy/{SABER}.json"));
    missing(&root, &record);
    replace(&root, &mut manifest["prefabs"][0], "[");
    shape(
        PrefabData::open(&root.0),
        &root.0.join("manifest.json"),
        "prefabs[0].fnv1a64",
    );
    save(&root, &manifest);
    match only(PrefabData::open(&root.0)) {
        Failure::Syntax { path, .. } => assert_eq!(path, record),
        other => panic!("expected Syntax, got {other:?}"),
    }
}

#[test]
fn manifest_shape_names_the_bad_field() {
    let (root, original) = export(&[SABER, SLIME], &["edge"]);
    let check = |m: &Value, path: &str| {
        save(&root, m);
        shape(
            PrefabData::open(&root.0),
            &root.0.join("manifest.json"),
            path,
        )
    };
    for (pointer, path) in [
        ("/format", "format"),
        ("/schema", "schema"),
        ("/prefabs/0/kind", "prefabs[0].kind"),
    ] {
        let mut m = original.clone();
        *m.pointer_mut(pointer).unwrap() = json!("invalid");
        check(&m, path);
    }
    const KIND_FORMS: &str =
        "bake, character, enemy, module, projectile, skill, skin, spine or tile";
    for key in ["a/b", "a b", ""] {
        let mut m = original.clone();
        m["prefabs"][0]["key"] = json!(key);
        check(&m, "prefabs[0].key");
    }
    for kind in ["Enemy", "spines", "absent", "unread", ""] {
        let mut m = original.clone();
        m["prefabs"][0]["kind"] = json!(kind);
        assert_eq!(check(&m, "prefabs[0].kind"), KIND_FORMS, "{kind}");
    }
    let mut extra = original.clone();
    extra["absent"] = json!([{"cab": "CAB-0", "pathID": 1}]);
    for unread in [
        json!("0000000000000000"),
        json!("not a digest"),
        json!(null),
        json!(-1),
        json!([{"bundle": "anon/x.bin", "pathID": 1}]),
        json!({"unread.json": 1}),
    ] {
        extra["unread"] = unread;
        save(&root, &extra);
        PrefabData::open(&root.0).unwrap();
    }
    extra["future"] = Value::Null;
    check(&extra, "future");
    let mut missing = original.clone();
    missing.as_object_mut().unwrap().remove("prefabs").unwrap();
    check(&missing, "prefabs");
    let mut duplicate = original.clone();
    duplicate["prefabs"][1] = duplicate["prefabs"][0].clone();
    check(&duplicate, "prefabs[1].key");
    for (i, late) in [(1, &[1][..]), (2, &[1, 2])] {
        let mut reversed = original.clone();
        reversed["prefabs"].as_array_mut().unwrap().swap(0, i);
        save(&root, &reversed);
        let error = PrefabData::open(&root.0).err().unwrap();
        assert_eq!(error.failures().len(), late.len(), "{error}");
        for (failure, i) in error.failures().iter().zip(late) {
            let path = format!("prefabs[{i}].key: expected strictly increasing");
            assert!(failure.to_string().contains(&path), "{failure}");
        }
    }
}

#[track_caller]
fn record_shape(record: &Value, path: &str) {
    let (root, result) = open_saber(record);
    shape(result, &root.0.join(format!("enemy/{SABER}.json")), path);
}

#[test]
fn hierarchy_requires_reciprocal_links_that_reach_every_record_once() {
    let source = saber();
    let id = |i: usize| source[i][0].clone();
    // Record 7 is the Transform of the root's first child.
    assert_eq!(source[1][2][4][0], json!([0, id(7)]));
    let edit = |edits: &[(&str, Value)], path: &str| {
        let mut record = saber();
        for (pointer, value) in edits {
            *record.pointer_mut(pointer).unwrap() = value.clone();
        }
        record_shape(&record, path);
    };
    let mut twice = source[1][2][4].clone();
    twice.as_array_mut().unwrap().push(json!([0, id(7)]));
    edit(&[("/1/2/4", twice)], "objects[6].GameObject");
    let mut twice = source[0][2][0].clone();
    twice.as_array_mut().unwrap().push(json!([[0, id(2)]]));
    edit(&[("/0/2/0", twice)], "objects[2].Torappu.Battle.Enemy");
    edit(
        &[("/2/2/0", json!([0, id(6)]))],
        "objects[2].Torappu.Battle.Enemy.m_GameObject",
    );
    // Its father does not list it, or lists it although it names another.
    let mut fewer = source[1][2][4].clone();
    fewer.as_array_mut().unwrap().remove(0);
    edit(&[("/1/2/4", fewer.clone())], "objects[6].GameObject");
    edit(
        &[("/7/2/5", json!([0, id(7)]))],
        "objects[7].Transform.m_Father",
    );
    // A cycle beside the root.
    edit(
        &[
            ("/1/2/4", fewer),
            ("/7/2/4", json!([[0, id(7)]])),
            ("/7/2/5", json!([0, id(7)])),
        ],
        "objects[6].GameObject",
    );
    edit(&[("/1/2/5", json!([0, id(7)]))], "");

    let mut duplicate = saber();
    duplicate_root_component(&mut duplicate, 1);
    let last = source[0][2][0].as_array().unwrap().len();
    record_shape(
        &duplicate,
        &format!("objects[{}].Transform.m_Father", last + 1),
    );
    let mut disconnected = saber();
    let extra: Vec<Value> =
        serde_json::from_str(PREFABS.tile_record("tile_floor").unwrap()).unwrap();
    disconnected.as_array_mut().unwrap().extend(extra);
    let second = source.as_array().unwrap().len() + 1;
    record_shape(
        &disconnected,
        &format!("objects[{second}].Transform.m_Father"),
    );
}

#[test]
fn rehashed_bad_fields_and_parent_are_record_shape_errors() {
    let source = saber();
    for (pointer, bad, path) in [
        (
            "/2/2/36",
            json!("3F800000"),
            "objects[2].Torappu.Battle.Enemy._delayToBorn",
        ),
        (
            "/2/2/36",
            json!("0000000"),
            "objects[2].Torappu.Battle.Enemy._delayToBorn",
        ),
        ("/2/1", json!("Undeclared"), "objects[2]"),
        ("/2/0", json!(0), "objects[2]"),
        ("/2/0", source[1][0].clone(), "objects[2]"),
        (
            "/2/2/4",
            json!([0, source[8][0], 0]),
            "objects[2].Torappu.Battle.Enemy._animator",
        ),
        (
            "/7/2/5",
            json!([0, source[22][0]]),
            "objects[7].Transform.m_Father",
        ),
        ("/4/2/1", json!("0"), "objects[4].Rigidbody2D.m_BodyType"),
        ("/7/2/5", json!([0, 0]), "objects[7].Transform.m_Father"),
    ] {
        let mut record = saber();
        *record.pointer_mut(pointer).unwrap() = bad;
        record_shape(&record, path);
    }
}

const SPOT_SPINE: &str = "CAB-88ad28d9383f50aaf95efce53df93810_1587796680129077197";
const SLIME_SPINE: &str = "CAB-4cdaf31e669f8d5caa552cc11103c0ac_-2961175166194588350";

// (kind, manifest kind and directory, one real key, manifest count)
const ASSETS: [(AssetKind, &str, &str, usize); 6] = [
    (AssetKind::Bake, "bake", "char_284_spot_defaultskin", 43),
    (AssetKind::Character, "character", "char_284_spot", 20),
    (AssetKind::Projectile, "projectile", "projectile_spot", 18),
    (AssetKind::Skill, "skill", "skchr_spot_1", 24),
    (AssetKind::Skin, "skin", "char_284_spot_defaultskin", 20),
    (AssetKind::Spine, "spine", SPOT_SPINE, 59),
];

#[test]
fn asset_records_preserve_exact_bytes_by_kind_and_key() {
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{PREFAB_DIR}/manifest.json")).unwrap()).unwrap();
    for (kind, name, sample, count) in ASSETS {
        let keys: Vec<_> = manifest["prefabs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == name)
            .map(|e| e["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys.len(), count, "{name}");
        assert!(keys.contains(&sample), "{name} {sample}");
        for key in keys {
            let bytes = fs::read(format!("{PREFAB_DIR}/{name}/{key}.json")).unwrap();
            assert_eq!(
                PREFABS.asset_record(kind, key).map(str::as_bytes),
                Some(&bytes[..]),
                "{name} {key}"
            );
        }
        assert_eq!(PREFABS.asset_record(kind, "missing"), None, "{name}");
    }
    for (kind, key) in [
        (AssetKind::Character, "char_284_spot_defaultskin"),
        (AssetKind::Bake, "char_284_spot"),
        (AssetKind::Skin, SPOT_SPINE),
        (AssetKind::Spine, "projectile_spot"),
        (AssetKind::Projectile, SLIME),
        (AssetKind::Bake, "edge"),
    ] {
        assert_eq!(PREFABS.asset_record(kind, key), None, "{kind:?} {key}");
    }
}

fn export_asset(name: &str, key: &str, text: &str) -> (Root, Value) {
    let (root, mut manifest) = export(&[], &[]);
    fs::create_dir(root.0.join(name)).unwrap();
    let mut entry = json!({"kind": name, "key": key});
    replace(&root, &mut entry, text);
    manifest["prefabs"] = json!([entry]);
    (root, manifest)
}

#[test]
fn bake_and_spine_records_check_digest_and_json_syntax_only() {
    for (kind, name, key, _) in ASSETS
        .into_iter()
        .filter(|a| matches!(a.0, AssetKind::Bake | AssetKind::Spine))
    {
        let (root, mut manifest) =
            export_asset(name, key, PREFABS.asset_record(kind, key).unwrap());
        save(&root, &manifest);
        let record = root.0.join(format!("{name}/{key}.json"));
        replace(&root, &mut manifest["prefabs"][0], "[");
        shape(
            PrefabData::open(&root.0),
            &root.0.join("manifest.json"),
            "prefabs[0].fnv1a64",
        );
        save(&root, &manifest);
        match only(PrefabData::open(&root.0)) {
            Failure::Syntax { path, .. } => assert_eq!(path, record, "{name}"),
            other => panic!("{name}: expected Syntax, got {other:?}"),
        }
        replace(&root, &mut manifest["prefabs"][0], "{}");
        save(&root, &manifest);
        let data = PrefabData::open(&root.0).unwrap();
        assert_eq!(data.asset_record(kind, key), Some("{}"), "{name}");
    }
}

#[test]
fn broken_hierarchy_links_fail_prefab_kinds_but_not_bake_or_spine() {
    const OWNER: &str = "objects[1].Transform.m_GameObject";
    let floor: Vec<Value> =
        serde_json::from_str(PREFABS.tile_record("tile_floor").unwrap()).unwrap();
    for (kind, name, key, _) in ASSETS.into_iter().filter(|a| {
        matches!(
            a.0,
            AssetKind::Character | AssetKind::Projectile | AssetKind::Skin
        )
    }) {
        let source: Value = serde_json::from_str(PREFABS.asset_record(kind, key).unwrap()).unwrap();
        let mut components = source.clone();
        components[0][2][0].as_array_mut().unwrap().remove(0);
        let mut owner = source.clone();
        // Root Transform's m_GameObject points at no object.
        owner[1][2][0] = json!([0, 0]);
        let mut disconnected = source.clone();
        disconnected.as_array_mut().unwrap().extend(floor.clone());
        let second = source.as_array().unwrap().len() + 1;
        let second = format!("objects[{second}].Transform.m_Father");
        for (record, path) in [
            (components, "objects[0].GameObject.m_Component"),
            (owner, OWNER),
            (disconnected, &second),
        ] {
            let text = record.to_string();
            let (root, manifest) = export_asset(name, key, &text);
            save(&root, &manifest);
            let result = PrefabData::open(&root.0);
            if path == OWNER {
                // A character is a unit and keeps the error; the other records fail the open.
                let error = if kind == AssetKind::Character {
                    let data = result.unwrap();
                    assert_eq!(data.asset_record(kind, key), Some(&text[..]));
                    only(data.modes(key))
                } else {
                    only(result)
                };
                let Failure::Reference(e) = error else {
                    panic!("{name}: expected a reference error, got {error:?}");
                };
                assert_eq!(e.path, path);
            } else {
                shape(result, &root.0.join(format!("{name}/{key}.json")), path);
            }
            for (data, data_name) in [(AssetKind::Bake, "bake"), (AssetKind::Spine, "spine")] {
                let (root, manifest) = export_asset(data_name, key, &text);
                save(&root, &manifest);
                let opened = PrefabData::open(&root.0)
                    .unwrap_or_else(|e| panic!("{data_name} {name} {path}: {e}"));
                assert_eq!(opened.asset_record(data, key), Some(&text[..]));
            }
        }
    }
}

#[test]
fn module_parts_open_only_with_a_whole_hierarchy() {
    let key = "ghost_equip_1_2_p1";
    let text = fs::read_to_string(format!("{PREFAB_DIR}/module/{key}.json")).unwrap();
    let mut record: Value = serde_json::from_str(&text).unwrap();
    let open = |record: &Value| {
        let (root, manifest) = export_asset("module", key, &record.to_string());
        save(&root, &manifest);
        PrefabData::open(&root.0)
    };
    open(&record).unwrap();
    record[1][2][0] = json!([0, 0]);
    let Failure::Reference(e) = only(open(&record)) else {
        panic!("a module part without the owner of its Transform opens");
    };
    assert_eq!(e.path, "objects[1].Transform.m_GameObject");
}

fn asset(kind: AssetKind, key: &str) -> Value {
    serde_json::from_str(PREFABS.asset_record(kind, key).unwrap()).unwrap()
}

#[track_caller]
fn bake_event(key: &str, face: &str, animation: &str) -> Value {
    let bake = asset(AssetKind::Bake, key);
    let row = bake["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e[0] == face && e[1] == animation)
        .unwrap();
    json!([row[2], row[3]])
}

#[track_caller]
fn spine_duration(key: &str, animation: &str) -> Value {
    let spine = asset(AssetKind::Spine, key);
    let row = spine["animations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a[0] == animation)
        .unwrap();
    row[1].clone()
}

#[test]
fn real_bake_events_and_spine_durations_are_pinned() {
    assert_eq!(
        bake_event("char_284_spot_defaultskin", "Front", "Attack"),
        json!([["3f000000"], ["OnAttack"]])
    );
    assert_eq!(spine_duration(SPOT_SPINE, "Attack"), "3f800000");
    assert_eq!(
        bake_event(SLIME, "Default", "Attack"),
        json!([["3eaaaaab"], ["OnAttack"]])
    );
    assert_eq!(spine_duration(SLIME_SPINE, "Attack"), "3f444444");
}
