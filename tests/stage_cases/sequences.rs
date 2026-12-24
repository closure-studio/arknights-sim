//! AbilitySequenceGroup and what a buff template can cast, end and clear: Kazemaru's own record and
//! templates, without the parts of them that another change brings.
use crate::common::{CHARS, ID, Root, SKILLS, SLIME, TEMPLATES, replay};
use crate::modes::{add, object};
use crate::skills::nested;
use crate::slots::{arena, attack_time, input};
use crate::stun::{BLOCKER, OPERATOR};
use crate::unit_modes::{edited, field, read, record};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{GameData, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const KAZEMARU: &str = "char_4016_kazema";
const STAND: i64 = -5388212664126502810;
const NORMAL: i64 = 5516736368295381094;
const BEGIN: [i64; 2] = [459317470513039462, 2350932163627747430];
const HEAL: [i64; 2] = [-2305547045859915674, -6083628428667942810];
const DAMAGE: i64 = 1343181540248356966;
const AFTER: [i64; 2] = [-5354781700799494042, -2848464139913820058];
const COMMONS: i64 = -241457371926198170;
const MODE: i64 = 5768728247439886438;
const UNIT: i64 = 4047513090873591910;
const TRAIT: i64 = -5073923946555078554;
const STAND_IN: i64 = 3037925435979761766;
const HIT: i64 = 858504976277866598;

/// Her record without what the group does not need: the flags SP_RECOVER_STOPPED, ALLY_TARGET_FREE and
/// FORCE_DISARMED, the immunities, the block count, the blackboards of her buffs, the time and the attack
/// of her stand-in, and the clips of mode 1. The ability of her talent is a common one here.
fn kazemaru() -> Value {
    let mut r = record("character", KAZEMARU);
    for id in BEGIN {
        let ability = object(&mut r, id);
        for (list, left) in [
            ("abnormalFlags", json!([5, 6, 7])),
            ("abnormalImmunes", json!([])),
            ("abnormalComboImmunes", json!([])),
        ] {
            *nested(ability, &format!("_buffs.0.attributes.{list}")) = left;
        }
        field(ability, "_buffs").as_array_mut().unwrap().truncate(1);
    }
    for id in HEAL.into_iter().chain([DAMAGE]) {
        *nested(object(&mut r, id), "_activeBuffs.0.blackboard") = json!([]);
    }
    for id in HEAL {
        *nested(object(&mut r, id), "_activeBuffs.0.templateKey") = json!("empty");
    }
    for id in AFTER {
        *nested(object(&mut r, id), "_buffs.0.blackboard") = json!([]);
    }
    let stand_in = object(&mut r, STAND_IN);
    *nested(stand_in, "_buffs.0.attributes.abnormalFlags") = json!([]);
    *nested(stand_in, "_buffs.0.attributes.attributeModifiers") = json!([]);
    *nested(stand_in, "_buffs.0.lifeTimeType") = json!(2);
    *field(object(&mut r, MODE), "_animatorHooker") = json!([0, 0]);
    let mut hit = object(&mut r, HIT).clone();
    *nested(&mut hit, "_metadata.namedAsAlias") = json!("hit");
    *nested(&mut hit, "_buffs.0.templateKey") = json!("empty");
    add(&mut r, hit, 90, COMMONS);
    let commons = field(object(&mut r, UNIT), "_commonAbilities");
    commons.as_array_mut().unwrap().push(json!([0, 90]));
    r
}

/// The stage of [`arena`], where a slime comes that hits for `atk`. Her row has no branch, which another
/// change brings, and the templates have the values that the blackboards of her buffs give them.
fn tables(atk: i32, edit: impl FnOnce(&mut Value, &mut Value)) -> (Root, GameData) {
    let (root, _) = arena(SLIME, |row| {
        row["attributes"]["atk"]["m_value"] = json!(atk);
        attack_time(1.)(row);
    });
    let table = |file: &str| read(root.0.join(file).to_str().unwrap());
    let mut characters = table(CHARS);
    let mut templates = read(&format!("data/{TEMPLATES}"));
    let row = &mut characters[KAZEMARU];
    (row["profession"], row["subProfessionId"]) = (json!("WARRIOR"), json!("fearless"));
    row["talents"] = json!([]);
    let given = &mut row["trait"]["candidates"][0];
    given["rangeId"] = Value::Null;
    given["blackboard"].as_array_mut().unwrap().truncate(3);
    let switch = &mut templates["kazema_switchend"]["eventToActions"]["ON_BUFF_START"][2];
    switch["_modeIndex"] = json!(1);
    let trigger = &mut templates["trigger_ability[onstart]"]["eventToActions"]["ON_BUFF_START"][0];
    trigger["_abilityName"] = json!("hit");
    let lethal = &mut templates["kazema_tr"]["eventToActions"]["ON_BEFORE_TRY_SET_HP_ZERO"][0];
    lethal["_failNodes"][1]["_buff"]["overrideType"] = json!("DEFAULT");
    edit(row, &mut templates);
    std::fs::write(root.0.join(CHARS), characters.to_string()).unwrap();
    std::fs::write(root.0.join(TEMPLATES), templates.to_string()).unwrap();
    let data = GameData::open(&root.0).unwrap();
    (root, data)
}

fn load(data: &GameData, prefabs: &PrefabData) -> Result<Run, String> {
    let (_, frame, tile, direction) = BLOCKER;
    let input = input(&[(KAZEMARU, frame, tile, direction)]);
    Run::load(data, ID, prefabs, &input).map_err(|e| e.to_string())
}

fn battle(data: &GameData, prefabs: &PrefabData) -> BattleController {
    let run = load(data, prefabs).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// What becomes of her from the frame `from` on, by the frames since then.
fn story(b: &BattleController, from: u32) -> Vec<(u32, String)> {
    let mut keys = BTreeMap::new();
    let mut found = Vec::new();
    for r in b.trace().unwrap() {
        let row = match &r.event {
            Event::BuffOn {
                uid: OPERATOR,
                buff,
                key,
                ..
            } => {
                keys.insert(*buff, key.clone());
                format!("on {key}")
            }
            Event::BuffOff {
                uid: OPERATOR,
                buff,
            } => format!("off {}", keys[buff]),
            Event::CastEnd {
                uid: OPERATOR,
                reason,
                ..
            } => format!("end {reason}"),
            Event::Effect {
                uid: OPERATOR,
                target: OPERATOR,
            } => "effect".into(),
            Event::CharState {
                uid: OPERATOR,
                from,
                to,
            } => format!("{from} -> {to}"),
            Event::Damage {
                uid: OPERATOR,
                after,
                ..
            } => format!("hp {}", after >> 32),
            _ => continue,
        };
        if r.frame >= from {
            found.push((r.frame - from, row));
        }
    }
    found
}

/// Her record on a lethal hit, as in 100-p57-k from F1006 on: her trait averts it and casts
/// `kazema[switch2stand]`. That goes on through its children, whose buffs come with the frames of the
/// capture, and changes the mode with the update after its end. A lethal hit in the other mode takes the
/// other branch and ends her (100-p57-death, seq 142211-142245): her stand-in casts the way back as it
/// ends, and nothing comes of that.
#[test]
fn a_lethal_hit_switches_kazemaru_to_her_stand_in_and_the_next_one_ends_her() {
    let (_tables, data) = tables(3000, |_, _| {});
    let (_export, prefabs) = edited(&[SLIME], "character", KAZEMARU, &kazemaru());
    let mut b = battle(&data, &prefabs);
    replay::advance_to(&mut b, 200);
    let rows = story(&b, 0);
    let from = rows.iter().find(|(_, row)| row == "on kazema_tr_undead");
    let from = from.expect("her trait averts the first hit").0;
    let expected = [
        (0, "on kazema_tr_undead"),
        (0, "hp 1"),
        // Her buff without its immunities lets the slime hit on, and her own attack go on.
        (1, "off kazema_tr_undead"),
        (1, "on kazema_switchbegin"),
        (2, "end 0"),
        (3, "effect"),
        (31, "hp 1"),
        (32, "end 0"),
        (32, "end 0"),
        (41, "effect"),
        // The ability that the event of the third child casts.
        (43, "end 0"),
        (62, "end 0"),
        (62, "end 0"),
        (62, "hp 1"),
        (63, "off kazema_switchbegin"),
        (63, "on kazema_standin[switch]"),
        (63, "2 -> -1"),
        (63, "-1 -> 2"),
        (63, "2 -> 1"),
        (93, "1 -> 6"),
        (93, "6 -> -1"),
        (93, "off kazema_tr"),
        (93, "off kazema_standin[switch]"),
        (93, "hp 0"),
    ];
    let expected = expected.map(|(frame, row)| (frame, row.to_owned()));
    assert_eq!(story(&b, from), expected);
}

fn refusal(data: &GameData, record: &Value) -> String {
    let (_export, prefabs) = edited(&[SLIME], "character", KAZEMARU, record);
    load(data, &prefabs).err().expect("accepted")
}

/// Every value of a common ability that no run executes, by its place below the group.
#[test]
fn a_common_ability_that_no_run_executes_is_refused_by_its_field() {
    let (_tables, data) = tables(3000, |_, _| {});
    let refused = |id: i64, path: &str, value: Value, place: &str| {
        let mut r = kazemaru();
        *nested(object(&mut r, id), path) = value;
        let error = refusal(&data, &r);
        let expected = format!("{KAZEMARU}._commonAbilities[0].{place}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    };
    let group = "AbilitySequenceGroup";
    for (path, value) in [
        ("_interruptAbilityOnDetach", json!(1)),
        ("_ignoreIfOwnerDead", json!(1)),
        ("_forceNextIfCastFail", json!(1)),
        ("_checkCanUseSubAbility", json!(1)),
        ("_useLongestAbilityCooldown", json!(1)),
        ("_alsoInterruptCurrentSubAbility", json!(1)),
        ("_alsoStopSubAbilityAffect", json!(0)),
        ("_alsoResetSubAbilityCooldown", json!(0)),
        ("_interruptIfTargetDead", json!(1)),
        ("_timeMode", json!(0)),
        ("_enableLoop", json!(1)),
        ("_abilities", json!([])),
        ("_metadata.blackboardPrefix", json!("prefix")),
    ] {
        refused(STAND, path, value, &format!("{group}.{path}"));
    }
    let first = format!("{group}._abilities[0].ActiveBuffAbility");
    for (path, value) in [
        ("m_Enabled", json!(0)),
        ("_waitForAttackEvent", json!(0)),
        ("_buffs.0.blackboard", json!([["mode", "3f800000", ""]])),
        ("_buffs.0.attributes.abnormalFlags", json!([5, 18])),
        ("_buffs.0.attributes.abnormalImmunes", json!([0])),
        ("_buffs.0.lifeTimeType", json!(1)),
    ] {
        let place = path.replace(".0.", "[0].").replace("attributes.", "");
        refused(BEGIN[0], path, value, &format!("{first}.{place}"));
    }
    let last = format!("{group}._abilities[2]");
    for (path, value, place) in [
        ("_timeMode", json!(0), "_timeMode"),
        ("_allowNoTarget", json!(1), "_allowNoTarget"),
        ("_selector", json!([0, 0]), "_selector"),
        ("_endAnimKey", json!("Idle"), "_endAnimKey"),
        ("_animKey", json!(""), "_animKey"),
        (
            "_actions.SerializedState",
            json!("[{}]"),
            "_actions.SerializedState",
        ),
        (
            "_activeBuffs.0.maxStackCnt",
            json!(2),
            "_activeBuffs[0].maxStackCnt",
        ),
    ] {
        let place = format!("{last}.AnimatedActionToOwnerAbility.{place}");
        refused(DAMAGE, path, value, &place);
    }
    let after = format!("{last}.BuffAfterAffecting");
    let check = "_onlyCheckOnStopAffect";
    refused(AFTER[0], check, json!(1), &format!("{after}.{check}"));

    // A child of two groups, and one of a class that no group casts.
    let mut r = kazemaru();
    let other = *nested(object(&mut r, STAND), "_abilities.0.1") == json!(BEGIN[0]);
    assert!(other);
    *nested(object(&mut r, NORMAL), "_abilities.0.1") = json!(BEGIN[0]);
    let error = refusal(&data, &r);
    let place =
        format!("_commonAbilities[1].{group}._abilities[0].ActiveBuffAbility.m_PathID: require");
    assert!(error.contains(&place), "{error}");
    refused(
        STAND,
        "_abilities.1.1",
        json!(TRAIT),
        &format!("{group}._abilities[1].m_PathID"),
    );
}

/// TriggerAbility finds one ability by its alias, or by the name of its object without one. A name that
/// none has, or two, is refused where it stands.
#[test]
fn a_node_needs_the_name_of_one_ability() {
    let averts = "kazema_tr.eventToActions.ON_BEFORE_TRY_SET_HP_ZERO[0]._failNodes[2]";
    let returns = "kazema_standin[switch].eventToActions.ON_BUFF_FINISH[0]";
    let (_tables, data) = tables(3000, |_, _| {});
    for (stand, normal, refused) in [
        ("kazema[switch2stand]", "kazema[switch2normal]", None),
        // The names of their objects.
        ("", "", None),
        (
            "kazema[switch2stand]",
            "kazema[switch2stand]",
            Some(returns),
        ),
        ("another", "kazema[switch2normal]", Some(averts)),
    ] {
        let mut r = kazemaru();
        for (id, alias) in [(STAND, stand), (NORMAL, normal)] {
            *nested(object(&mut r, id), "_metadata.namedAsAlias") = json!(alias);
        }
        let (_export, prefabs) = edited(&[SLIME], "character", KAZEMARU, &r);
        let error = load(&data, &prefabs).err();
        let Some(place) = refused else {
            assert_eq!(error, None);
            continue;
        };
        let expected = format!("{place}._abilityName: require the search name of one ability");
        let error = error.expect(place);
        assert!(error.contains(&expected), "{error}");
    }
}

/// The nodes that come with the group, each with the values that no run executes, by the template, the
/// event, the place in the list and the field.
#[test]
fn a_node_of_the_group_that_no_run_executes_is_refused_by_its_field() {
    let (_export, prefabs) = edited(&[SLIME], "character", KAZEMARU, &kazemaru());
    let refused = |edit: &dyn Fn(&mut Value), place: &str| {
        let (_tables, data) = tables(3000, |_, templates| edit(templates));
        let error = load(&data, &prefabs).err().expect(place);
        let expected = format!("template {place}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    };
    let (lethal, begin, end) = (
        ("kazema_tr", "ON_BEFORE_TRY_SET_HP_ZERO"),
        ("kazema_switchbegin", "ON_BUFF_START"),
        ("kazema_switchend", "ON_BUFF_START"),
    );
    let stand_in = "kazema_standin[switch]";
    for ((template, event), path, value) in [
        (
            lethal,
            "0._conditionNode.$type",
            json!("Nodes+Other, Assembly-CSharp"),
        ),
        (lethal, "0._conditionNode._targetType", json!("TARGET")),
        (lethal, "0._conditionNode._loadCurModeBbKey", json!("mode")),
        (lethal, "0._conditionNode._checkCurModeIndex", json!(-1)),
        (lethal, "0._succeedNodes", Value::Null),
        (lethal, "0._succeedNodes.0._updateOverrideMap", json!(false)),
        (
            lethal,
            "0._failNodes.0._dontConsumeWhenUndeadable",
            json!(false),
        ),
        (
            lethal,
            "0._failNodes.1._finishDerivedBuffIfParentFinish",
            json!(false),
        ),
        (lethal, "0._failNodes.1._buff.overrideType", json!("UNIQUE")),
        (lethal, "0._failNodes.1._buff.priority", json!("HIGH")),
        (
            lethal,
            "0._failNodes.1._buff.templateKey",
            json!("no_such_template"),
        ),
        (lethal, "0._failNodes.2._ownerType", json!("TARGET")),
        (lethal, "0._failNodes.2._castDirectly", json!(false)),
        (lethal, "0._failNodes.2._checkCanUseAblityFlag", json!(true)),
        (lethal, "0._failNodes.2._useFirstActiveAbility", json!(true)),
        (lethal, "0._failNodes.2._useCastResult", json!(true)),
        (begin, "0._targetType", json!("BUFF_OWNER")),
        (begin, "0._retainedBuffsWhenClear", json!([])),
        (begin, "0._alsoRemoveDurableBuff", json!(true)),
        (begin, "1._switchOutFromSkillState", json!(true)),
        (begin, "1._interruptSkillSelf", json!(true)),
        (begin, "1._resetAbilityCooldown", json!(true)),
        (begin, "1._resetAbilityCooldownIgnoreAffecting", json!(true)),
        (begin, "2._targetType", json!("BUFF_OWNER")),
        (begin, "3._forceFlag", json!(true)),
        (end, "2._targetType", json!("BUFF_OWNER")),
        (end, "2._modeIndex", json!(-1)),
        (
            (stand_in, "ON_BUFF_START"),
            "0._targetType",
            json!("TARGET"),
        ),
        ((stand_in, "ON_BUFF_FINISH"), "0._abilityName", json!("")),
    ] {
        let steps: Vec<_> = path.split('.').collect();
        let edit = |templates: &mut Value| {
            let mut at = &mut templates[template]["eventToActions"][event];
            for step in &steps {
                at = match step.parse::<usize>() {
                    Ok(index) => &mut at[index],
                    Err(_) => &mut at[*step],
                };
            }
            *at = value.clone();
        };
        let mut place = format!("{template}.eventToActions.{event}");
        for step in &steps {
            place += &match step.parse::<usize>() {
                Ok(index) => format!("[{index}]"),
                Err(_) => format!(".{step}"),
            };
        }
        if value == "no_such_template" {
            place += " no_such_template";
        }
        refused(&edit, &place);
    }

    // A clear in a start that would end the buff itself, and a node in an event where it has no meaning.
    let own = "0._retainedBuffsWhenClear";
    let place = format!("{}.eventToActions.{}", begin.0, begin.1);
    let edit = |templates: &mut Value| {
        let clear = &mut templates[begin.0]["eventToActions"][begin.1][0];
        clear[&own[2..]] = json!(["kazema_tr"]);
    };
    refused(&edit, &place);
    let moved = |templates: &mut Value| {
        let clear = templates[begin.0]["eventToActions"][begin.1][0].clone();
        templates[stand_in]["eventToActions"]["ON_BUFF_FINISH"][0] = clear;
    };
    refused(
        &moved,
        &format!("{stand_in}.eventToActions.ON_BUFF_FINISH[0].$type"),
    );

    // An event that no template knows, and a priority that none has.
    let event = |templates: &mut Value| {
        templates[lethal.0]["eventToActions"]["ON_NO_EVENT"] = json!([]);
    };
    refused(&event, &format!("{}.eventToActions.ON_NO_EVENT", lethal.0));
    let priority = |templates: &mut Value| {
        templates[begin.0]["onEventPriority"] = json!("HIGH");
    };
    refused(&priority, &format!("{}.onEventPriority", begin.0));

    // A template that creates itself in a branch.
    let itself = |templates: &mut Value| {
        let lethal = &mut templates[lethal.0]["eventToActions"][lethal.1][0];
        lethal["_failNodes"][1]["_buff"]["templateKey"] = json!("kazema_tr");
    };
    let place = format!(
        "{}.eventToActions.{}[0]._failNodes[1]._buff.templateKey",
        lethal.0, lethal.1
    );
    refused(&itself, &place);
}

/// AOEDamage reads its scale from the board, here that of her trait, and refuses what it does not
/// execute, a text there too: one of the keys would replace its range (322ED98).
#[test]
fn an_area_loads_with_the_scale_of_its_board_only() {
    let loaded = |board: Value, edit: &dyn Fn(&mut Value)| {
        let (_tables, data) = tables(3000, |row, templates| {
            row["trait"]["candidates"][0]["blackboard"] = board;
            edit(&mut templates["kazema_standin[damage]"]["eventToActions"]["ON_BUFF_FINISH"][0]);
        });
        let mut r = kazemaru();
        let buffs = field(object(&mut r, TRAIT), "_buffs");
        let mut hit = buffs[0].clone();
        buffs.as_array_mut().unwrap().push(hit.take());
        *nested(object(&mut r, TRAIT), "_buffs.1") = buffs_of(HIT);
        *nested(object(&mut r, TRAIT), "_buffs.1.lifeTimeType") = json!(2);
        let (_export, prefabs) = edited(&[SLIME], "character", KAZEMARU, &r);
        load(&data, &prefabs).err()
    };
    let scale = json!([{ "key": "damage_scale", "value": 1.5 }]);
    assert_eq!(loaded(scale.clone(), &|_| {}), None);
    let refused = |board: &Value, path: &str, value: Value, place: &str| {
        let edit = |node: &mut Value| {
            let steps = path.split('.').filter(|step| !step.is_empty());
            let at = steps.fold(node, |at, step| &mut at[step]);
            if !value.is_null() {
                *at = value.clone();
            }
        };
        let error = loaded(board.clone(), &edit).expect(place);
        let node = "template kazema_standin[damage].eventToActions.ON_BUFF_FINISH[0]";
        let expected = format!("{node}.{place}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    };
    for (path, value) in [
        ("_damageType", json!("PHYSICAL")),
        ("_useAbilitySourceSide", json!(false)),
        ("_sourceType", json!("BUFF_OWNER")),
        ("_targetOptions.targetMotion", json!("ALL")),
        ("_targetOptions.excludedBuffKeys", json!(["key"])),
        ("_excludeTarget", json!(true)),
        ("_rangeId", json!("no-range")),
        ("_useRadius", json!(true)),
        ("_isNoSourceDamage", json!(true)),
        ("_filterType", json!("RANDOM")),
    ] {
        refused(&scale, path, value, path);
    }
    let none = "blackboard[damage_scale]";
    refused(&json!([]), "", Value::Null, none);
    let text = json!([
        { "key": "damage_scale", "value": 1.5 },
        { "key": "range", "value": 0.0, "valueStr": "x-1" }
    ]);
    refused(&text, "", Value::Null, "blackboard[range]");
}

fn buffs_of(id: i64) -> Value {
    nested(object(&mut record("character", KAZEMARU), id), "_buffs.0").take()
}

/// A skill that enters SKILL would have to be left, or to start again, by a node: no run does that.
#[test]
fn a_skill_that_enters_its_state_refuses_the_nodes_that_would_leave_it() {
    let (_export, prefabs) = edited(&[SLIME], "character", KAZEMARU, &kazemaru());
    for (skill, place) in [
        ("skcom_def_up[2]", None),
        (
            "skchr_spot_1",
            Some("template kazema_switchbegin.eventToActions.ON_BUFF_START[1].$type"),
        ),
    ] {
        let (root, _) = tables(3000, |row, _| {
            row["skills"][0]["skillId"] = json!(skill);
            row["skills"][0]["unlockCond"] = json!({ "phase": 0, "level": 1 });
        });
        let row = read(&format!("data/{SKILLS}"))[skill].take();
        std::fs::write(root.0.join(SKILLS), json!({ skill: row }).to_string()).unwrap();
        let data = GameData::open(&root.0).unwrap();
        let mut input = input(&[(KAZEMARU, 1, (1, 1), 1)]);
        (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
        let error = Run::load(&data, ID, &prefabs, &input).err();
        let error = error.map(|e| e.to_string());
        match place {
            None => assert_eq!(error, None),
            Some(place) => {
                let expected = format!("{place}: require a skill that does not enter SKILL");
                let error = error.expect(place);
                assert!(error.contains(&expected), "{expected}\n{error}");
            }
        }
    }
}
