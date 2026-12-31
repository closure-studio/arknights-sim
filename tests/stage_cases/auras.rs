//! The talent of Croissant: one below each of her modes, with an aura, and scaled by her first
//! skill in the second one.
use crate::common::{CHARS, ID, MIRROR, PREFABS, SABER, SKILLS, SLIME, replay, shipped};
use crate::members::{BOOTS, CROISSANT};
use crate::modes::object;
use crate::skills::{component, nested};
use crate::slots::{RANG, SPOT, input, stage};
use crate::unit_modes::{edited, field, record};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{BlackboardValue, Input, Member, Module, Operation, PrefabData, Run};
use arknights_sim::stage::{Parameter, UnitRef};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

const DURIN: &str = "char_501_durin";
const NOIR: &str = "char_500_noirc";
const AURA: &str = "Torappu.Battle.Abilities.AuraAbility";
const TALENT: &str = "Torappu.Battle.Talent";
const MODE: &str = "Torappu.Battle.UnitMode";
const VALIDATOR: &str = "Torappu.Battle.TargetValidator";

fn module(level: i32) -> Option<Module> {
    let id = BOOTS.into();
    Some(Module { id, level })
}

/// `(frame, op, card)` after the deployments.
fn squad(deploy: &[crate::slots::Deploy<'_>], ops: &[(u32, u8, u32)]) -> Input {
    let mut input = input(deploy);
    let own = input.operations.clone();
    let later = ops.iter().map(|&(frame, op, card)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..own[card as usize - 1]
    });
    input.operations.extend(later);
    input.operations.sort_by_key(|op| op.stamp);
    input
}

fn begin(stage: &str, prefabs: &PrefabData, input: &Input) -> BattleController {
    let run = Run::load(&MIRROR, stage, prefabs, input).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// Every buff of Croissant as `frame phase on|off buff unit key`. The buffs count from 1, and so do
/// the deployments of each card, which `names` names.
fn story(b: &BattleController, names: &[&str]) -> Vec<String> {
    let events = || b.trace().unwrap().iter();
    let mut keys = HashMap::new();
    for r in events() {
        if let Event::BuffNew { buff, key, .. } = &r.event {
            if let Some(key) = key.strip_prefix("moeshd_") {
                keys.insert(*buff, key);
            }
        }
    }
    let mut order: Vec<_> = keys.keys().copied().collect();
    order.sort();
    let mut units = HashMap::new();
    let mut deployed = vec![0; names.len()];
    for r in events() {
        if let Event::Deploy { uid, card, .. } = r.event {
            let card = card as usize - 1;
            deployed[card] += 1;
            units.insert(uid, format!("{}{}", names[card], deployed[card]));
        }
    }
    let line = |r: &arknights_sim::trace::Record| {
        let (word, uid, buff) = match r.event {
            Event::BuffOn { uid, buff } => ("on", uid, buff),
            Event::BuffOff { uid, buff } => ("off", uid, buff),
            _ => return None,
        };
        let key = keys.get(&buff)?;
        let (phase, buff) = (r.phase? as u8 + 1, order.binary_search(&buff).unwrap() + 1);
        let unit = &units[&uid];
        Some(format!("{} {phase} {word} {buff} {unit} {key}", r.frame))
    };
    events().filter_map(line).collect()
}

/// 120-r2a.6 F480: Shining's own circle comes before Dobermann's, though she arrived later.
#[test]
fn new_aura_contacts_follow_collider_places_not_unit_ids() {
    let mut setup = input(&[
        ("char_130_doberm", 60, (5, 6), 3),
        ("char_147_shining", 480, (4, 8), 3),
    ]);
    for (m, (level, skill)) in setup.squad.iter_mut().zip([(70, 0), (90, 1)]) {
        (m.phase, m.level, m.skill, m.skill_level) = (2, level, skill, 7);
    }
    setup.operations[0].stamp = 0x3ffffff0;
    setup.operations[1].stamp = 0x417ffff0;
    let mut b = begin("main_09-11", &PREFABS, &setup);
    replay::advance_to(&mut b, 481);
    let trace = b.trace().unwrap();
    let deployed: Vec<_> = trace
        .iter()
        .filter_map(|row| match row.event {
            Event::Deploy { uid, .. } => Some(uid),
            _ => None,
        })
        .collect();
    assert_eq!(deployed.len(), 2);
    let targets: Vec<_> = trace
        .iter()
        .filter_map(|row| match row.event {
            Event::Touch {
                uid,
                index: 0,
                target,
                ..
            } if uid == deployed[1] => Some(target),
            _ => None,
        })
        .collect();
    assert_eq!(targets, [deployed[1], deployed[0]]);
}

/// Her fall during the skill, which the captures do not have, goes like her withdrawal in 93-p56b
/// battle 4 (F1650). Rangers and Spot have no talents yet, so that she falls.
#[test]
fn the_fall_of_its_operator_ends_an_aura() {
    let mut input = squad(
        &[
            (CROISSANT, 330, (3, 5), 3),
            (RANG, 690, (4, 5), 2),
            (DURIN, 1090, (4, 6), 3),
            (SPOT, 1600, (3, 6), 3),
        ],
        &[(1800, 1, 2), (4000, 0, 2)],
    );
    let croissant = &mut input.squad[0];
    (croissant.phase, croissant.skill, croissant.skill_level) = (1, 0, 1);
    input.squad[2].level = 30;
    let mut b = begin("main_01-01", &PREFABS, &input);
    replay::advance_to(&mut b, 4840);
    let expected = [
        "4412 7 off 15 C1 s_1",
        "4412 7 off 17 S1 t_1[aura]",
        "4412 7 off 18 R2 t_1[aura]",
        "4412 7 on 19 C1 t_1[self]",
        "4412 7 off 16 C1 t_1[self]",
    ];
    let story = story(&b, &["C", "R", "D", "S"]);
    assert_eq!(story[story.len() - 5..], expected);
}

/// Rangers falls at F3962, and the aura that ends at F3980 leaves the buff of a unit alone that is
/// gone.
#[test]
fn an_aura_leaves_the_fallen_alone() {
    let mut input = squad(
        &[
            (RANG, 30, (4, 5), 2),
            (CROISSANT, 530, (3, 5), 3),
            (NOIR, 1000, (3, 6), 3),
            (DURIN, 1450, (4, 6), 3),
        ],
        &[(1650, 1, 2), (3740, 0, 2)],
    );
    input.squad[1] = Member {
        phase: 2,
        level: 80,
        favor: 50,
        potential: 5,
        skill: 0,
        skill_level: 10,
        module: module(3),
        ..input.squad[1].clone()
    };
    (input.squad[2].level, input.squad[3].level) = (30, 30);
    let mut b = begin("main_01-01", &PREFABS, &input);
    replay::advance_to(&mut b, 3990);
    let expected = [
        "3740 6 on 9 R1 t_1[aura]",
        "3740 6 on 10 N1 t_1[aura]",
        "3962 3 off 9 R1 t_1[aura]",
        "3980 7 off 8 C2 t_1[self]",
        "3980 7 off 10 N1 t_1[aura]",
        "3980 7 on 12 C2 t_1[self]",
        "3980 7 on 11 C2 s_1",
        "3981 6 on 13 N1 t_1[aura]",
    ];
    let story = story(&b, &["R", "C", "N", "D"]);
    assert_eq!(story[story.len() - 8..], expected);
}

fn croissant(build: (usize, i32, u32), skill: (i32, i32), module: Option<Module>) -> Member {
    let (phase, level, potential) = build;
    Member {
        phase,
        level,
        potential,
        skill: skill.0,
        skill_level: skill.1,
        module,
        ..input(&[(CROISSANT, 150, (2, 2), 1)]).squad.remove(0)
    }
}

/// The bits of `prob` of the default mode and of the mode of the skill, her own and of the aura.
/// Those of E1 at skill level 1 and of the third module level at rank 5 and skill level 10 are
/// captured (93-p56b #1249869, #1249873, #1630454, #1630456).
#[test]
fn the_first_skill_scales_only_the_talent_below_its_mode() {
    let default = |own: f32, aura: f32| [own.to_bits(), aura.to_bits()];
    for (build, module_level, skill, base, scaled) in [
        (
            (1, 1, 0),
            0,
            (0, 1),
            [1036831949, 1028443341],
            [1038174127, 1029785519],
        ),
        (
            (2, 80, 5),
            3,
            (0, 10),
            [1050253722, 1041865114],
            [1058642330, 1050253722],
        ),
        (
            (1, 1, 4),
            0,
            (0, 4),
            default(0.13, 0.065),
            default(0.13 * 1.4, 0.065 * 1.4),
        ),
        (
            (2, 1, 0),
            0,
            (0, 7),
            default(0.2, 0.1),
            default(0.2 * 1.7, 0.1 * 1.7),
        ),
        (
            (2, 1, 4),
            0,
            (0, 8),
            default(0.23, 0.115),
            default(0.23 * 1.8, 0.115 * 1.8),
        ),
        // The first level of the module leaves the talent alone.
        ((2, 80, 0), 1, (0, 10), default(0.2, 0.1), default(0.4, 0.2)),
        (
            (2, 80, 0),
            2,
            (0, 10),
            default(0.24, 0.12),
            default(0.48, 0.24),
        ),
        (
            (2, 80, 4),
            2,
            (0, 10),
            default(0.27, 0.135),
            default(0.54, 0.27),
        ),
        (
            (2, 80, 0),
            3,
            (0, 10),
            default(0.27, 0.135),
            default(0.54, 0.27),
        ),
        // Without the first skill nothing scales it.
        (
            (1, 1, 0),
            0,
            (-1, 0),
            default(0.1, 0.05),
            default(0.1, 0.05),
        ),
        ((1, 1, 0), 0, (1, 1), default(0.1, 0.05), default(0.1, 0.05)),
    ] {
        let module = (module_level > 0).then(|| module(module_level).unwrap());
        let member = croissant(build, skill, module);
        let unit = MIRROR.assemble(&PREFABS, UnitRef::Member(&member)).unwrap();
        let bits = |p: &Parameter| match (&*p.key, &p.value) {
            ("moeshd_t_1[self].prob" | "moeshd_t_1[aura].prob", BlackboardValue::Number(n)) => {
                n.to_bits()
            }
            other => panic!("{other:?}"),
        };
        let talents = unit.talents.iter();
        let talents = talents.map(|t| (t.definition.mode, t.received.iter().map(bits).collect()));
        let expected = [(Some(0), base.to_vec()), (Some(1), scaled.to_vec())];
        assert_eq!(talents.collect::<Vec<_>>(), expected, "{member:?}");
    }
    let member = croissant((0, 50, 5), (0, 4), None);
    let unit = MIRROR.assemble(&PREFABS, UnitRef::Member(&member)).unwrap();
    assert!(unit.talents.is_empty());
}

#[test]
fn croissant_loads_in_every_phase_with_each_level_of_her_skills() {
    let mut input = input(&[(CROISSANT, 150, (2, 2), 1)]);
    let rank = |level: i32| level as u32 % 6;
    let none = |skill, level| ((1, 1, rank(level)), (skill, level), None);
    let builds = (1..=4).map(|level| ((0, 1, rank(level)), (0, level), None));
    let builds = builds.chain((1..=7).map(|level| none(0, level)));
    let mut builds: Vec<_> = builds.chain((1..=7).map(|level| none(1, level))).collect();
    for level in 1..=10 {
        let worn = match level % 5 {
            0 => None,
            4 => Some(Module {
                id: "uniequip_001_moeshd".into(),
                level: 1,
            }),
            tier => module(tier),
        };
        builds.push(((2, 80, rank(level)), (0, level), worn.clone()));
        builds.push(((2, 80, 5 - rank(level)), (1, level), worn));
    }
    for (build, skill, module) in builds {
        input.squad[0] = croissant(build, skill, module);
        let error = Run::load(&MIRROR, ID, &PREFABS, &input).err();
        assert!(error.is_none(), "{:?}: {}", input.squad[0], error.unwrap());
    }
}

/// The loading of Croissant E1 with `others`, in the export with this record of `character`.
fn refusal(character: &str, record: &Value, others: &[&str]) -> Option<String> {
    let (_export, prefabs) = edited(&[SLIME, SABER], "character", character, record);
    let mut deploy = vec![(CROISSANT, 150, (2, 2), 1)];
    deploy.extend(others.iter().map(|other| (*other, 160, (2, 3), 1)));
    let mut input = input(&deploy);
    for member in &mut input.squad {
        member.phase = 1;
    }
    let run = Run::load(&MIRROR, ID, &prefabs, &input);
    run.err().map(|e| e.to_string())
}

const BOX: &str = "Torappu.Battle.AutoLoadBoxRange";

#[test]
fn an_aura_that_no_run_executes_is_refused_by_its_field() {
    let refused = |edit: &dyn Fn(&mut Value), field: &str| {
        let mut r = record("character", CROISSANT);
        edit(&mut r);
        let error = refusal(CROISSANT, &r, &[]).unwrap_or_else(|| panic!("{field} is accepted"));
        assert!(error.contains(field), "{field}\n{error}");
    };
    for (class, path, value) in [
        (AURA, "_interruptAbilityOnDetach", json!(1)),
        (AURA, "_selector", json!([0, 1])),
        (AURA, "_selfOption", json!(1)),
        (AURA, "_removeBuffWhenTargetLeave", json!(0)),
        (AURA, "_removeBuffWhenAbilityDetached", json!(0)),
        (AURA, "_onlyAddBuffOnceForEachTarget", json!(1)),
        (AURA, "_ignoreOwnerFakeDeath", json!(1)),
        (AURA, "_passiveBuffs.0.overrideType", json!(5)),
        (VALIDATOR, "_targetOptions.targetSide", json!(2)),
        (VALIDATOR, "_targetOptions.ignoreTargetSide", json!(1)),
    ] {
        let edit = |r: &mut Value| *nested(component(r, class), path) = value.clone();
        let named = path.replace(".0.", "[0].").replace("_targetOptions.", "");
        let field = match class {
            AURA => format!("AuraAbility.{named}"),
            _ => format!("TargetValidator._targetOptions.{named}"),
        };
        if path == "_selector" || path.ends_with("overrideType") {
            refused(&edit, &field);
        } else {
            let mut r = record("character", CROISSANT);
            edit(&mut r);
            assert_eq!(refusal(CROISSANT, &r, &[]), None, "{path}");
        }
    }
    let edit = |r: &mut Value| *field(component(r, AURA), "_targetValidator") = json!([0, 0]);
    refused(&edit, "AuraAbility._targetValidator");
    // The attack time would change within the switch.
    let edit = |r: &mut Value| {
        let path = "_passiveBuffs.0.attributes.attributeModifiers";
        *nested(component(r, AURA), path) = json!([[7, 1, "00000000", 1, 0]]);
    };
    let mut r = record("character", CROISSANT);
    edit(&mut r);
    assert_eq!(refusal(CROISSANT, &r, &[]), None);
    // Another range, and one turned by an eighth about z.
    let host = |r: &mut Value| {
        let host = &field(component(r, AURA), "m_GameObject")[1];
        host.as_i64().unwrap()
    };
    let edit = |r: &mut Value| {
        let host = host(r);
        let mut ranges = r.as_array_mut().unwrap().iter_mut();
        let own = ranges.find(|o| o[1] == BOX && o[2][0][1] == host);
        own.unwrap()[1] = json!("Torappu.Battle.HollowInfiniteLineRange");
    };
    refused(&edit, "HollowInfiniteLineRange");
    let edit = |r: &mut Value| {
        let host = host(r);
        let objects = r.as_array_mut().unwrap().iter_mut();
        let mut transforms = objects.filter(|o| o[1] == "Transform");
        let own = transforms.find(|o| o[2][0][1] == host).unwrap();
        *field(own, "m_LocalRotation") = json!(["00000000", "00000000", "3ec3ef15", "3f6c835e"]);
    };
    refused(&edit, "AutoLoadBoxRange.m_LocalRotation");
    // The object of its mode is off while another one is current, but not in the prefab.
    let edit = |r: &mut Value| {
        let host = host(r);
        *field(object(r, host), "m_IsActive") = json!(false);
    };
    let mut r = record("character", CROISSANT);
    edit(&mut r);
    assert!(refusal(CROISSANT, &r, &[]).is_some());
}

/// The Transform beside this component.
fn transform(r: &Value, component: &Value) -> Value {
    let mut transforms = r.as_array().unwrap().iter();
    let beside = |o: &&Value| o[1] == "Transform" && o[2][0] == component[2][0];
    transforms.find(beside).unwrap()[0].clone()
}

/// Hangs the object of the Transform `child` below that of `father`.
fn hang(r: &mut Value, child: &Value, father: &Value) {
    let mut old = Value::Null;
    for object in r.as_array_mut().unwrap() {
        if object[0] == *child {
            old = std::mem::replace(field(object, "m_Father"), json!([0, father]));
        }
    }
    for object in r.as_array_mut().unwrap() {
        if object[0] == old[1] {
            let children = field(object, "m_Children").as_array_mut().unwrap();
            children.retain(|link| link[1] != *child);
        } else if object[0] == *father {
            let children = field(object, "m_Children").as_array_mut().unwrap();
            children.push(json!([0, child]));
        }
    }
}

#[test]
fn a_talent_belongs_below_a_mode_by_its_ability() {
    let all = |r: &Value, class: &str| {
        let objects = r.as_array().unwrap().iter();
        let found = objects.filter(|o| o[1] == class);
        found.map(|o| transform(r, o)).collect::<Vec<_>>()
    };
    let accepts = |character: &str, r: &Value| {
        assert_eq!(refusal(character, r, &[SPOT]), None);
    };
    let mut r = record("character", CROISSANT);
    let [talents, modes] = [TALENT, MODE].map(|class| all(&r, class));
    let root = all(&r, "Torappu.Battle.Character");
    let mut both = r.clone();
    hang(&mut both, &talents[1], &modes[0]);
    accepts(CROISSANT, &both);
    hang(&mut r, &talents[1], &root[0]);
    accepts(CROISSANT, &r);
    let mut r = record("character", SPOT);
    let [talents, modes] = [TALENT, MODE].map(|class| all(&r, class));
    hang(&mut r, &talents[0], &modes[0]);
    accepts(SPOT, &r);
}

#[test]
fn a_talent_without_its_own_range_uses_the_parent_range() {
    let mut croissant = shipped(CHARS, CROISSANT);
    let (root, _) = stage(SLIME, |level, _| {
        level["options"]["initialCost"] = json!(99);
        level["waves"][0]["fragments"][0]["actions"][0]["preDelay"] = json!(60);
    });
    let mut input = input(&[(CROISSANT, 150, (3, 5), 1), (SPOT, 180, (3, 6), 1)]);
    input.squad[0].phase = 1;
    for (range, adjacent) in [(json!("x-5"), true), (Value::Null, false)] {
        croissant["talents"][0]["candidates"][0]["rangeId"] = range;
        let rows = json!({ CROISSANT: croissant });
        std::fs::write(root.0.join(CHARS), rows.to_string()).unwrap();
        let data = root.data();
        let run = Run::load(&data, ID, &PREFABS, &input).unwrap();
        let mut b = replay::recorded(Arc::new(run), 0);
        replay::advance_to(&mut b, 220);
        assert_eq!(b.operators().count(), 2);
        let buffs = story(&b, &["C", "S"]);
        assert!(
            buffs.iter().any(|r| r.ends_with(" C1 t_1[self]")),
            "{buffs:?}"
        );
        assert_eq!(
            buffs.iter().any(|r| r.ends_with(" S1 t_1[aura]")),
            adjacent,
            "{buffs:?}"
        );
    }
}

#[test]
fn delta_to_one_and_ordinary_scale_are_both_supported() {
    let mut row = shipped(SKILLS, "skchr_moeshd_1");
    let level = &mut row["levels"][0];
    let mut entries = level["blackboard"].as_array_mut().unwrap().iter_mut();
    let scale = entries
        .find(|entry| entry["key"] == "talent_scale")
        .unwrap();
    scale["key"] = json!("scale_delta_to_one");
    let (root, _) = stage(SLIME, |_, _| {});
    let rows = json!({ "skchr_moeshd_1": row });
    std::fs::write(root.0.join(SKILLS), rows.to_string()).unwrap();
    let data = root.data();
    for (skill, expected) in [((0, 1), (0.1_f32 - 1.) * 1.1 + 1.), ((0, 2), 0.1 * 1.2)] {
        let member = croissant((1, 1, 0), skill, None);
        let unit = data.assemble(&PREFABS, UnitRef::Member(&member)).unwrap();
        assert!(unit.unresolved.is_empty(), "{:?}", unit.unresolved);
        let probability = |mode| {
            let talent = unit
                .talents
                .iter()
                .find(|t| t.definition.mode == Some(mode))
                .unwrap();
            &talent
                .received
                .iter()
                .find(|p| p.key == "moeshd_t_1[self].prob")
                .unwrap()
                .value
        };
        assert_eq!(probability(0), &BlackboardValue::Number(0.1));
        assert_eq!(probability(1), &BlackboardValue::Number(expected));
    }
}

/// BasicTalent.isRootTalent 2A77554: only one outside the modes names the default.
#[test]
fn a_talent_of_a_mode_does_not_name_the_default_mode() {
    let mut r = record("character", CROISSANT);
    for talent in r
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .filter(|o| o[1] == TALENT)
    {
        *field(talent, "_defaultModeIndex") = json!(1);
    }
    let input = squad(&[(CROISSANT, 150, (2, 2), 1)], &[]);
    let leaves = |prefabs: &PrefabData| {
        let mut input = input.clone();
        input.squad[0] = croissant((1, 1, 0), (-1, 0), None);
        let mut b = begin(ID, prefabs, &input);
        while b.operators().next().is_none() {
            assert!(b.fixed_frame_cnt() < 1000);
            b.on_tick(|_, _| {});
        }
        let id = b.operators().next().unwrap().0;
        b.switch_mode(id, 0).unwrap()
    };
    let (_export, prefabs) = edited(&[SLIME, SABER], "character", CROISSANT, &r);
    assert!(!leaves(&prefabs), "she is not in the first mode");
}
