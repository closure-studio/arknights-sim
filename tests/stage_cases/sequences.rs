//! AbilitySequenceGroup and what a buff template can cast, end and clear, on the record and the templates of
//! Kazemaru. 100-p57-k (`stage_replay`) has her whole way from one mode to the other and back.
use crate::common::{CHARS, ID, PREFABS, Root, SKILLS, TEMPLATES, replay};
use crate::modes::{add, object};
use crate::skills::nested;
use crate::slots::{NCBOW, arena, attack_time, input};
use crate::stun::{BLOCKER, OPERATOR};
use crate::unit_modes::{edited, field, read, record};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{GameData, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

const KAZEMARU: &str = "char_4016_kazema";
const STAND: i64 = -5388212664126502810;
const NORMAL: i64 = 5516736368295381094;
const BEGIN: i64 = 459317470513039462;
const DAMAGE: i64 = 1343181540248356966;
const AFTER: i64 = -5354781700799494042;
const TRAIT: i64 = -5073923946555078554;
/// That of her talent, which a buff of the group casts.
const HIT: i64 = 858504976277866598;

/// The templates of her buffs.
pub(super) static HERS: LazyLock<Value> = LazyLock::new(|| {
    let mut all = read(&format!("data/{TEMPLATES}"));
    let others = [
        "empty",
        "trigger_ability[onstart]",
        "HealViaMaxHpRatio",
        "switch_mode",
    ];
    let templates = all.as_object_mut().unwrap();
    templates.retain(|key, _| key.starts_with("kazema") || others.contains(&key.as_str()));
    all
});

/// The stage of [`arena`], where an archer comes whose arrows are lethal, with this change of her row and
/// of the templates.
fn tables(edit: impl FnOnce(&mut Value, &mut Value)) -> (Root, GameData) {
    let (root, _) = arena(NCBOW, |row| {
        row["attributes"]["atk"]["m_value"] = json!(3000);
        row["attributes"]["maxHp"]["m_value"] = json!(100_000);
        attack_time(0.5)(row);
    });
    let mut characters = read(root.0.join(CHARS).to_str().unwrap());
    let mut templates = HERS.clone();
    edit(&mut characters[KAZEMARU], &mut templates);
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
            Event::Cancel {
                uid: OPERATOR,
                reason,
                ..
            } => format!("cancel {reason}"),
            Event::CharFinish {
                uid: OPERATOR,
                reason,
                ..
            } => format!("finish {reason}"),
            Event::CharRecycle { uid: OPERATOR } => "recycle".into(),
            _ => continue,
        };
        if r.frame >= from {
            found.push((r.frame - from, row));
        }
    }
    found
}

/// 100-p57-death, seq 142211-142381 and 146139, a battle whose other operator has no prefab here: a lethal
/// hit in her second mode takes the other branch and ends her. Her buffs go in their order, and
/// `kazema_standin[switch]` casts the way back as it ends. It is accepted, and dropped with her in the same
/// frame: no effect, end, buff or mode comes of it until she is recycled 29 frames later.
#[test]
fn a_lethal_hit_in_her_second_mode_ends_kazemaru() {
    let (_tables, data) = tables(|_, _| {});
    let run = load(&data, &PREFABS).unwrap_or_else(|e| panic!("{e}"));
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 400);
    let at = |key: &str| {
        let rows = story(&b, 0);
        let row = rows.iter().find(|(_, row)| row == key);
        row.unwrap_or_else(|| panic!("no {key}")).0
    };
    // The first one changes the mode. An arrow hits in phase 3, so this takes a frame less than after the
    // blow in 100-p57-k (F1006 to F1069).
    assert_eq!(
        at("on kazema_standin[switch]"),
        at("on kazema_tr_undead") + 62
    );
    let expected = [
        (0, "finish 2"),
        // The attack of the mode.
        (0, "end 1"),
        (0, "2 -> 6"),
        (0, "6 -> -1"),
        (0, "off kazema_tr"),
        (0, "off kazema_stand[block_zero]"),
        (0, "off kazema_standin[switch]"),
        (0, "hp 0"),
        (29, "recycle"),
    ];
    let expected = expected.map(|(frame, row)| (frame, row.to_owned()));
    assert_eq!(story(&b, at("finish 2")), expected);
}

fn refusal(data: &GameData, record: &Value) -> String {
    let (_export, prefabs) = edited(&[NCBOW], "character", KAZEMARU, record);
    load(data, &prefabs).err().expect("accepted")
}

/// Every value of a common ability that no run executes, by its place below the group.
#[test]
fn a_common_ability_that_no_run_executes_is_refused_by_its_field() {
    let (_tables, data) = tables(|_, _| {});
    let refused = |id: i64, path: &str, value: Value, place: &str| {
        let mut r = record("character", KAZEMARU);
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
        ("_waitForCasting", json!(1)),
        ("_buffs.0.attributes.abnormalFlags", json!([5, 0])),
        ("_buffs.0.attributes.abnormalImmunes", json!([5])),
        ("_buffs.0.lifeTimeType", json!(1)),
    ] {
        let place = path.replace(".0.", "[0].").replace("attributes.", "");
        refused(BEGIN, path, value, &format!("{first}.{place}"));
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
    refused(AFTER, check, json!(1), &format!("{after}.{check}"));

    // Beside the group itself it would never hear of a cast (3069078).
    let mut r = record("character", KAZEMARU);
    let beside = object(&mut r, AFTER).clone();
    let owner = field(object(&mut r, STAND), "m_GameObject")[1].as_i64();
    add(&mut r, beside, 70, owner.unwrap());
    let error = refusal(&data, &r);
    let class = "Torappu.Battle.Abilities.BuffAfterAffecting";
    let place = format!("{KAZEMARU}._commonAbilities[0].{group}.{class}: require");
    assert!(error.contains(&place), "{error}");

    // A child of two groups, and one of a class that no group casts.
    let mut r = record("character", KAZEMARU);
    let other = *nested(object(&mut r, STAND), "_abilities.0.1") == json!(BEGIN);
    assert!(other);
    *nested(object(&mut r, NORMAL), "_abilities.0.1") = json!(BEGIN);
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
    let hits = "trigger_ability[onstart].eventToActions.ON_BUFF_START[0]";
    let named = [
        (STAND, "kazema[switch2stand]"),
        (NORMAL, "kazema[switch2normal]"),
    ];
    let (_tables, data) = tables(|_, _| {});
    for (aliases, refused) in [
        (vec![], None),
        // The names of their objects.
        (vec![(STAND, ""), (NORMAL, "")], None),
        (vec![(STAND, "another")], Some(averts)),
        // The first child has the name of its group.
        (vec![(BEGIN, named[0].1)], Some(averts)),
        // The board of a buff names the ability of her talent by its object, `1`.
        (vec![(HIT, "hit")], Some(hits)),
        (vec![(BEGIN, "1")], Some(hits)),
    ] {
        let mut r = record("character", KAZEMARU);
        for (id, alias) in named.into_iter().chain(aliases) {
            *nested(object(&mut r, id), "_metadata.namedAsAlias") = json!(alias);
        }
        let (_export, prefabs) = edited(&[NCBOW], "character", KAZEMARU, &r);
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
    let refused = |edit: &dyn Fn(&mut Value), place: &str| {
        let (_tables, data) = tables(|_, templates| edit(templates));
        let error = load(&data, &PREFABS).err().expect(place);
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
        (lethal, "0._failNodes.1._buff.overrideType", json!("STACK")),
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
        (end, "2._loadModeFromBlackboard", json!(false)),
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

    // A clear in a start that would end the buff itself, there and in a branch, a buff that the start of one
    // in a group brings, and a node in an event where it has no meaning.
    let place = format!("{}.eventToActions.{}", begin.0, begin.1);
    let clear = |templates: &mut Value| {
        let clear = &mut templates[begin.0]["eventToActions"][begin.1][0];
        clear["_retainedBuffsWhenClear"] = json!(["kazema_tr"]);
    };
    refused(&clear, &format!("{place}[0]._retainedBuffsWhenClear"));
    let branch = |templates: &mut Value| {
        clear(templates);
        let mut choice = templates[lethal.0]["eventToActions"][lethal.1][0].clone();
        let node = &mut templates[begin.0]["eventToActions"][begin.1][0];
        choice["_succeedNodes"] = json!([]);
        choice["_failNodes"] = json!([node.clone()]);
        *node = choice;
    };
    let field = "[0]._failNodes[0]._retainedBuffsWhenClear";
    refused(&branch, &format!("{place}{field}"));
    let brings = |templates: &mut Value| {
        let create = &templates[lethal.0]["eventToActions"][lethal.1][0]["_failNodes"][1];
        let create = create.clone();
        templates[begin.0]["eventToActions"][begin.1][3] = create;
    };
    refused(&brings, &format!("{place}[3].$type"));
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

/// AOEDamage reads its scale from the board, which is that of her talent, and refuses what it does not
/// execute, a text there too: one of the keys would replace its range (322ED98).
#[test]
fn an_area_loads_with_the_scale_of_its_board_only() {
    let loaded = |board: Value, edit: &dyn Fn(&mut Value)| {
        let (_tables, data) = tables(|row, templates| {
            row["talents"][0]["candidates"][0]["blackboard"] = board;
            edit(&mut templates["kazema_standin[damage]"]["eventToActions"]["ON_BUFF_FINISH"][0]);
        });
        load(&data, &PREFABS).err()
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

/// A skill that enters SKILL would have to be left, or to start again, by a node: no run does that.
#[test]
fn a_skill_that_enters_its_state_refuses_the_nodes_that_would_leave_it() {
    for (skill, place) in [
        ("skcom_def_up[2]", None),
        (
            "skchr_spot_1",
            Some("template kazema_switchbegin.eventToActions.ON_BUFF_START[1].$type"),
        ),
    ] {
        let (root, _) = tables(|row, _| {
            row["skills"][0]["skillId"] = json!(skill);
            row["skills"][0]["unlockCond"] = json!({ "phase": 0, "level": 1 });
        });
        let row = read(&format!("data/{SKILLS}"))[skill].take();
        std::fs::write(root.0.join(SKILLS), json!({ skill: row }).to_string()).unwrap();
        let data = GameData::open(&root.0).unwrap();
        let mut input = input(&[(KAZEMARU, 1, (1, 1), 1)]);
        (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
        let error = Run::load(&data, ID, &PREFABS, &input).err();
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
