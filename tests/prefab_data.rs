mod common;
#[path = "common/export.rs"]
mod export;

use arknights_sim::stage::{LoadError, PrefabData};
use common::{CUT, DB, LEVEL, PREFABS, Root, SABER, SLIME};
use export::{census, export, replace, save};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[test]
fn admitted_keys_and_first_failures_match_the_census() {
    let keys: Vec<_> = PREFABS.enemy_keys().collect();
    assert_eq!(keys.len(), 2245);
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
    let mut failures = [0; 19];
    let mut admitted = Vec::new();
    for key in keys {
        match PREFABS.admit_enemy(key) {
            Ok(()) => admitted.push(key),
            Err(LoadError::Unsupported { rule, .. }) => {
                let n = rule.split_once(':').unwrap().0.parse::<usize>().unwrap();
                failures[n - 1] += 1;
            }
            Err(e) => panic!("{key}: {e}"),
        }
    }
    assert_eq!(admitted.len(), 129);
    assert_eq!(admitted, census().map(|(key, _)| key).collect::<Vec<_>>());
    assert_eq!(
        failures,
        [
            317, 7, 7, 3, 0, 145, 0, 4, 40, 9, 135, 3, 17, 41, 11, 0, 1, 189, 1187
        ]
    );
}

#[test]
fn every_spawned_prefab_input_matches_its_historical_digest() {
    // Give each key the same known-good database stats and one real SPAWN.
    let mut cut = CUT.clone();
    cut[DB]["enemies"].as_array_mut().unwrap().truncate(1);
    cut[LEVEL]["enemyDbRefs"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    cut[LEVEL]["waves"] = json!([{"preDelay":0,"postDelay":0,"maxTimeWaitingForNextWave":-1,
        "fragments":[{"preDelay":0,"actions":[common::replay::slime(2,0,1,false)]}]}]);
    for (key, hash) in census() {
        let row = &mut cut[DB]["enemies"][0];
        row["key"] = json!(key);
        row["value"][0]["enemyData"]["prefabKey"]["m_value"] = json!(key);
        cut[LEVEL]["enemyDbRefs"][0]["id"] = json!(key);
        cut[LEVEL]["waves"][0]["fragments"][0]["actions"][0]["key"] = json!(key);
        let stage = Root::write(&cut)
            .load(&PREFABS)
            .unwrap_or_else(|e| panic!("{key}: {e}"));
        let name = format!("prefab {key}");
        assert_eq!(
            stage
                .inputs()
                .iter()
                .find(|(k, _)| k == &name)
                .map(|(_, h)| *h),
            Some(hash),
            "{key}"
        );
    }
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
        let bytes = fs::read(format!("prefab_data/{kind}/{key}.json")).unwrap();
        assert_eq!(text.unwrap().as_bytes(), bytes, "{key}");
    }
    assert!(PREFABS.admit_enemy("enemy_1334_ristar").is_err());
    assert_eq!(PREFABS.enemy_record("enemy_missing"), None);
    assert_eq!(PREFABS.tile_record("tile_missing"), None);
}

#[track_caller]
fn rejected(data: &PrefabData, dir: &Path, key: &str, column: &str, expected: &str) {
    match data.admit_enemy(key) {
        Err(LoadError::Unsupported { file, path, rule }) => {
            assert_eq!(file, dir.join(format!("enemy/{key}.json")));
            assert_eq!(path, format!("enemy {key} {column}"));
            assert_eq!(rule, expected, "{key} {column}");
        }
        other => panic!("{key} {column}: expected {expected}, got {other:?}"),
    }
}

const CLASSES: &str = "19: require replayed component classes only";
const SIGNATURE: &str = "18: require a replayed constants signature";
const DELAY: &str = "6: birth delay must be +0";
const MOUNT: &str = "15: require Graphic/FaceSwitcher/Spine";

#[test]
fn real_rejections_name_the_first_failing_column_and_class() {
    for (key, column, rule) in [
        (
            "enemy_1334_ristar",
            "rootScripts",
            "1: require Enemy and MoveController only",
        ),
        (
            "enemy_10072_mpprhd",
            "rootComponents",
            "2: require CircleCollider2D and Rigidbody2D only",
        ),
        ("enemy_1013_airdrp_2", "delayToBorn", DELAY),
        ("enemy_10015_sgbird", "signature", SIGNATURE),
        (
            "enemy_1014_rogue",
            "components Torappu.Battle.Abilities.MultiMeleeAttack",
            CLASSES,
        ),
        ("enemy_1018_aoemag", "components BoxCollider2D", CLASSES),
    ] {
        rejected(&PREFABS, Path::new("prefab_data"), key, column, rule);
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
fn rejects_edit(record: &Value, column: &str, rule: &str) {
    let (root, data) = open_saber(record);
    rejected(&data.unwrap(), &root.0, SABER, column, rule);
}

#[test]
fn birth_and_link_edits_report_exact_rules() {
    // [object, 2, field, ...] slots from the saber record and schema.json.
    for (pointer, value, column, rule) in [
        (
            "/0/2/4",
            json!(false),
            "rootActive",
            "3: root must be active",
        ),
        (
            "/1/2/1/0",
            json!("3f000000"),
            "rootRotation",
            "4: rotation must be (0,0,0,1)",
        ),
        (
            "/1/2/3/2",
            json!("40000000"),
            "rootScale",
            "5: scale must be (1,1,1)",
        ),
        (
            "/2/2/37",
            json!(1),
            "onlyDelayToBornOnTileStart",
            "7: require 0",
        ),
        ("/2/2/44", json!(1), "idleWhenBorn", "8: require 0"),
        ("/2/2/45", json!(1), "canNotExit", "9: require 0"),
        (
            "/2/2/30",
            json!(1),
            "useSpecificReachExitAnim",
            "10: require 0",
        ),
        ("/2/2/29", json!(1), "useSpecificDeadAnim", "11: require 0"),
        (
            "/2/2/48",
            json!(1),
            "alwaysCheckCurrentPoint",
            "12: require 0",
        ),
        (
            "/2/2/34",
            json!(1),
            "useSpineLikeHeightUpdate",
            "13: require 0",
        ),
        (
            "/13/2/3/0",
            json!("40000000"),
            "belowHolder",
            "17: require at least one link, all positions zero and no rotation or scale suffix",
        ),
    ] {
        let mut record = saber();
        *record.pointer_mut(pointer).unwrap() = value;
        rejects_edit(&record, column, rule);
    }
}

#[test]
fn animator_and_skeleton_must_resolve_locally() {
    for (object, field, column, rule) in [
        (2, 4, "animator", "14: require SingleSpineAnimator"),
        (8, 11, "mount", MOUNT),
    ] {
        let mut record = saber();
        record[object][2][field][0] = json!(1);
        rejects_edit(&record, column, rule);
        record[object][2][field] = json!([0, 0]);
        rejects_edit(&record, column, rule);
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
    rejects_edit(&record, "holder", "16: require Graphic");
    record[12][2][2] = json!("WrongSpine");
    rejects_edit(&record, "mount", MOUNT);
}

#[test]
fn signed_zero_is_numeric_for_rotation_and_links_but_bitwise_for_delay_and_holder() {
    let mut record = saber();
    for x in ["00000000", "80000000"] {
        record[1][2][1][0] = json!(x);
        for i in [10, 13] {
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
fn shape(result: Result<PrefabData, LoadError>, expected: &Path, field: &str) {
    match result.err() {
        Some(LoadError::Shape { file, path, .. }) => {
            assert_eq!(file, expected);
            assert_eq!(path, field);
        }
        other => panic!("{expected:?}:{field}: expected Shape, got {other:?}"),
    }
}

#[test]
fn missing_corrupt_and_rehashed_invalid_json_are_distinct() {
    let (root, mut manifest) = export(&[SABER], &[]);
    save(&root, &manifest);
    let record = root.0.join(format!("enemy/{SABER}.json"));
    fs::remove_file(&record).unwrap();
    match PrefabData::open(&root.0).err() {
        Some(LoadError::Read { path, source }) => {
            assert_eq!(path, record);
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
        }
        other => panic!("expected Read, got {other:?}"),
    }
    replace(&root, &mut manifest["prefabs"][0], "[");
    shape(
        PrefabData::open(&root.0),
        &root.0.join("manifest.json"),
        "prefabs[0].fnv1a64",
    );
    save(&root, &manifest);
    match PrefabData::open(&root.0).err() {
        Some(LoadError::Syntax { path, .. }) => assert_eq!(path, record),
        other => panic!("expected Syntax, got {other:?}"),
    }
}

#[test]
fn manifest_shape_names_the_bad_field() {
    let (root, original) = export(&[SABER, SLIME], &[]);
    let check = |m: &Value, path: &str| {
        save(&root, m);
        shape(
            PrefabData::open(&root.0),
            &root.0.join("manifest.json"),
            path,
        );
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
    let mut reversed = original;
    reversed["prefabs"].as_array_mut().unwrap().reverse();
    check(&reversed, "prefabs[1].key");
}

#[test]
fn rehashed_bad_fields_and_parent_are_record_shape_errors() {
    for (pointer, bad, path) in [
        (
            "/2/2/36",
            json!("3F800000"),
            "objects[2].Torappu.Battle.Enemy._delayToBorn",
        ),
        ("/4/2/1", json!("0"), "objects[4].Rigidbody2D.m_BodyType"),
        ("/7/2/5", json!([0, 0]), "objects[7].Transform.m_Father"),
    ] {
        let mut record = saber();
        *record.pointer_mut(pointer).unwrap() = bad;
        let (root, result) = open_saber(&record);
        shape(result, &root.0.join(format!("enemy/{SABER}.json")), path);
    }
}
