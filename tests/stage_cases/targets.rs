//! Croissant's S2, an attack that an operation casts on everyone around her. Its push is not executed
//! and refuses it, so here her prefab and her row come without one.
use crate::common::{CHARS, ID, MIRROR, PREFABS, Root, SABER, SKILLS, SLIME, replay};
use crate::skills::{component, member, nested, prefab_with, refused, row_of};
use crate::slots::{MELEE, input, stage};
use crate::stun::{Stun, find};
use crate::unit_modes::{edited, read, record};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{GameData, Operation, PrefabData, Run};
use arknights_sim::trace::{Event, Record};
use serde_json::json;
use std::sync::{Arc, LazyLock};

const CROISSANT: &str = "char_201_moeshd";
const S2: &str = "skchr_moeshd_2";
const METEOR: &str = "char_126_shotst";
const POPUKAR: &str = "char_281_popka";
const CHARACTER: &str = "Torappu.Battle.Character";
/// UID of Croissant and of the two slimes.
const CASTER: u32 = 1;
const FIRST: u32 = 2;
const SECOND: u32 = 3;
/// The event of its clip comes 23 frames after the cast, and the clip lasts 35 (92-p56a battle 0,
/// seq 121295-128121).
const EVENT: u32 = 23;
const LENGTH: u32 = 35;

static UNPUSHED: LazyLock<(Root, PrefabData)> = LazyLock::new(|| {
    let mut r = record("skill", S2);
    let buffs = nested(component(&mut r, MELEE), "_activeBuffs");
    let push = buffs.as_array_mut().unwrap().remove(0);
    assert!(push.to_string().contains("knockback[relative]"));
    edited(&[SLIME], "skill", S2, &r)
});

/// S2 at level 1 from the start, with its SP, against two slimes on route 0 of main_04-02: two tiles
/// a second from (1,0) right to (1,3), then up to (3,3), a second apart from `delay` seconds on.
fn data(delay: i32) -> (Root, GameData) {
    let (root, _) = stage(SLIME, |level, enemy| {
        let action = &mut level["waves"][0]["fragments"][0]["actions"][0];
        (action["count"], action["preDelay"]) = (json!(2), json!(delay));
        enemy["attributes"]["moveSpeed"]["m_value"] = json!(2.);
    });
    let mut row = read(&format!("data/{SKILLS}"))[S2].clone();
    let level = &mut row["levels"][0];
    level["spData"]["initSp"] = level["spData"]["spCost"].clone();
    let board = level["blackboard"].as_array_mut().unwrap();
    board.retain(|entry| entry["key"] != "force");
    let mut characters = read(&format!("data/{CHARS}"));
    let skills = &mut characters[CROISSANT]["skills"];
    skills[1]["unlockCond"] = skills[0]["unlockCond"].clone();
    for (file, value) in [(SKILLS, json!({ S2: row })), (CHARS, characters)] {
        std::fs::write(root.0.join(file), value.to_string()).unwrap();
    }
    let data = GameData::open(&root.0).unwrap();
    (root, data)
}

/// Croissant on (1,4), beside the turn of the route, with `ops`, each a frame and a code. Her range is
/// a cross.
fn battle(data: &GameData, ops: &[(u32, u8)]) -> BattleController {
    let mut input = input(&[(CROISSANT, 1, (1, 4), 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (1, 1);
    let deploy = input.operations[0];
    let op = |&(frame, op): &(u32, u8)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..deploy
    };
    input.operations.extend(ops.iter().map(op));
    let run = Run::load(data, ID, &UNPUSHED.1, &input).unwrap();
    replay::recorded(Arc::new(run), 0)
}

/// What Croissant does and what happens to the enemies, each behind its frame.
fn story(b: &BattleController) -> Vec<(u32, String)> {
    let word = |r: &Record| {
        Some(match &r.event {
            Event::Skill { sp, .. } => format!("pay {}", sp >> 32),
            Event::Cast {
                uid: CASTER,
                target,
                ..
            } => format!("cast {target}"),
            Event::Effect {
                uid: CASTER,
                target,
            } => format!("effect {target}"),
            Event::BuffOn { uid, key, .. } => format!("{key} on {uid}"),
            Event::BuffOff { uid, .. } => format!("off {uid}"),
            Event::Damage { uid, .. } => format!("hit {uid}"),
            Event::CastEnd {
                uid: CASTER,
                reason,
                ..
            } => format!("end {reason}"),
            Event::EnemyState { uid, to: 4, .. } => format!("stun {uid}"),
            _ => return None,
        })
    };
    let records = b.trace().unwrap().iter();
    records.filter_map(|r| Some((r.frame, word(r)?))).collect()
}

/// Row 24: a cast at F142 finds the first slime at its event, and one at F165 the second alone, though
/// the first was the one there when it began. In between both are there.
#[test]
fn a_strike_hits_whoever_is_around_at_its_event() {
    let (_root, data) = data(2);
    for (cast, targets) in [
        (142, &[FIRST][..]),
        (152, &[FIRST, SECOND]),
        (165, &[SECOND]),
    ] {
        let mut b = battle(&data, &[(cast, 2)]);
        // The stun lasts 2.5 s, of which the first tick is in the next frame.
        replay::advance_to(&mut b, cast + EVENT + 76);
        let mut expected = vec![(cast, "pay 22".to_owned())];
        for uid in targets {
            // The stun comes before the damage, one target after the other.
            let hit = [
                format!("effect {uid}"),
                format!("stun on {uid}"),
                format!("hit {uid}"),
            ];
            expected.extend(hit.map(|word| (cast + EVENT, word)));
        }
        let each = |word: &'static str| targets.iter().map(move |uid| format!("{word} {uid}"));
        expected.extend(each("stun").map(|word| (cast + EVENT + 1, word)));
        // It ends with its clip, long before its cooldown.
        expected.push((cast + LENGTH, "end 0".to_owned()));
        expected.extend(each("off").map(|word| (cast + EVENT + 76, word)));
        assert_eq!(story(&b), expected);
    }
}

/// Row 25.
#[test]
fn a_strike_needs_no_target() {
    let (_root, data) = data(1000);
    let mut b = battle(&data, &[(60, 2)]);
    replay::advance_to(&mut b, 120);
    let expected = [(60, "pay 22".to_owned()), (60 + LENGTH, "end 0".to_owned())];
    assert_eq!(story(&b), expected);
}

/// Row 26: a stun and a withdrawal, each in the frame before the event of a cast that would hit.
#[test]
fn a_strike_that_is_interrupted_hits_no_one() {
    let (_root, data) = data(2);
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
        let expected = [(142, "pay 22".to_owned()), (last, "end 1".to_owned())];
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
            "_maxNum".into(),
            json!(0),
            "RangedAttack._selector._maxNum",
        ),
        (
            1,
            selector,
            "_maxNum".into(),
            json!(129),
            "RangedAttack._selector._maxNum",
        ),
        (
            1,
            selector,
            "_postFilter".into(),
            json!(3),
            "RangedAttack._selector._postFilter",
        ),
        (
            0,
            ranged,
            "_selectTargetTiming".into(),
            json!(1),
            "RangedAttack._selectTargetTiming",
        ),
        (
            0,
            ranged,
            own("lifeTimeType"),
            json!(0),
            "RangedAttack._activeBuffs[0].lifeTimeType",
        ),
        (
            0,
            ranged,
            own("disableOverride"),
            json!(1),
            "RangedAttack._activeBuffs[0].disableOverride",
        ),
        (
            0,
            ranged,
            own("templateKey"),
            json!("switch_mode"),
            "RangedAttack._activeBuffs[0].templateKey",
        ),
        // The attack speed.
        (
            0,
            ranged,
            own("attributes.attributeModifiers.0.attributeType"),
            json!(7),
            "RangedAttack._activeBuffs[0].attributes.attributeModifiers",
        ),
        // Only a stun is resisted as this one is.
        (
            0,
            ranged,
            own("attributes.abnormalFlags"),
            json!([6]),
            "RangedAttack._activeBuffs[0].abnormalFlags",
        ),
    ] {
        let id = format!("skchr_shotst_{}", skill + 1);
        let (_root, prefabs) = prefab_with(&id, class, &path, value);
        let field = format!("{id} level 1 prefab {id} {field}");
        refused(&MIRROR, &prefabs, &member(METEOR, 1, skill, 1), &field);
    }
    let entry = json!([{"key": "times", "value": 2}]);
    for (pointer, value, field) in [
        ("/skillType", json!(2), "skillType Auto"),
        ("/duration", json!(0.), "duration"),
        ("/blackboard", entry, "blackboard[times]"),
    ] {
        let id = "skchr_shotst_2";
        let (_root, data) = row_of(id, |l| *l.pointer_mut(pointer).unwrap() = value.clone());
        refused(
            &data,
            &PREFABS,
            &member(METEOR, 1, 1, 1),
            &format!("{id} level 1 {field}"),
        );
    }
}

#[test]
fn an_attack_with_a_selector_of_its_own_and_a_common_ability_are_refused_by_their_fields() {
    let blocked = "Torappu.Battle.BlockedOrAdvancedSelector";
    let common = |path: &str| format!("_buffs.0.{path}");
    let r = record("character", POPUKAR);
    let commons = nested(component(&mut r.clone(), CHARACTER), "_commonAbilities").clone();
    let change = json!([7, 0, "00000000", 0, 0]);
    let attack = "_modes[0]._attackTrigger";
    for (class, path, value, field) in [
        (
            blocked,
            "_limitTargetNum".to_owned(),
            json!(1),
            format!("{attack}._limitTargetNum"),
        ),
        (
            blocked,
            "_allowZeroBlockCntLimit".into(),
            json!(1),
            format!("{attack}._allowZeroBlockCntLimit"),
        ),
        (
            blocked,
            "_postFilter".into(),
            json!(9),
            format!("{attack}._postFilter"),
        ),
        // Another selector than that of the trigger would find others as the cast starts.
        (
            MELEE,
            "_selector".into(),
            commons[0].clone(),
            format!("{attack}.selector"),
        ),
        (
            "",
            common("templateKey"),
            json!("other"),
            "_commonAbilities[0].templateKey".into(),
        ),
        (
            "",
            common("attributes.attributeModifiers"),
            json!([change]),
            "_commonAbilities[0].attributes.attributeModifiers".into(),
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
        let error = popukar(&prefabs).unwrap_err();
        let expected = format!("{POPUKAR}.{field}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
    popukar(&PREFABS).unwrap();
}

/// STUN and DEAD turn her to the front, so her back must not have what they play.
#[test]
fn a_die_clip_on_the_back_of_an_operator_is_refused() {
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
    let error = popukar(&prefabs).unwrap_err();
    let rule = "Die: require a clip that only the front of an operator has";
    assert!(error.contains(rule), "{error}");
}

fn popukar(prefabs: &PrefabData) -> Result<(), String> {
    let mut input = input(&[(POPUKAR, 1, (2, 2), 1)]);
    input.squad[0].phase = 1;
    let run = Run::load(&MIRROR, ID, prefabs, &input);
    run.map(|_| ()).map_err(|e| e.to_string())
}
