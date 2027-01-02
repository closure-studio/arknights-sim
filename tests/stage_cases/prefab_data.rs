use crate::common::export::{directory, duplicate_root_component, export, replace, save};
use crate::common::{PREFAB_DIR, PREFABS, Root, SABER, SLIME, fnv1a64, only};
use arknights_sim::stage::{AssetKind, Failure, LoadError, PrefabData};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[test]
fn enemy_keys_are_sorted_and_whole() {
    let keys: Vec<_> = PREFABS.enemy_keys().collect();
    assert_eq!(keys.len(), 2245);
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn real_directory_with_unread_json_opens_and_manifest_names_its_digest() {
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{PREFAB_DIR}/manifest.json")).unwrap()).unwrap();
    let unread = fs::read(format!("{PREFAB_DIR}/provenance/unread.json")).unwrap();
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
        let bytes = fs::read(format!("{PREFAB_DIR}/prefabs/{kind}/{key}.json")).unwrap();
        assert_eq!(text.unwrap().as_bytes(), bytes, "{key}");
    }
    assert_eq!(PREFABS.enemy_record("enemy_missing"), None);
    assert_eq!(PREFABS.tile_record("tile_missing"), None);
}

#[test]
fn only_the_current_manifest_and_record_paths_are_accepted() {
    let (root, mut manifest) = export(&[SABER], &[]);
    save(&root, &manifest);
    let data = PrefabData::open(&root.0).unwrap();
    assert_eq!(data.enemy_record(SABER), PREFABS.enemy_record(SABER));
    fs::rename(root.0.join("prefabs/enemy"), root.0.join("enemy")).unwrap();
    assert!(PrefabData::open(&root.0).unwrap().admit_enemy(SABER).is_err());
    manifest.as_object_mut().unwrap().remove("format");
    save(&root, &manifest);
    assert!(PrefabData::open(&root.0).is_err());
}

#[track_caller]
fn rejects_edit(record: &Value, path: &str) {
    let (_root, data) = open_saber(record);
    let error = data.unwrap().admit_enemy(SABER).unwrap_err();
    let first = error.failures()[0].to_string();
    let expected = format!("manifest.json: {SABER}.{path}");
    assert!(first.contains(&expected), "{expected}: {first}");
}

#[track_caller]
fn admits_edit(record: &Value) {
    open_saber(record).1.unwrap().admit_enemy(SABER).unwrap();
}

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
fn an_enemy_may_be_of_each_side() {
    let index = enemy_field("_sideTypeIndex");
    let mut record = saber();
    for side in [0, 2] {
        record[2][2][index] = json!(side);
        admits_edit(&record);
    }
}

#[test]
fn an_enemy_may_ask_more_of_its_blocker_but_no_other_mode() {
    let yin_yang = json!([["buff_yin", "buff_yin"], ["buff_yang", "buff_yang"]]);
    for (field, value) in [
        ("_specificBlockMask", json!(2)),
        ("_specialBlockCondition", json!([1, yin_yang, []])),
        ("_specialBlockCondition", json!([2, yin_yang, []])),
        (
            "_specialBlockCondition",
            json!([3, [], ["SANDBOX_FACTORY"]]),
        ),
        ("_specialBlockCondition", json!([1, [], []])),
        // Left over in the export: a condition of kind 0 asks for nothing.
        ("_specialBlockCondition", json!([0, yin_yang, []])),
        (
            "_specialBlockCondition",
            json!([0, [], ["SANDBOX_FACTORY"]]),
        ),
    ] {
        let mut record = saber();
        record[2][2][enemy_field(field)] = value;
        admits_edit(&record);
    }
    let mut record = saber();
    record[2][2][enemy_field("_ignoreBlockMode")] = json!(1);
    rejects_edit(&record, "_ignoreBlockMode");
}

#[test]
fn malformed_block_configuration_is_refused_by_its_member() {
    for (field, value) in [
        ("_specificBlockMask", json!("0")),
        ("_ignoreBlockMode", json!(256)),
        ("_specialBlockCondition", json!(["0", [], []])),
        ("_specialBlockCondition", json!([0, 0, []])),
        ("_specialBlockCondition", json!([0, []])),
    ] {
        let mut record = saber();
        record[2][2][enemy_field(field)] = value;
        rejects_edit(&record, field);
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

#[test]
fn birth_switches_are_read_and_the_factory_resets_the_enemy_root() {
    // [object, 2, field, ...] slots from the saber record and schema.json.
    for (slot, value) in [
        (30, json!(1)),          // _useSpecificReachExitAnim
        (34, json!(1)),          // _useSpineLikeHeightUpdate
        (36, json!("80000000")), // _delayToBorn
        (37, json!(1)),          // _onlyDelayToBornOnTileStart
        (44, json!(1)),          // _idleWhenBorn
        (45, json!(1)),          // _canNotExit
        (48, json!(1)),          // _alwaysCheckCurrentPoint
    ] {
        let mut record = saber();
        record[2][2][slot] = value;
        admits_edit(&record);
    }
    let mut invalid = saber();
    invalid[2][2][37] = json!(2);
    rejects_edit(&invalid, "_onlyDelayToBornOnTileStart");
    for (pointer, value) in [
        ("/1/2/1/0", json!("3f000000")),
        ("/1/2/3/2", json!("40000000")),
    ] {
        let mut record = saber();
        *record.pointer_mut(pointer).unwrap() = value;
        admits_edit(&record);
    }
    // enemy_1183_mlasrt and others are saved switched off.
    let mut off = saber();
    off[0][2][4] = json!(false);
    admits_edit(&off);
    // The skeleton can have a scale of its own. A signed zero is no turn.
    let mut record = saber();
    record[13][2][3][0] = json!("40000000");
    admits_edit(&record);
    for x in ["00000000", "80000000"] {
        record[1][2][1] = json!([x, x, x, "3f800000"]);
        for i in [10, 13] {
            record[i][2][2] = json!([x, x, x]);
        }
        admits_edit(&record);
    }
}

#[test]
fn an_animator_is_a_spine_in_one_place_below_its_graphic() {
    let mut wrong = saber();
    wrong[2][2][4] = json!([0, wrong[7][0]]);
    rejects_edit(&wrong, "_animator");
    let mut record = saber();
    record[2][2][4][0] = json!(1);
    let (_root, data) = open_saber(&record);
    let error = data.unwrap().admit_enemy(SABER).unwrap_err().to_string();
    assert!(error.contains("_animator"), "{error}");
    // 2BD0328: without a link it is the first one below it.
    record[2][2][4] = json!([0, 0]);
    admits_edit(&record);

    let mut shallow = saber();
    // Remove FaceSwitcher and connect Graphic directly to Spine.
    shallow[7][2][4] = json!([[0, shallow[13][0]]]);
    shallow[13][2][5] = json!([0, shallow[7][0]]);
    shallow[8][2][12] = json!([0, 0]);
    shallow.as_array_mut().unwrap().drain(9..12);
    rejects_edit(&shallow, "SingleSpineAnimator._faceSwitcher");

    // Its link is what counts.
    let mut renamed = saber();
    renamed[12][2][2] = json!("WrongSpine");
    admits_edit(&renamed);
}

#[test]
fn a_component_without_a_reader_is_refused_by_name() {
    let mut record = saber();
    // Use the complete unknown script from an exported record, on a non-root node.
    let source: Vec<Value> =
        serde_json::from_str(PREFABS.enemy_record("enemy_1579_nstmom").unwrap()).unwrap();
    let null = "md4:00000000000000000000000000000000";
    let mut script = source.into_iter().find(|o| o[1] == null).unwrap();
    let class = "Torappu.Battle.Act47SideBattleManager";
    script[1] = json!(class);
    script[2][0] = json!([0, record[38][0]]);
    record[38][2][0]
        .as_array_mut()
        .unwrap()
        .push(json!([[0, script[0]]]));
    record.as_array_mut().unwrap().push(script);
    let error = open_saber(&record)
        .1
        .unwrap()
        .admit_enemy(SABER)
        .unwrap_err();
    let first = error.failures()[0].to_string();
    assert!(
        first.contains(&format!("{SABER}: no part is registered for {class}")),
        "{first}"
    );
}

#[test]
fn a_dynamic_body_only_moves_by_forces_along_the_ground() {
    for (slot, bad, field) in [
        (4, json!(true), "Rigidbody2D.m_UseAutoMass"),
        (8, json!("3f800000"), "Rigidbody2D.m_GravityScale"),
        (10, json!(1), "Rigidbody2D.m_Interpolate"),
        (13, json!(0), "Rigidbody2D.m_Constraints"),
        (5, json!("00000000"), "Rigidbody2D.m_Mass"),
    ] {
        let mut record = saber();
        record[4][2][slot] = bad;
        rejects_edit(&record, field);
    }
    // Mass and drag are its own, and one that is not simulated takes no force.
    for (slot, own) in [
        (2, json!(false)),
        (5, json!("40000000")),
        (6, json!("3f000000")),
        (1, json!(1)), // Kinematic
    ] {
        let mut record = saber();
        record[4][2][slot] = own;
        admits_edit(&record);
    }
    // Static bodies do not follow the root writeback path (561CF0). No writeback when disabled.
    let mut record = saber();
    record[4][2][1] = json!(2);
    rejects_edit(&record, "Rigidbody2D.m_BodyType");
    record[4][2][2] = json!(false);
    admits_edit(&record);
    let capsule = |r: &Value| {
        let objects = r.as_array().unwrap();
        objects.iter().position(|o| o[1] == "CapsuleCollider2D")
    };
    // Any capsule has a shape, and a trigger stops nothing.
    for (slot, own) in [
        (7, json!(["00000000", "00000000"])), // m_Offset
        (8, json!(["3e4ccccd", "3f800000"])), // m_Size
        (8, json!(["3f800000", "3f800000"])),
        (9, json!(1)), // m_Direction
        (4, json!(true)),
    ] {
        let mut record = saber();
        let index = capsule(&record).unwrap();
        record[index][2][slot] = own;
        admits_edit(&record);
    }
}

#[track_caller]
fn shape<T>(result: Result<T, LoadError>, expected: &Path, field: &str) -> &'static str {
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
    let record = root.0.join(format!("prefabs/enemy/{SABER}.json"));
    let cached = PrefabData::open(&root.0).unwrap();
    let good = cached.record(AssetKind::Enemy, SABER).unwrap().unwrap();
    fs::remove_file(&record).unwrap();
    let missing = PrefabData::open(&root.0).unwrap();
    assert_eq!(missing.enemy_keys().collect::<Vec<_>>(), [SABER]);
    assert!(
        matches!(only(missing.admit_enemy(SABER)), Failure::Read { path, .. } if path == record)
    );
    replace(&root, &mut manifest["prefabs"][0], "[");
    assert_eq!(cached.enemy_record(SABER), Some(good));
    assert!(
        matches!(only(missing.admit_enemy(SABER)), Failure::Read { path, .. } if path == record)
    );
    shape(
        PrefabData::open(&root.0).unwrap().admit_enemy(SABER),
        &root.0.join("manifest.json"),
        "prefabs[0].fnv1a64",
    );
    save(&root, &manifest);
    match only(PrefabData::open(&root.0).unwrap().admit_enemy(SABER)) {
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
    const KIND_FORMS: &str = "bake, character, dynamicability, enemy, envsystem, globalbuff, module, projectile, skill, skin, spine, tile or token";
    for key in ["a/b", "a\tb", ""] {
        let mut m = original.clone();
        m["prefabs"][0]["key"] = json!(key);
        check(&m, "prefabs[0].key");
    }
    for kind in ["dynamic", "Enemy", "spines", "absent", "unread", ""] {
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
    shape(
        result.unwrap().admit_enemy(SABER),
        &root.0.join(format!("prefabs/enemy/{SABER}.json")),
        path,
    );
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
fn rehashed_bad_fields_and_parents_are_refused() {
    let source = saber();
    for (pointer, bad, path) in [
        ("/2/1", json!("Undeclared"), "objects[2]"),
        ("/2/0", json!(0), "objects[2]"),
        ("/2/0", source[1][0].clone(), "objects[2]"),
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
    for (pointer, bad, path) in [
        ("/2/2/36", json!("3F800000"), "_delayToBorn"),
        ("/2/2/36", json!("0000000"), "_delayToBorn"),
        ("/2/2/4", json!([0, source[8][0], 0]), "_animator"),
    ] {
        let mut record = saber();
        *record.pointer_mut(pointer).unwrap() = bad;
        rejects_edit(&record, path);
    }
}

const SPOT_SPINE: &str = "CAB-88ad28d9383f50aaf95efce53df93810_1587796680129077197";
const SLIME_SPINE: &str = "CAB-4cdaf31e669f8d5caa552cc11103c0ac_-2961175166194588350";

// (kind, manifest kind and directory, one real key, manifest count)
const ASSETS: [(AssetKind, &str, &str, usize); 13] = [
    (AssetKind::Bake, "bake", "char_284_spot_defaultskin", 3802),
    (AssetKind::Character, "character", "char_284_spot", 475),
    (
        AssetKind::DynamicAbility,
        "dynamicability",
        "invisible",
        208,
    ),
    (AssetKind::Enemy, "enemy", SABER, 2245),
    (
        AssetKind::EnvSystem,
        "envsystem",
        "env_019_sandbox_1_xbaarm",
        91,
    ),
    (
        AssetKind::GlobalBuff,
        "globalbuff",
        "cooperate_common_global_buff",
        990,
    ),
    (AssetKind::Module, "module", "uniequip_002_vendla ", 2289),
    (
        AssetKind::Projectile,
        "projectile",
        "projectile_enemy_krgscr _s1",
        3237,
    ),
    (AssetKind::Skill, "skill", "skchr_spot_1", 1574),
    (AssetKind::Skin, "skin", "char_284_spot_defaultskin", 1174),
    (AssetKind::Spine, "spine", SPOT_SPINE, 4417),
    (AssetKind::Tile, "tile", "tile_floor", 124),
    (AssetKind::Token, "token", "trap_007_ballis", 987),
];

#[test]
fn asset_records_preserve_exact_bytes_by_kind_and_key() {
    let manifest: Value =
        serde_json::from_slice(&fs::read(format!("{PREFAB_DIR}/manifest.json")).unwrap()).unwrap();
    for (kind, name, key, count) in ASSETS {
        let keys: Vec<_> = manifest["prefabs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == name)
            .map(|e| e["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys.len(), count, "{name}");
        assert!(keys.contains(&key), "{name} {key}");
        let bytes = fs::read(Path::new(PREFAB_DIR).join(directory(name)).join(format!("{key}.json"))).unwrap();
        assert_eq!(
            PREFABS.record(kind, key).unwrap().map(str::as_bytes),
            Some(&bytes[..]),
            "{name} {key}"
        );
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
        let record = root.0.join(directory(name)).join(format!("{key}.json"));
        replace(&root, &mut manifest["prefabs"][0], "[");
        shape(
            PrefabData::open(&root.0).unwrap().record(kind, key),
            &root.0.join("manifest.json"),
            "prefabs[0].fnv1a64",
        );
        save(&root, &manifest);
        match only(PrefabData::open(&root.0).unwrap().record(kind, key)) {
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
            let data = PrefabData::open(&root.0).unwrap();
            let result = data.record(kind, key);
            if path == OWNER {
                let error = if kind == AssetKind::Character {
                    assert_eq!(result.unwrap(), Some(&text[..]));
                    only(data.modes(key))
                } else {
                    only(result)
                };
                let Failure::Reference(e) = error else {
                    panic!("{name}: expected a reference error, got {error:?}");
                };
                assert_eq!(e.path, path);
            } else {
                shape(result, &root.0.join(directory(name)).join(format!("{key}.json")), path);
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
fn a_skill_record_can_be_a_root_talent_without_a_castable_skill() {
    let key = "sktok_tooltree";
    let kind = AssetKind::Skill;
    let mut record = asset(kind, key);
    let talent = record.as_array_mut().unwrap().pop().unwrap();
    assert_eq!(talent[1], "Torappu.Battle.Talent");
    record[0][2][0].as_array_mut().unwrap().pop();
    let (root, manifest) = export_asset("skill", key, &record.to_string());
    save(&root, &manifest);
    let opened = PrefabData::open(&root.0).unwrap();
    shape(
        opened.record(kind, key),
        &root.0.join(format!("prefabs/skill/{key}.json")),
        "objects[0]",
    );
}

#[test]
fn module_parts_open_only_with_a_whole_hierarchy() {
    let key = "ghost_equip_1_2_p1";
    let text = fs::read_to_string(format!("{PREFAB_DIR}/prefabs/module/{key}.json")).unwrap();
    let mut record: Value = serde_json::from_str(&text).unwrap();
    let open = |record: &Value| {
        let (root, manifest) = export_asset("module", key, &record.to_string());
        save(&root, &manifest);
        PrefabData::open(&root.0)
            .unwrap()
            .record(AssetKind::Module, key)
            .map(|r| assert!(r.is_some()))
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
