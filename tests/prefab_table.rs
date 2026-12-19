use arknights_sim::stage::{LoadError, PrefabTable};
use std::path::Path;
use std::sync::LazyLock;

const TEXT: &str = include_str!("../docs/evidence/stage/prefab_table.txt");
const KEY: &str = "enemy_1002_nsabr";
static TABLE: LazyLock<PrefabTable> = LazyLock::new(|| PrefabTable::parse(TEXT).unwrap());

#[test]
fn admitted_keys_match_the_129_prefab_census() {
    let expected = "1000_gopro 1000_gopro_2 1000_gopro_3 10011_sgshot 10011_sgshot_2 1001_bigbo 1001_bigbo_2 1002_nsabr 1003_ncbow 1003_ncbow_2 1003_ncbow_3 1005_yokai
1005_yokai_2 1005_yokai_3 1006_shield 1006_shield_2 1006_shield_3 10073_mpcar 10073_mpcar_2 10074_mpcata 10074_mpcata_2 1007_slime 1007_slime_2
1007_slime_3 1008_ghost 1010_demon 1010_demon_2 1011_wizard 1011_wizard_2 1012_dcross 1012_dcross_2 1015_litamr 1015_litamr_2 1016_diaman 1024_mortar
1024_mortar_2 1026_aghost 1027_mob 1027_mob_2 1028_mocock 1028_mocock_2 1029_shdsbr 1029_shdsbr_2 1030_wteeth 1030_wteeth_2 1031_mrogue 1031_mrogue_2
1032_katar 1032_katar_2 1033_handax 1033_handax_2 1034_laxe 1034_laxe_2 1035_haxe 1035_haxe_2 1037_lunsbr 1038_lunmag 1038_lunmag_2 1039_breakr
1039_breakr_2 1041_lazerd 1041_lazerd_2 1043_zomsbr 1043_zomsbr_2 1044_zomstr 1044_zomstr_2 1046_agent 1046_agent_2 1051_norwiz 1051_norwiz_2
1052_noramr 1052_noramr_2 1053_norgst 1053_norgst_2 1054_norshd 1054_norshd_2 1055_ganman_2 1056_ganwar 1056_ganwar_2 1061_zomshd 1061_zomshd_2
1077_sotihd 1077_sotihd_2 1086_ltsodr 1086_ltsodr_2 1087_ltwolf 1087_ltwolf_2 1094_ccspm 1094_ccspm_2 1099_nbkght 1099_nbkght_2 1100_scorpn
1100_scorpn_2 1102_sdkght 1102_sdkght_2 1134_diamd 1134_diamd_2 1140_merhd 1140_merhd_2 1147_dshond 1147_dshond_2 1149_dsbow 1149_dsbow_2 1153_dsexcu
1153_dsexcu_2 1190_krgbow 1190_krgbow_2 1212_mtrfol 1212_mtrfol_2 1260_durmag 1260_durmag_2 1295_ymph 1295_ymph_2 1298_ymmonk 1298_ymmonk_2
1325_cbgpro 1325_cbgpro_2 1381_winman 1381_winman_2 1401_pogpro 1401_pogpro_2 1411_mmrnge 1411_mmrnge_2 1501_demonk 19035_wlftr 19037_wlrang
19039_wlbow 5068_iznsbr 5069_izsdkn";
    let keys: Vec<_> = TABLE.enemy_keys().collect();
    assert_eq!(keys.len(), 2245);
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
    let admitted: Vec<_> = keys
        .into_iter()
        .filter(|k| TABLE.admit_enemy(k).is_ok())
        .collect();
    assert_eq!(admitted.len(), 129);
    assert_eq!(
        admitted,
        expected
            .split_whitespace()
            .map(|s| format!("enemy_{s}"))
            .collect::<Vec<_>>()
    );
}

fn unsupported(table: &PrefabTable, key: &str, expected: &str, case: &str) {
    match table.admit_enemy(key) {
        Err(LoadError::Unsupported { file, path, .. }) => {
            assert_eq!(file, Path::new("<prefab table>"), "{case}");
            assert_eq!(path, expected, "{case}");
        }
        other => panic!("{case}: expected Unsupported at {expected}, got {other:?}"),
    }
}

#[test]
fn real_rejections_name_the_first_failing_column_or_missing_row() {
    for (key, reason) in [
        ("enemy_1334_ristar", "rootScripts"),
        ("enemy_1013_airdrp_2", "delayToBorn"),
        ("enemy_10015_sgbird", "signature"),
        (
            "enemy_1014_rogue",
            "components Torappu.Battle.Abilities.MultiMeleeAttack",
        ),
        ("enemy_1018_aoemag", "components BoxCollider2D"),
    ] {
        unsupported(&TABLE, key, &format!("enemy {key} {reason}"), key);
    }
    let missing = "enemy_missing";
    unsupported(&TABLE, missing, "enemy enemy_missing", missing);
}

fn row(prefix: &str) -> &'static str {
    TEXT.lines().find(|s| s.starts_with(prefix)).unwrap()
}

fn sample(rows: &[&str]) -> String {
    let header = TEXT.split_once("\nenemy ").unwrap().0;
    format!("{header}\n{}\n", rows.join("\n"))
}

fn edited(column: &str, value: &str) -> String {
    let index = row("columns enemy ")
        .split_whitespace()
        .skip(1)
        .position(|s| s == column)
        .unwrap();
    let mut fields: Vec<_> = row("enemy enemy_1002_nsabr ").split_whitespace().collect();
    assert_ne!(fields[index], value, "{column}");
    fields[index] = value;
    sample(&[&fields.join(" ")])
}

#[test]
fn each_admission_rule_rejects_an_isolated_column_edit() {
    let classes = row("enemy enemy_1002_nsabr ")
        .split_whitespace()
        .last()
        .unwrap()
        .replace(
            ",Torappu.Battle.UnitMode",
            ",Torappu.Battle.Talent,Torappu.Battle.UnitMode",
        );
    for (column, bad, reason) in [
        (
            "rootScripts",
            "Torappu.Battle.Enemy,Torappu.Battle.MoveController,Torappu.Battle.Talent",
            "rootScripts",
        ),
        (
            "rootComponents",
            "BoxCollider2D,Rigidbody2D",
            "rootComponents",
        ),
        ("rootActive", "0", "rootActive"),
        (
            "rootRotation",
            "3f000000,80000000,80000000,3f800000",
            "rootRotation",
        ),
        ("rootScale", "3f800000,3f800000,40000000", "rootScale"),
        ("delayToBorn", "3fc00000", "delayToBorn"),
        (
            "onlyDelayToBornOnTileStart",
            "1",
            "onlyDelayToBornOnTileStart",
        ),
        ("idleWhenBorn", "1", "idleWhenBorn"),
        ("canNotExit", "1", "canNotExit"),
        ("useSpecificReachExitAnim", "1", "useSpecificReachExitAnim"),
        ("useSpecificDeadAnim", "1", "useSpecificDeadAnim"),
        ("alwaysCheckCurrentPoint", "1", "alwaysCheckCurrentPoint"),
        ("useSpineLikeHeightUpdate", "1", "useSpineLikeHeightUpdate"),
        ("animator", "MeshAnimator", "animator"),
        ("mount", "Graphic/Spine", "mount"),
        ("mount", "-", "mount"),
        ("holder", "Body", "holder"),
        (
            "belowHolder",
            "FaceSwitcher=00000000,00000000,00000000;Spine=3dcccccd,00000000,00000000",
            "belowHolder",
        ),
        (
            "belowHolder",
            "FaceSwitcher=00000000,00000000,00000000;Spine=00000000,00000000,00000000:R00000000,00000000,00000000,3f800000:S40000000,3f800000,3f800000",
            "belowHolder",
        ),
        ("belowHolder", "-", "belowHolder"),
        ("steeringFactor", "40000000", "signature"),
        ("holderPosition", "00000000,be4cccd0", "signature"),
        ("holderPosition", "-,-", "signature"),
        ("collider", "none:-:-", "signature"),
        ("collider", "BoxCollider2D:-:-", "signature"),
        (
            "components",
            classes.as_str(),
            "components Torappu.Battle.Talent",
        ),
    ] {
        let case = format!("{column}={bad}");
        let table =
            PrefabTable::parse(&edited(column, bad)).unwrap_or_else(|e| panic!("{case}: {e}"));
        unsupported(&table, KEY, &format!("enemy {KEY} {reason}"), &case);
    }
}

#[test]
fn signed_zero_is_identity_in_rotations_and_links() {
    for (column, value) in [
        ("rootRotation", "00000000,80000000,80000000,3f800000"),
        (
            "belowHolder",
            "FaceSwitcher=00000000,80000000,00000000;Spine=00000000,00000000,00000000",
        ),
    ] {
        PrefabTable::parse(&edited(column, value))
            .and_then(|table| table.admit_enemy(KEY))
            .unwrap_or_else(|e| panic!("{column}: {e}"));
    }
}

#[test]
fn below_holder_accepts_parentheses_without_a_special_suffix() {
    for name in ["Spine(Left)", "(Clone)", "left-arm.1"] {
        let link = format!("{name}=00000000,00000000,00000000");
        PrefabTable::parse(&edited("belowHolder", &link))
            .and_then(|table| table.admit_enemy(KEY))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn malformed_below_holder_names_report_the_row_and_broken_form() {
    for (name, form) in [
        ("", "belowHolder"),
        ("a,b", "belowHolder"),
        ("a:b", "belowHolder"),
        ("a b", "28 enemy columns"),
        ("a=b", "belowHolder"),
        ("a;b", "belowHolder"),
    ] {
        let link = format!("{name}=00000000,00000000,00000000");
        let expected = shape(&link, &edited("belowHolder", &link), 5);
        assert!(expected.contains(form), "{link}: {expected}");
    }
}

fn shape(case: &str, text: &str, line: usize) -> &'static str {
    match PrefabTable::parse(text) {
        Err(LoadError::Shape {
            file,
            path,
            expected,
        }) => {
            assert_eq!(file, Path::new("<prefab table>"), "{case}");
            assert_eq!(path, format!("line {line}"), "{case}");
            expected
        }
        other => panic!(
            "{case}: expected Shape at line {line}, got {:?}",
            other.err()
        ),
    }
}

#[test]
fn malformed_headers_and_enemy_rows_name_the_line() {
    let first = row("enemy enemy_1002_nsabr ");
    let later = row("enemy enemy_1007_slime ");
    let text = sample(&[first]);
    shape("version", &text.replacen("table 1", "table 2", 1), 1);
    shape("enemy column", &text.replacen("rootActive", "active", 1), 3);
    shape("duplicate", &sample(&[first, first]), 6);
    shape("order", &sample(&[later, first]), 6);
    shape("kind", &sample(&[&first.replacen("enemy ", "item ", 1)]), 5);
    for n in [27, 28] {
        let short = first
            .split_whitespace()
            .take(n)
            .collect::<Vec<_>>()
            .join(" ");
        shape("short row", &sample(&[&short]), 5);
    }
    for (column, bad) in [
        ("mass", "3F800000"),
        ("rootActive", "2"),
        ("idleWhenBorn", "-"),
        ("components", "Transform,SpriteRenderer"),
        (
            "belowHolder",
            "Spine=00000000,00000000,00000000:R00000000,00000000,00000000,3f800000",
        ),
        ("collider", "CircleCollider2D:-:-"),
    ] {
        shape(column, &edited(column, bad), 5);
    }
}

#[test]
fn tile_schema_order_and_bits_are_checked_at_parse_time() {
    let floor = row("tile tile_floor ");
    let road = row("tile tile_road ");
    let text = sample(&[floor, road]);
    PrefabTable::parse(&text).unwrap();
    shape(
        "tile column",
        &text.replacen("locateHeightOffset", "offset", 1),
        4,
    );
    shape("tile duplicate", &sample(&[floor, floor]), 6);
    shape("tile order", &sample(&[road, floor]), 6);
    shape("tile bits", &text.replacen("00000000", "3F800000", 1), 5);
    shape(
        "tile length",
        &sample(&[floor.rsplit_once(' ').unwrap().0]),
        5,
    );
    shape(
        "enemy after tile",
        &sample(&[floor, row("enemy enemy_1002_nsabr ")]),
        6,
    );
}
