//! Croissant's S2, an attack that an operation casts on everyone around her, whom it pushes away and
//! stuns.
use crate::common::{
    CHARS, CONSTANTS, ID, MIRROR, PREFABS, Root, SABER, SKILLS, SLIME, TEMPLATES, replay,
};
use crate::sequences::HERS;
use crate::skills::{component, member, nested, prefab_with, refused, row_of};
use crate::slots::{MELEE, input, stage};
use crate::stun::{Stun, find};
use crate::talents::acting_empty;
use crate::unit_modes::{edited, read, record};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{GameData, Input, Operation, PrefabData, Run};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};
use std::sync::Arc;

const CROISSANT: &str = "char_201_moeshd";
const S2: &str = "skchr_moeshd_2";
const BUBBLE: &str = "char_381_bubble";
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
    let mut row = read(&format!("data/{SKILLS}"))[S2].clone();
    let level = &mut row["levels"][0];
    level["spData"]["initSp"] = level["spData"]["spCost"].clone();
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
    let run = Run::load(data, ID, &PREFABS, &input).unwrap();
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
        let mut expected = vec![(cast, "pay 22".to_owned())];
        for uid in targets {
            // The stun comes before the damage, one target after the other.
            let hit = ["effect", "stun on", "hit"];
            expected.extend(hit.map(|word| (cast + EVENT, format!("{word} {uid}"))));
            // It shows when the push is over.
            let slides =
                |r: &&Record| matches!(r.event, Event::Tick { uid: u, state: 9, .. } if u == *uid);
            let slid = b.trace().unwrap().iter().filter(slides).count() as u32;
            assert_eq!(slid > 0, mass == 0, "F{cast} {uid}");
            expected.push((cast + EVENT + 1 + slid, format!("stun {uid}")));
        }
        let each = |word: &'static str| targets.iter().map(move |uid| format!("{word} {uid}"));
        // It ends with its clip, long before its cooldown.
        expected.push((cast + LENGTH, "end 0".to_owned()));
        expected.extend(each("off").map(|word| (cast + EVENT + 76, word)));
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
    let expected = [(60, "pay 22".to_owned()), (60 + LENGTH, "end 0".to_owned())];
    assert_eq!(story(&b), expected);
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
        // The number of targets, of which the board has no entry beside this one.
        (
            1,
            ranged,
            own("durationKey"),
            json!("max_target"),
            "RangedAttack._activeBuffs[0].durationKey",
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
            "RangedAttack._activeBuffs[0].attributes.abnormalFlags",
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
        let run = Run::load(&GameData::open(&root.0).unwrap(), ID, &PREFABS, &input);
        run.err().map(|e| e.to_string())
    };
    assert_eq!(load(), None);
    let events = "/knockback[relative]/eventToActions";
    let start = format!("{events}/ON_BUFF_START");
    let node = |field: &str| {
        let path = format!("template knockback[relative].eventToActions.ON_BUFF_START[0].{field}");
        (TEMPLATES, format!("{start}/0/{field}"), path)
    };
    // What means the operator that has the buff, as the buffs of Kazemaru do, and the mode of its owner.
    let hers = |template: &str, event: &str| &HERS[template]["eventToActions"][event][0];
    let lethal = hers("kazema_tr", "ON_BEFORE_TRY_SET_HP_ZERO");
    let other = |other: &Value| {
        let (file, _, path) = node("$type");
        ((file, format!("{start}/0"), path), other.clone())
    };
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
        (event("ON_BUFF_START"), json!({ "ON_BUFF_START": null })),
        (event("ON_BUFF_FINISH"), json!({ "ON_BUFF_FINISH": [] })),
        (event("ON_TAKE_DAMAGE"), json!({ "ON_TAKE_DAMAGE": [] })),
        (node("$type"), json!("Other")),
        (node("_source"), json!("TARGET")),
        (node("_target"), json!("SOURCE")),
        (node("_useSourceDirection"), json!(true)),
        (constant("/pushForces/4", "pushForces"), json!(451.)),
        (
            constant("/pushForceZeroIndex", "pushForceZeroIndex"),
            json!(2),
        ),
        other(lethal),
        other(&lethal["_succeedNodes"][0]),
        other(&lethal["_failNodes"][2]),
        other(hers("kazema_standin[switch]", "ON_BUFF_START")),
        other(hers("kazema_standin[damage]", "ON_BUFF_FINISH")),
    ] {
        let path = root.0.join(file);
        let original = read(path.to_str().unwrap());
        let mut table = original.clone();
        *table.pointer_mut(&pointer).unwrap() = value;
        std::fs::write(&path, table.to_string()).unwrap();
        let error = load().expect("accepted");
        assert!(error.contains(&format!("{field}: ")), "{field}\n{error}");
        std::fs::write(&path, original.to_string()).unwrap();
    }

    let own = |path: &str| format!("_activeBuffs.0.{path}");
    let change = json!([[1, 0, "00000000", 0, 0]]);
    let ranged = "Torappu.Battle.Abilities.RangedAttack";
    for (skill, class, path, value) in [
        (S2, MELEE, "lifeTimeType", json!(1)),
        (S2, MELEE, "stripBlackboardParamsWithBuffKey", json!(1)),
        (S2, MELEE, "attributes.attributeModifiers", change),
        // An arrow would push from where its source is by then.
        (
            "skchr_shotst_1",
            ranged,
            "templateKey",
            json!("knockback[relative]"),
        ),
    ] {
        let (_root, prefabs) = prefab_with(skill, class, &own(path), value);
        let (character, slot) = if skill == S2 {
            (CROISSANT, 1)
        } else {
            (METEOR, 0)
        };
        let class = class.rsplit('.').next().unwrap();
        let field = format!("{skill} level 1 prefab {skill} {class}._activeBuffs[0].{path}");
        refused(&MIRROR, &prefabs, &member(character, 1, slot, 1), &field);
    }
    for (key, value) in [("force", 1.5), ("buff_remaining_time", 1.)] {
        let (_root, data) = row_of(S2, |level| {
            let board = level["blackboard"].as_array_mut().unwrap();
            board.retain(|entry| entry["key"] != key);
            board.push(json!({ "key": key, "value": value }));
        });
        let field = format!("{S2} level 1 blackboard[{key}]");
        refused(&data, &PREFABS, &member(CROISSANT, 1, 1, 1), &field);
    }
}

/// The end of a push updates the group with its key (2741AD8), so that no buff that lasts may have it.
#[test]
fn a_buff_of_a_hit_may_not_have_the_key_of_a_push() {
    let load = |index: usize, key: &str| {
        let path = format!("_activeBuffs.{index}.buffKey");
        let (_root, prefabs) = prefab_with(S2, MELEE, &path, json!(key));
        let run = Run::load(&MIRROR, ID, &prefabs, &skilled(&[(CROISSANT, 1)]));
        run.err().map(|e| e.to_string())
    };
    assert_eq!(load(1, "moeshd_s_3"), None);
    for (index, key) in [(1, "moeshd_s_2"), (0, "stun")] {
        let source = format!("{CROISSANT}.{S2} level 1");
        let expected = format!("buff {key}: require another key than a push");
        let error = load(index, key).unwrap();
        assert!(
            error.contains(&source) && error.contains(&expected),
            "{error}"
        );
    }
}

/// B3 of review 1, for the buffs that a hit and a common ability put on.
#[test]
fn the_buffs_of_a_cast_a_hit_and_a_common_ability_need_a_template_without_actions() {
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
        let error = load(&GameData::open(&root.0).unwrap());
        assert!(error.is_none(), "{}", error.unwrap());
        let file = root.0.join(TEMPLATES);
        let original = read(file.to_str().unwrap());
        let errors = acting_empty(&root, |data| load(data).map(|e| e.to_string()));
        std::fs::write(&file, original.to_string()).unwrap();
        for (error, field) in errors.iter().zip([
            ".eventToActions.ON_TAKE_DAMAGE: nothing brings",
            ": require a template of this name",
        ]) {
            let expected = format!("{character}.{source} template empty{field}");
            assert!(error.contains(&expected), "{expected}\n{error}");
        }
    }
}

/// Both are on the operator itself.
#[test]
fn a_common_ability_may_not_have_the_key_of_the_skill() {
    let mut r = record("character", POPUKAR);
    let commons = nested(component(&mut r, CHARACTER), "_commonAbilities").clone();
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let common = objects.find(|o| o[0] == commons[0][1]).unwrap();
    *nested(common, "_buffs.0.buffKey") = json!("multi_atk");
    let (_root, prefabs) = edited(&[SLIME, SABER], "character", POPUKAR, &r);
    let load = |skill| {
        let run = Run::load(&MIRROR, ID, &prefabs, &skilled(&[(POPUKAR, skill)]));
        run.err().map(|e| e.to_string())
    };
    assert_eq!(load(-1), None);
    let error = load(0).unwrap();
    let expected = "buff multi_atk: require another key than the skill of the operator";
    assert!(error.contains(expected), "{expected}\n{error}");
}

/// The debuff of Meteor has the card of its source in its native key, and so meets no other one with
/// the same `buffKey` in a group. With this key the stun of Croissant would wait for it here.
#[test]
fn a_buff_that_native_keeps_apart_by_its_source_shares_its_key_with_no_other() {
    let meteor = "shotst_s_1";
    let load = |key: &str, independent: i32, members: &[(&str, i32)]| {
        let mut r = record("skill", S2);
        for (field, value) in [
            ("buffKey", json!(key)),
            ("independentCharacterSource", json!(independent)),
        ] {
            let path = format!("_activeBuffs.1.{field}");
            *nested(component(&mut r, MELEE), &path) = value;
        }
        let (_root, prefabs) = edited(&[SLIME, SABER], "skill", S2, &r);
        let run = Run::load(&MIRROR, ID, &prefabs, &skilled(members));
        run.err().map(|e| e.to_string())
    };
    let both = [(METEOR, 0), (CROISSANT, 1)];
    assert_eq!(load("stun", 0, &both), None);
    assert_eq!(load(meteor, 1, &both[1..]), None);
    // Her own skills meet no one.
    assert_eq!(load(meteor, 0, &[(METEOR, 1), (CROISSANT, 1)]), None);
    let names = [
        format!("{METEOR}.skchr_shotst_1"),
        format!("{CROISSANT}.{S2}"),
    ];
    for (independent, [first, second]) in [(0, [0, 1]), (0, [1, 0]), (1, [0, 1])] {
        let error = load(meteor, independent, &[both[first], both[second]]).unwrap();
        let expected = format!(
            "squad[2].{} level 1 beside squad[1].{} level 1 buff {meteor}: \
             require one value of independentCharacterSource",
            names[second], names[first]
        );
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

/// 94-p56c #2585192: the native key of the debuff of Meteor is `shotst_s_2^2147483654`. Another buff
/// with that `buffKey` would be in its group.
#[test]
fn a_key_with_the_form_of_one_that_names_its_source_is_refused() {
    let id = "skchr_shotst_2";
    let load = |key: &str, independent: i32| {
        let mut r = record("skill", id);
        let buffs = nested(
            component(&mut r, "Torappu.Battle.Abilities.RangedAttack"),
            "_activeBuffs",
        );
        let buffs = buffs.as_array_mut().unwrap();
        buffs.push(buffs[0].clone());
        let ability = component(&mut r, "Torappu.Battle.Abilities.RangedAttack");
        for (field, value) in [
            ("buffKey", json!(key)),
            ("independentCharacterSource", json!(independent)),
        ] {
            *nested(ability, &format!("_activeBuffs.1.{field}")) = value;
        }
        let (_root, prefabs) = edited(&[SLIME, SABER], "skill", id, &r);
        let run = Run::load(&MIRROR, ID, &prefabs, &skilled(&[(METEOR, 1)]));
        run.err().map(|e| e.to_string())
    };
    let taken = "shotst_s_2^2147483654";
    assert_eq!(load("shotst_s_2_2147483654", 0), None);
    // The card of its own source comes behind this one.
    assert_eq!(load(taken, 1), None);
    let error = load(taken, 0).unwrap();
    let expected = format!("{METEOR}.{id} level 1 buff {taken}: require no ^");
    assert!(error.contains(&expected), "{expected}\n{error}");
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
