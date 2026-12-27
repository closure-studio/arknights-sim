//! The class Heal: the attack of Hibiscus, and the skill with which Cardigan and Matoimaru heal
//! themselves.
use crate::common::{ID, MIRROR, PREFABS, SABER, SLIME};
use crate::skills::{component, member, prefab_with};
use crate::unit_modes::{edited, field, record};
use arknights_sim::stage::{Input, Member, PrefabData, Run};
use serde_json::{Value, json};

const HIBISCUS: &str = "char_120_hibisc";
const CARDIGAN: &str = "char_209_ardign";
const MATOIMARU: &str = "char_289_gyuki";
const HEAL: &str = "Torappu.Battle.Abilities.Heal";
const SELF: &str = "skcom_heal_self";

fn load(prefabs: &PrefabData, member: Member) -> Result<Run, String> {
    // A highland and a ground tile of main_00-01.
    let tile = if member.character == HIBISCUS {
        (4, 3)
    } else {
        (2, 2)
    };
    let mut input: Input = crate::slots::input(&[(&member.character, 1, tile, 1)]);
    input.squad = vec![member];
    Run::load(&MIRROR, ID, prefabs, &input).map_err(|e| e.to_string())
}

/// `every_build_of_matoimaru_and_plume_loads_with_its_buffs` has those of Matoimaru.
#[test]
fn heal_builds_project_the_unlocked_skill_and_its_cost() {
    for id in [HIBISCUS, CARDIGAN] {
        for (phase, top, ranks) in [(0, 40, 4), (1, 55, 7)] {
            for level in [1, top] {
                for potential in 0..=5 {
                    let casts = (1..=ranks).map(|rank| (0, rank));
                    for (skill, rank) in casts.chain([(-1, 0)]) {
                        let mut member = member(id, phase, skill, rank);
                        (member.level, member.potential) = (level, potential);
                        let what = format!("{member:?}");
                        let unit = MIRROR
                            .assemble(&PREFABS, arknights_sim::stage::UnitRef::Member(&member))
                            .unwrap();
                        assert_eq!(unit.skill.is_some(), skill >= 0, "{what}");
                        if let Some(config) = unit.skill {
                            assert!(config.sp.cost > 0, "{what}");
                        }
                        load(&PREFABS, member).unwrap_or_else(|e| panic!("{what}: {e}"));
                    }
                }
            }
        }
    }
}

/// State entry, payment and HP: `a_heal_of_oneself_follows_the_payment_at_once_and_lasts_a_period`.
/// Animation, event and timing: `a_cast_that_has_waited_in_vain_no_longer_listens` and
/// `a_short_animation_can_run_out_of_predelay_before_its_marker`.
#[test]
fn a_self_heal_checks_selector_references_independently_of_timing() {
    // The ability itself in the place of the selector.
    let ability = json!([0, 4049994279278373242_i64]);
    // The ID of a GameObject names no component.
    let object = json!([0, record("skill", SELF)[0][0]]);
    for (class, path, value) in [
        ("Torappu.Battle.CastSkill", "_switchToState", json!(1)),
        (HEAL, "_selector", ability),
        (HEAL, "_selector", object),
        (HEAL, "_selector", json!([0, 0])),
        (HEAL, "_selectTargetTiming", json!(1)),
        (HEAL, "_waitForAttackEvent", json!(1)),
        (HEAL, "_faceToTarget", json!(1)),
        (HEAL, "_isHpRatio", json!(0)),
        (HEAL, "_preDelay", json!("3f800000")),
        (HEAL, "_animKey", json!("Attack")),
        (HEAL, "_timeMode", json!(1)),
        (HEAL, "_cooldown", json!("3f800000")),
    ] {
        let (_root, prefabs) = prefab_with(SELF, class, path, value.clone());
        for (id, row) in [
            (CARDIGAN, "skcom_heal_self[1]"),
            (MATOIMARU, "skcom_heal_self[2]"),
        ] {
            let m = member(id, 0, 0, 1);
            if path == "_selector" && value[1] != 0 {
                let error = load(&prefabs, m).err().unwrap();
                assert!(
                    error.contains(&format!("{row} level 1 prefab {SELF} Heal._selector")),
                    "{error}"
                );
            } else {
                assert_eq!(load(&prefabs, m).err(), None, "{path}");
            }
        }
    }
}

#[test]
fn a_heal_as_an_attack_reads_its_ratio_and_timing() {
    let why = |name: &str, value: Value| {
        let mut r = record("character", HIBISCUS);
        *field(component(&mut r, HEAL), name) = value;
        let (_export, prefabs) = edited(&[SLIME, SABER], "character", HIBISCUS, &r);
        load(&prefabs, member(HIBISCUS, 1, -1, 0)).err()
    };
    for (name, value) in [
        ("_isHpRatio", json!(1)),
        ("_isCont", json!(1)),
        ("_waitForAttackEvent", json!(0)),
        ("_selectTargetSource", json!(1)),
        ("_faceToTarget", json!(0)),
        ("_animKey", json!("")),
    ] {
        assert_eq!(why(name, value), None, "{name}");
        let error = why(name, json!(99)).unwrap_or_else(|| panic!("{name} is not checked"));
        let expected = format!("_attack.{name}: require ");
        assert!(error.contains(&expected), "{error}");
    }
}
