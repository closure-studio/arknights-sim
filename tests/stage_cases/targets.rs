//! Croissant's S2, an attack that an operation casts on everyone around her, whom it pushes away and
//! stuns.
use crate::common::{
    CHARS, CONSTANTS, ID, MIRROR, PREFABS, Root, SABER, SKILLS, SLIME, TEMPLATES, replay, shipped,
};
use crate::sequences::HERS;
use crate::skills::{component, member, nested, prefab_with, row_of};
use crate::slots::{MELEE, input, stage};
use crate::stun::{Stun, find};
use crate::talents::without_empty;
use crate::unit_modes::{edited, read, record};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{GameData, Input, Operation, PrefabData, Run, UnitRef};
use arknights_sim::trace::{Event, Record};
use serde_json::json;
use std::sync::Arc;

const CROISSANT: &str = "char_201_moeshd";
const S2: &str = "skchr_moeshd_2";
const BUBBLE: &str = "char_381_bubble";
const METEOR: &str = "char_126_shotst";
const POPUKAR: &str = "char_281_popka";
const CHARACTER: &str = "Torappu.Battle.Character";
/// UID of Croissant and of the two slimes.
const CASTER: u32 = crate::stun::OPERATOR;
const FIRST: u32 = crate::stun::ENEMY;
const SECOND: u32 = FIRST + 1;
/// The event of its clip comes 23 frames after the cast, and the clip lasts 35 (92-p56a battle 0,
/// seq 121295-128121).
const EVENT: u32 = 23;
const LENGTH: u32 = 35;

/// S2 at level 1 from the start, with its SP, against two slimes on route 0 of main_04-02: two tiles
/// a second from (1,0) right to (1,3), then up to (3,3), a second apart from `delay` seconds on. The
/// push at this level has the force of its table for a level of 1 less `mass`.
fn data(delay: i32, mass: i32) -> (Root, GameData) {
    let (root, _) = stage(SLIME, |level, enemy| {
        let action = &mut level["waves"][0]["fragments"][0]["actions"][0];
        (action["count"], action["preDelay"]) = (json!(2), json!(delay));
        let attributes = &mut enemy["attributes"];
        attributes["moveSpeed"]["m_value"] = json!(2.);
        attributes["massLevel"] = json!({ "m_defined": true, "m_value": mass });
    });
    let mut row = shipped(SKILLS, S2);
    let level = &mut row["levels"][0];
    level["spData"]["initSp"] = level["spData"]["spCost"].clone();
    let mut croissant = shipped(CHARS, CROISSANT);
    let skills = &mut croissant["skills"];
    skills[1]["unlockCond"] = skills[0]["unlockCond"].clone();
    let characters = json!({ CROISSANT: croissant });
    for (file, value) in [(SKILLS, json!({ S2: row })), (CHARS, characters)] {
        std::fs::write(root.0.join(file), value.to_string()).unwrap();
    }
    let data = root.data();
    (root, data)
}

/// Croissant on (1,4), beside the turn of the route, with `ops`, each a frame and a code. Her range is
/// a cross.
fn battle(data: &GameData, ops: &[(u32, u8)]) -> BattleController {
    battle_with((data, &PREFABS), ops)
}

fn battle_with((data, prefabs): (&GameData, &PrefabData), ops: &[(u32, u8)]) -> BattleController {
    let mut input = input(&[(CROISSANT, 1, (1, 4), 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (1, 1);
    let deploy = input.operations[0];
    let op = |&(frame, op): &(u32, u8)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..deploy
    };
    input.operations.extend(ops.iter().map(op));
    let run = Run::load(data, ID, prefabs, &input).unwrap();
    replay::recorded(Arc::new(run), 0)
}

/// What Croissant does and what happens to the enemies, each behind its frame.
fn story(b: &BattleController) -> Vec<(u32, String)> {
    let buffs = replay::buffs(b);
    let word = |r: &Record| {
        Some(match &r.event {
            Event::Sp { before, after, .. } if after < before => format!("pay {}", before >> 32),
            Event::Cast {
                uid: CASTER,
                target,
                ..
            } => format!("cast {target}"),
            Event::Effect {
                uid: CASTER,
                target,
                ..
            } => format!("effect {target}"),
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } => format!("{} on {uid}", buffs[buff].1),
            Event::BuffOff { uid, buff } => format!("{} off {uid}", buffs[buff].1),
            Event::Modify {
                uid,
                target_type: 0,
                ..
            } => format!("hit {uid}"),
            Event::CastEnd {
                uid: CASTER,
                reason,
                ..
            } => format!("end {reason}"),
            Event::UnitState {
                uid: uid @ (FIRST | SECOND),
                to: 4,
                ..
            } => format!("stun {uid}"),
            _ => return None,
        })
    };
    let records = b.trace().unwrap().iter();
    records.filter_map(|r| Some((r.frame, word(r)?))).collect()
}

/// Row 24: a cast at F142 finds the first slime at its event, and one at F165 the second alone, though
/// the first was the one there when it began. In between both are there. Row 40: a push without force
/// leaves only the stun and the damage.
#[test]
fn a_strike_hits_whoever_is_around_at_its_event() {
    let casts = [
        (142, &[FIRST][..]),
        (152, &[FIRST, SECOND]),
        (165, &[SECOND]),
    ];
    for (mass, (cast, targets)) in [0, 4].into_iter().flat_map(|mass| casts.map(|c| (mass, c))) {
        let (_root, data) = data(2, mass);
        let mut b = battle(&data, &[(cast, 2)]);
        // The stun lasts 2.5 s, of which the first tick is in the next frame.
        replay::advance_to(&mut b, cast + EVENT + 76);
        let mut expected = vec![(cast, "cast 0".to_owned()), (cast, "pay 22".to_owned())];
        for uid in targets {
            // The push, whose buff is over with its start (274D730), and the stun come before the damage, one
            // target after the other.
            let hit = ["effect", "moeshd_s_2 off", "stun on", "hit"];
            expected.extend(hit.map(|word| (cast + EVENT, format!("{word} {uid}"))));
            // It shows when the push is over, which the end of the frame of the event shows already.
            let slides = |r: &&Record| matches!(r.event, Event::UnitEnd { uid: u, state: 9, .. } if u == *uid);
            let after = b.trace().unwrap().iter().filter(|r| r.frame > cast + EVENT);
            let slid = after.filter(slides).count() as u32;
            assert_eq!(slid > 0, mass == 0, "F{cast} {uid}");
            expected.push((cast + EVENT + 1 + slid, format!("stun {uid}")));
        }
        let each = |word: &'static str| targets.iter().map(move |uid| format!("{word} {uid}"));
        // It ends with its clip, long before its cooldown.
        expected.push((cast + LENGTH, "end 0".to_owned()));
        expected.extend(each("stun off").map(|word| (cast + EVENT + 76, word)));
        expected.sort_by_key(|&(frame, _)| frame);
        assert_eq!(story(&b), expected);
    }
}

/// Row 25.
#[test]
fn a_strike_needs_no_target() {
    let (_root, data) = data(1000, 0);
    let mut b = battle(&data, &[(60, 2)]);
    replay::advance_to(&mut b, 120);
    let expected = [(60, "cast 0"), (60, "pay 22"), (60 + LENGTH, "end 0")];
    assert_eq!(
        story(&b),
        expected.map(|(frame, word)| (frame, word.to_owned()))
    );
}

/// Row 26: a stun and a withdrawal, each in the frame before the event of a cast that would hit.
#[test]
fn a_strike_that_is_interrupted_hits_no_one() {
    let (_root, data) = data(2, 0);
    let last = 142 + EVENT - 1;
    for ops in [&[(142, 2)][..], &[(142, 2), (last, 1)]] {
        let mut b = battle(&data, ops);
        replay::advance_to(&mut b, last - 1);
        if ops.len() == 1 {
            let id = find(&b, CASTER);
            b.stun(id);
        }
        replay::advance_to(&mut b, 200);
        let mut story = story(&b);
        story.retain(|(_, word)| *word != format!("stun on {CASTER}"));
        let expected = [(142, "cast 0"), (142, "pay 22"), (last, "end 1")];
        let expected = expected.map(|(frame, word)| (frame, word.to_owned()));
        assert_eq!(story, expected, "{ops:?}");
    }
}

/// Each rule that only an attack with a selector, with buffs or on a CastSkill has.
#[test]
fn a_strike_that_no_battle_executes_is_refused_by_its_field() {
    let ranged = "Torappu.Battle.Abilities.RangedAttack";
    let cast = "Torappu.Battle.CastSkill";
    let selector = "Torappu.Battle.SecondaryFilterAdvancedSelector";
    let own = |path: &str| format!("_activeBuffs.0.{path}");
    for (skill, class, path, value, field) in [
        (
            1,
            cast,
            "_switchToState".to_owned(),
            json!(0),
            "CastSkill._switchToState",
        ),
        (
            1,
            ranged,
            "_selector".into(),
            json!([0, 0]),
            "RangedAttack._selectTargetSource",
        ),
        (
            1,
            ranged,
            "_selectTargetTiming".into(),
            json!(2),
            "RangedAttack._selectTargetTiming",
        ),
        (
            1,
            ranged,
            "_allowNoTarget".into(),
            json!(0),
            "RangedAttack._allowNoTarget",
        ),
        (
            1,
            ranged,
            "_timeMode".into(),
            json!(3),
            "RangedAttack._timeMode",
        ),
        (
            1,
            ranged,
            "_projectileKey".into(),
            json!("projectile_arrow"),
            "RangedAttack._projectileKey",
        ),
        (
            1,
            ranged,
            "_atkScaleKey".into(),
            json!("x"),
            "RangedAttack._atkScaleKey",
        ),
        (
            1,
            selector,
            "_postFilter".into(),
            json!(999),
            "RangedAttack._selector._postFilter",
        ),
        (
            0,
            ranged,
            "_selectTargetTiming".into(),
            json!(1),
            "RangedAttack._selectTargetTiming",
        ),
        // The attack speed.
        (
            0,
            ranged,
            own("attributes.attributeModifiers.0.attributeType"),
            json!(7),
            "RangedAttack._activeBuffs[0].attributes.attributeModifiers",
        ),
        (
            0,
            ranged,
            own("attributes.abnormalFlags"),
            json!([20]),
            "RangedAttack._activeBuffs[0].attributes.abnormalFlags",
        ),
    ] {
        let id = format!("skchr_shotst_{}", skill + 1);
        let (_root, prefabs) = prefab_with(&id, class, &path, value);
        if class != selector {
            let input = skilled(&[(METEOR, skill)]);
            let error = Run::load(&MIRROR, ID, &prefabs, &input).err();
            assert_eq!(error.map(|e| e.to_string()), None, "{path}");
        } else {
            let input = skilled(&[(METEOR, skill)]);
            let error = Run::load(&MIRROR, ID, &prefabs, &input).err().unwrap();
            assert!(error.to_string().contains(field), "{error}");
        }
    }
    let id = "skchr_shotst_2";
    let (_root, data) = row_of(id, |l| l["skillType"] = json!(2));
    Run::load(&data, ID, &PREFABS, &skilled(&[(METEOR, 1)])).unwrap();
}

/// These on their tiles in main_00-01, with their skills at level 1 in phase 1.
fn skilled(members: &[(&str, i32)]) -> Input {
    let tile = |id| if id == METEOR { (4, 3) } else { (2, 2) };
    let deploy = members.iter().zip(1..);
    let deploy: Vec<_> = deploy
        .map(|(&(id, _), frame)| (id, frame, tile(id), 1))
        .collect();
    let mut input = input(&deploy);
    for (m, &(_, skill)) in input.squad.iter_mut().zip(members) {
        (m.phase, m.skill, m.skill_level) = (1, skill, i32::from(skill >= 0));
    }
    input
}

#[test]
fn a_push_that_no_battle_executes_is_refused_by_its_field() {
    let (root, _) = row_of(S2, |_| {});
    let input = skilled(&[(CROISSANT, 1)]);
    let load = || {
        let run = Run::load(&root.data(), ID, &PREFABS, &input);
        run.err().map(|e| e.to_string())
    };
    assert_eq!(load(), None);
    let events = "/knockback[relative]/eventToActions";
    let start = format!("{events}/ON_BUFF_START");
    let node = |field: &str| {
        let path = format!("template knockback[relative].eventToActions.ON_BUFF_START[0].{field}");
        (TEMPLATES, format!("{start}/0/{field}"), path)
    };
    // TriggerAbility looks on the recipient at execution (33027EC), not on the giver at load.
    let hers = &HERS["kazema_standin[switch]"]["eventToActions"]["ON_BUFF_FINISH"][0];
    let list = "template knockback[relative].eventToActions";
    let event = |name: &str| (TEMPLATES, events.to_owned(), format!("{list}.{name}"));
    let constant = |pointer: &str, field: &str| (CONSTANTS, pointer.to_owned(), field.to_owned());
    for ((file, pointer, field), value) in [
        (
            (
                TEMPLATES,
                "/knockback[relative]".into(),
                "template knockback[relative]".into(),
            ),
            json!(null),
        ),
        (event("ON_STAGE_END"), json!({ "ON_STAGE_END": [] })),
        (node("$type"), json!("Other")),
        (node("_source"), json!("NOBODY")),
        (node("_target"), json!("NOBODY")),
        (constant("/pushForces", "pushForces"), json!([])),
        (
            constant("/pushForceZeroIndex", "pushForceZeroIndex"),
            json!("3"),
        ),
    ] {
        let path = root.0.join(file);
        let original = read(path.to_str().unwrap());
        let mut table = original.clone();
        *table.pointer_mut(&pointer).unwrap() = value;
        std::fs::write(&path, table.to_string()).unwrap();
        let error = load().unwrap_or_else(|| panic!("{field} is accepted"));
        assert!(error.contains(&format!("{field}: ")), "{field}\n{error}");
        std::fs::write(&path, original.to_string()).unwrap();
    }
    let path = root.0.join(TEMPLATES);
    let mut table = read(path.to_str().unwrap());
    *table.pointer_mut(&format!("{start}/0")).unwrap() = hers.clone();
    std::fs::write(&path, table.to_string()).unwrap();
    assert_eq!(load(), None);

    let (_root, data) = row_of(S2, |level| {
        let board = level["blackboard"].as_array_mut().unwrap();
        board.push(json!({ "key": "buff_remaining_time", "value": 1 }));
    });
    // Without a lifetime it is over at its start, whatever it has left (273E858-8A4).
    let unit = data.assemble(&PREFABS, UnitRef::Member(&member(CROISSANT, 1, 1, 1)));
    assert!(unit.unwrap().skill.is_some());
}

/// The hit of any attack gives a buff of any template and lifetime: a push that lasts stays on its target,
/// and so does one of a group of its own. Loading refused both fields and the template.
#[test]
fn a_push_can_last_and_need_no_group() {
    let (_root, data) = data(2, 0);
    let mut r = record("skill", S2);
    let ability = component(&mut r, MELEE);
    let push = nested(ability, "_activeBuffs.0.templateKey").clone();
    for (path, value) in [
        ("0.lifeTimeType", json!(2)),
        ("1.disableOverride", json!(1)),
        ("1.templateKey", push),
    ] {
        *nested(ability, &format!("_activeBuffs.{path}")) = value;
    }
    let (_export, prefabs) = edited(&[SLIME, SABER], "skill", S2, &r);
    let mut b = battle_with((&data, &prefabs), &[(142, 2)]);
    replay::advance_to(&mut b, 142 + EVENT + 76);
    let mut story = story(&b);
    story.retain(|(_, word)| word.contains(" on ") || word.contains(" off "));
    let expected = [
        (142 + EVENT, format!("moeshd_s_2 on {FIRST}")),
        (142 + EVENT, format!("stun on {FIRST}")),
        (142 + EVENT + 76, format!("stun off {FIRST}")),
    ];
    assert_eq!(story, expected);
}

/// A push is over at its start and never comes into a group (274D45C), so that a stun with its key acts as
/// one with its own.
#[test]
fn a_stun_with_the_key_of_the_push_before_it_acts() {
    let (_root, data) = data(2, 0);
    let told = |prefabs: &PrefabData| {
        let mut b = battle_with((&data, prefabs), &[(152, 2)]);
        replay::advance_to(&mut b, 152 + EVENT + 76);
        story(&b)
    };
    let own = told(&PREFABS);
    let path = "_activeBuffs.1.buffKey";
    let (_export, prefabs) = prefab_with(S2, MELEE, path, json!("moeshd_s_2"));
    let shared = told(&prefabs);
    let stuns =
        |story: &[(u32, String)]| story.iter().filter(|s| s.1.starts_with("stun on ")).count();
    assert!(stuns(&own) >= 2);
    let own = own.into_iter();
    let own = own.map(|(frame, s)| {
        let s = s.replace("stun on", "moeshd_s_2 on");
        (frame, s.replace("stun off", "moeshd_s_2 off"))
    });
    assert_eq!(shared, own.collect::<Vec<_>>());
}

#[test]
fn the_buffs_of_a_cast_a_hit_and_a_common_ability_need_their_template() {
    let (root, _) = row_of("skchr_shotst_1", |_| {});
    for (character, skill, source) in [
        // Without a mode.
        (BUBBLE, 0, "skcom_def_up[2] level 1"),
        (METEOR, 0, "skchr_shotst_1 level 1"),
        (POPUKAR, -1, "_commonAbilities"),
    ] {
        let mut input = skilled(&[(character, skill)]);
        input.squad[0].phase = 0;
        let load = |data: &GameData| Run::load(data, ID, &PREFABS, &input).err();
        let error = load(&root.data());
        assert!(error.is_none(), "{}", error.unwrap());
        let file = root.0.join(TEMPLATES);
        let original = read(file.to_str().unwrap());
        let error = without_empty(&root, |data| load(data).map(|e| e.to_string()));
        std::fs::write(&file, original.to_string()).unwrap();
        let expected =
            format!("{character}.{source} template empty: require a template of this name");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

#[test]
fn an_attack_with_a_selector_of_its_own_and_a_common_ability_are_refused_by_their_fields() {
    let blocked = "Torappu.Battle.BlockedOrAdvancedSelector";
    let common = |path: &str| format!("_buffs.0.{path}");
    let r = record("character", POPUKAR);
    let commons = nested(component(&mut r.clone(), CHARACTER), "_commonAbilities").clone();
    let change = json!([7, 0, "00000000", 0, 0]);
    for (class, path, value, field) in [
        (
            blocked,
            "_postFilter".to_owned(),
            json!(999),
            // Its attack has the same one.
            "_modes[0]._attack._selector._postFilter".to_owned(),
        ),
        // An ability is no selector.
        (
            MELEE,
            "_selector".into(),
            commons[0].clone(),
            "_modes[0]._attack._selector.PassiveBuffAbility".into(),
        ),
        (
            "",
            common("templateKey"),
            json!("other"),
            "_commonAbilities[0].PassiveBuffAbility._buffs[0].templateKey".into(),
        ),
        (
            "",
            common("attributes.attributeModifiers"),
            json!([change]),
            "_commonAbilities[0].PassiveBuffAbility._buffs[0].attributes.attributeModifiers".into(),
        ),
    ] {
        let mut r = r.clone();
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        // Without a class it is the common ability, by its ID.
        let found = objects.find(|o| {
            if class.is_empty() {
                o[0] == commons[0][1]
            } else {
                o[1] == class
            }
        });
        *nested(found.unwrap(), &path) = value;
        let (_root, prefabs) = edited(&[SLIME, SABER], "character", POPUKAR, &r);
        if path == common("attributes.attributeModifiers") {
            popukar(&prefabs).unwrap();
            continue;
        }
        let error = popukar(&prefabs).unwrap_err();
        let expected = if path == common("templateKey") {
            format!("{POPUKAR}._commonAbilities template other: require a template of this name")
        } else if let Some(place) = field.strip_suffix(".PassiveBuffAbility") {
            format!("{POPUKAR}.{place}: no part is registered for PassiveBuffAbility")
        } else if field.ends_with("_postFilter") {
            format!("{POPUKAR}.{field}: not registered")
        } else {
            format!("{POPUKAR}.{field}: require")
        };
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
    popukar(&PREFABS).unwrap();
}

/// The presence of a second track does not force Die to use it.
#[test]
fn a_back_mount_does_not_forbid_the_front_death_clip() {
    let skin = "char_281_popka_defaultskin";
    let mut bake = record("bake", skin);
    let points = bake["mountPoints"].as_array_mut().unwrap();
    let mut die = points
        .iter()
        .find(|m| m[1] == "Die" && m[2] == 1)
        .unwrap()
        .clone();
    // The one point of its back.
    die[5] = points.iter().find(|m| m[0] == "Back" && m[2] == 1).unwrap()[5].clone();
    die[0] = json!("Back");
    points.push(die);
    let (_root, prefabs) = edited(&[SLIME, SABER], "bake", skin, &bake);
    popukar(&prefabs).unwrap();
}

fn popukar(prefabs: &PrefabData) -> Result<(), String> {
    let mut input = input(&[(POPUKAR, 1, (2, 2), 1)]);
    input.squad[0].phase = 1;
    let run = Run::load(&MIRROR, ID, prefabs, &input);
    run.map(|_| ()).map_err(|e| e.to_string())
}
