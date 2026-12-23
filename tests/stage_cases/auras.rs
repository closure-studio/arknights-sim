//! The talent of Croissant: one below each of her modes, with an aura, and scaled by her first
//! skill in the second one.
use crate::common::{CHARS, ID, MIRROR, PREFABS, SABER, SKILLS, SLIME, replay};
use crate::members::{BOOTS, CROISSANT};
use crate::modes::{add, object};
use crate::skills::{component, nested};
use crate::slots::{RANG, SPOT, input, stage};
use crate::talents::passive;
use crate::unit_modes::{edited, field, read, record};
use arknights_sim::engine::{BattleController, Buff};
use arknights_sim::stage::{
    BlackboardValue, GameData, Input, Member, Module, Operation, PrefabData, Run,
};
use arknights_sim::stage::{Parameter, UnitRef};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

const DURIN: &str = "char_501_durin";
const NOIR: &str = "char_500_noirc";
const AURA: &str = "Torappu.Battle.Abilities.AuraAbility";
const TALENT: &str = "Torappu.Battle.Talent";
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
        if let Event::BuffOn { buff, key, .. } = &r.event {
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
            Event::BuffOn { uid, buff, .. } => ("on", uid, buff),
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

/// 93-p56b battle 3 until F4400. Rangers and Spot are below the levels of their talents, which no
/// run executes; so Croissant falls at F4412 here. Durin stands beside the corner.
#[test]
fn the_aura_and_the_modes_follow_the_capture() {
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
    replay::advance_to(&mut b, 4400);
    let expected = "330 5 on 1 C1 t_1[self]
        690 6 on 2 R1 t_1[aura]
        1231 7 off 1 C1 t_1[self]
        1231 7 off 2 R1 t_1[aura]
        1231 7 on 4 C1 t_1[self]
        1231 7 on 3 C1 s_1
        1232 6 on 5 R1 t_1[aura]
        1600 6 on 6 S1 t_1[aura]
        1800 5 off 5 R1 t_1[aura]
        1832 3 off 3 C1 s_1
        1832 3 off 4 C1 t_1[self]
        1832 3 off 6 S1 t_1[aura]
        1832 3 on 7 C1 t_1[self]
        1832 6 on 8 S1 t_1[aura]
        2732 7 off 7 C1 t_1[self]
        2732 7 off 8 S1 t_1[aura]
        2732 7 on 10 C1 t_1[self]
        2732 7 on 9 C1 s_1
        2733 6 on 11 S1 t_1[aura]
        3333 3 off 9 C1 s_1
        3333 3 off 10 C1 t_1[self]
        3333 3 off 11 S1 t_1[aura]
        3333 3 on 12 C1 t_1[self]
        3333 6 on 13 S1 t_1[aura]
        4000 6 on 14 R2 t_1[aura]
        4233 7 off 12 C1 t_1[self]
        4233 7 off 13 S1 t_1[aura]
        4233 7 off 14 R2 t_1[aura]
        4233 7 on 16 C1 t_1[self]
        4233 7 on 15 C1 s_1
        4234 6 on 17 S1 t_1[aura]
        4234 6 on 18 R2 t_1[aura]";
    let expected: Vec<_> = expected.lines().map(str::trim).collect();
    let names = ["C", "R", "D", "S"];
    assert_eq!(story(&b, &names), expected);
    replay::advance_to(&mut b, 4840);
    let fallen = "4412 7 off 15 C1 s_1
        4412 7 off 17 S1 t_1[aura]
        4412 7 off 18 R2 t_1[aura]
        4412 7 on 19 C1 t_1[self]
        4412 7 off 16 C1 t_1[self]";
    let fallen: Vec<_> = fallen.lines().map(str::trim).collect();
    assert_eq!(story(&b, &names)[expected.len()..], fallen);
}

/// 93-p56b battle 4: she leaves with her skill still on, and the finish of its buff leads through
/// the default mode, whose buff 7 never ends. Rangers without the talent falls at F3962.
#[test]
fn a_withdrawal_during_the_skill_follows_the_capture() {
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
        favor: 10070,
        potential: 5,
        skill: 0,
        skill_level: 10,
        module: module(3),
        ..input.squad[1].clone()
    };
    (input.squad[2].level, input.squad[3].level) = (30, 30);
    let mut b = begin("main_01-01", &PREFABS, &input);
    replay::advance_to(&mut b, 3900);
    let expected = "530 5 on 1 C1 t_1[self]
        530 6 on 2 R1 t_1[aura]
        770 7 off 1 C1 t_1[self]
        770 7 off 2 R1 t_1[aura]
        770 7 on 4 C1 t_1[self]
        770 7 on 3 C1 s_1
        771 6 on 5 R1 t_1[aura]
        1000 6 on 6 N1 t_1[aura]
        1650 5 off 3 C1 s_1
        1650 5 off 5 R1 t_1[aura]
        1650 5 off 6 N1 t_1[aura]
        1650 5 on 7 C1 t_1[self]
        1650 5 off 4 C1 t_1[self]
        3740 5 on 8 C2 t_1[self]
        3740 6 on 9 R1 t_1[aura]
        3740 6 on 10 N1 t_1[aura]";
    let expected: Vec<_> = expected.lines().map(str::trim).collect();
    let names = ["R", "C", "N", "D"];
    assert_eq!(story(&b, &names), expected);
    // The aura leaves Rangers alone after that.
    replay::advance_to(&mut b, 3990);
    let fallen = "3962 3 off 9 R1 t_1[aura]
        3980 7 off 8 C2 t_1[self]
        3980 7 off 10 N1 t_1[aura]
        3980 7 on 12 C2 t_1[self]
        3980 7 on 11 C2 s_1
        3981 6 on 13 N1 t_1[aura]";
    let fallen: Vec<_> = fallen.lines().map(str::trim).collect();
    assert_eq!(story(&b, &names)[expected.len()..], fallen);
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
fn croissant_loads_in_every_phase_with_each_level_of_her_first_skill() {
    let mut input = input(&[(CROISSANT, 150, (2, 2), 1)]);
    let builds = (1..=4).map(|level| ((0, 1, 0), level, 0));
    let builds = builds.chain((1..=7).map(|level| ((1, 1, 0), level, 0)));
    let builds = builds.chain((1..=10).map(|level| ((2, 80, 4), level, level % 4)));
    for (build, skill_level, module_level) in builds {
        let module = (module_level > 0).then(|| module(module_level).unwrap());
        input.squad[0] = croissant(build, (0, skill_level), module);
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

#[test]
fn an_aura_that_no_run_executes_is_refused_by_its_field() {
    let refused = |edit: &dyn Fn(&mut Value), field: &str| {
        let mut r = record("character", CROISSANT);
        edit(&mut r);
        let error = refusal(CROISSANT, &r, &[]).unwrap_or_else(|| panic!("{field} is accepted"));
        let expected = format!("{CROISSANT}.talents[0].candidates[0] {field}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    };
    for (class, path, value) in [
        (AURA, "_interruptAbilityOnDetach", json!(1)),
        (AURA, "_selector", json!([0, 1])),
        (AURA, "_selfOption", json!(1)),
        (AURA, "_removeBuffWhenAbilityDetached", json!(0)),
        (AURA, "_onlyAddBuffOnceForEachTarget", json!(1)),
        (AURA, "_ignoreOwnerFakeDeath", json!(1)),
        (AURA, "_buffs.0.lifeTimeType", json!(1)),
        (AURA, "_passiveBuffs.0.maxStackCnt", json!(2)),
        (VALIDATOR, "_targetOptions.targetSide", json!(2)),
        (VALIDATOR, "_targetOptions.targetMotion", json!(1)),
        (VALIDATOR, "_targetOptions.targetCategory", json!(3)),
        (VALIDATOR, "_targetOptions.ignoreTargetSide", json!(1)),
        (VALIDATOR, "_targetOptions.purposeMask", json!(1)),
        (VALIDATOR, "_targetOptions.professionMask", json!(1)),
        (
            VALIDATOR,
            "_targetOptions.excludeSomeAbnormalFlags",
            json!(1),
        ),
        (
            VALIDATOR,
            "_targetOptions.containSomeAbnormalFlags",
            json!(1),
        ),
        (VALIDATOR, "_targetOptions.checkUnitType", json!(1)),
        (VALIDATOR, "_targetOptions.excludedBuffKeys", json!(["key"])),
    ] {
        let edit = |r: &mut Value| *nested(component(r, class), path) = value.clone();
        let named = path.replace(".0.", "[0].").replace("_targetOptions.", "");
        let field = match class {
            AURA => format!("AuraAbility.{named}"),
            _ => format!("AuraAbility._targetValidator.{named}"),
        };
        refused(&edit, &field);
    }
    let edit = |r: &mut Value| *field(component(r, AURA), "_targetValidator") = json!([0, 0]);
    refused(&edit, "AuraAbility._targetValidator.class");
    // An attribute would change within the switch.
    let edit = |r: &mut Value| {
        let path = "_passiveBuffs.0.attributes.attributeModifiers";
        *nested(component(r, AURA), path) = json!([[2, 1, "00000000", 1, 0]]);
    };
    let modifiers = "AuraAbility._passiveBuffs[0].attributes.attributeModifiers";
    refused(&edit, modifiers);
    // Another range, and one that is turned.
    let host = |r: &mut Value| {
        let host = &field(component(r, AURA), "m_GameObject")[1];
        host.as_i64().unwrap()
    };
    let edit = |r: &mut Value| {
        let host = host(r);
        let mut extra = component(r, "Torappu.Battle.AutoLoadBoxRange").clone();
        extra[1] = json!("Torappu.Battle.GlobalRange");
        add(r, extra, 72, host);
    };
    refused(&edit, "Torappu.Battle.GlobalRange");
    let edit = |r: &mut Value| {
        let host = host(r);
        let objects = r.as_array_mut().unwrap().iter_mut();
        let mut transforms = objects.filter(|o| o[1] == "Transform");
        let own = transforms.find(|o| o[2][0][1] == host).unwrap();
        *field(own, "m_LocalScale") = json!(["40000000", "40000000", "40000000"]);
    };
    refused(&edit, "AuraAbility.m_LocalScale");
    // The object of its mode is off while another one is current, but not in the prefab.
    let edit = |r: &mut Value| {
        let host = host(r);
        *field(object(r, host), "m_IsActive") = json!(false);
    };
    refused(&edit, "Talent.m_IsActive");
}

/// Hangs the talent below the second mode on the parent of the one below the first, or on the root
/// of the operator.
fn move_talent(r: &mut Value, below_mode: bool) {
    let objects = r.as_array().unwrap().iter();
    let hosts: Vec<_> = objects.clone().filter(|o| o[1] == TALENT).collect();
    let transform = |host: &Value| {
        let mut transforms = objects.clone().filter(|o| o[1] == "Transform");
        transforms.find(|o| o[2][0] == *host).unwrap().clone()
    };
    let [first, second] = [hosts[0], hosts[1]].map(|talent| transform(&talent[2][0]));
    let father = |mut transform: Value| field(&mut transform, "m_Father").take();
    let (new, old) = (father(first), father(second.clone()));
    let root = objects
        .clone()
        .find(|o| o[1] == "Transform" && o[2].as_array().unwrap().last() == Some(&json!([0, 0])));
    let new = if below_mode {
        new
    } else {
        json!([0, root.unwrap()[0]])
    };
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    for object in &mut objects {
        if object[0] == second[0] {
            *field(object, "m_Father") = new.clone();
        } else if object[0] == old[1] {
            let children = field(object, "m_Children").as_array_mut().unwrap();
            children.retain(|child| child[1] != second[0]);
        } else if object[0] == new[1] {
            let children = field(object, "m_Children").as_array_mut().unwrap();
            children.push(json!([0, second[0]]));
        }
    }
}

#[test]
fn an_aura_has_a_mode_of_its_own_and_a_range() {
    let refused = |below_mode: bool, field: &str| {
        let mut r = record("character", CROISSANT);
        move_talent(&mut r, below_mode);
        let error = refusal(CROISSANT, &r, &[]).unwrap();
        let expected = format!("{CROISSANT}.talents[0].candidates[0] {field}");
        assert!(error.contains(&expected), "{expected}\n{error}");
    };
    refused(true, "AuraAbility: require one aura per mode");
    refused(
        false,
        "Talent.mode: require an aura below the object of a mode",
    );

    let mut characters = read(&format!("data/{CHARS}"));
    let candidate = &mut characters[CROISSANT]["talents"][0]["candidates"][0];
    candidate["rangeId"] = Value::Null;
    let (root, _) = stage(SLIME, |_, _| {});
    std::fs::write(root.0.join(CHARS), characters.to_string()).unwrap();
    let data = GameData::open(&root.0).unwrap();
    let mut input = input(&[(CROISSANT, 150, (2, 2), 1)]);
    input.squad[0].phase = 1;
    let error = Run::load(&data, ID, &PREFABS, &input)
        .err()
        .unwrap()
        .to_string();
    let expected = format!("{CROISSANT}.talents[0].candidates[0] rangeId: require a range key");
    assert!(error.contains(&expected), "{error}");
}

#[test]
fn the_other_scale_of_a_skill_is_refused() {
    let mut skills = read(&format!("data/{SKILLS}"));
    let level = &mut skills["skchr_moeshd_1"]["levels"][0];
    let mut entries = level["blackboard"].as_array_mut().unwrap().iter_mut();
    let scale = entries
        .find(|entry| entry["key"] == "talent_scale")
        .unwrap();
    scale["key"] = json!("scale_delta_to_one");
    let (root, _) = stage(SLIME, |_, _| {});
    std::fs::write(root.0.join(SKILLS), skills.to_string()).unwrap();
    let data = GameData::open(&root.0).unwrap();
    let refused = |skill| {
        let member = croissant((1, 1, 0), skill, None);
        let unit = data.assemble(&PREFABS, UnitRef::Member(&member)).unwrap();
        let mut errors = unit.unresolved.iter().map(|e| e.to_string());
        errors.any(|e| e.contains("_applyTalentScale: require a skill without scale_delta_to_one"))
    };
    assert!(refused((0, 1)));
    assert!(!refused((0, 2)));
}

/// How native buffs of one key stack depends on their type.
#[test]
fn no_other_buff_has_the_key_of_an_aura() {
    let mut spot = record("character", SPOT);
    passive(&mut spot, &[("moeshd_t_1[self]", "empty")]);
    assert_eq!(refusal(SPOT, &spot, &[SPOT]), None);
    passive(&mut spot, &[("moeshd_t_1[aura]", "empty")]);
    let error = refusal(SPOT, &spot, &[SPOT]).unwrap();
    let expected = format!("{CROISSANT} buff moeshd_t_1[aura]: require a key");
    assert!(error.contains(&expected), "{error}");

    let mut input = input(&[(CROISSANT, 330, (3, 5), 3), (DURIN, 1090, (4, 6), 3)]);
    input.squad[0].phase = 1;
    let mut b = begin("main_01-01", &PREFABS, &input);
    replay::advance_to(&mut b, 1100);
    let durin = b.operators().last().unwrap().0;
    let buff = |key: &str| Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let error = b.add_buff(durin, None, buff("moeshd_t_1[aura]"));
    assert_eq!(error.unwrap_err().field, "key");
    b.add_buff(durin, None, buff("moeshd_t_1")).unwrap();
}
