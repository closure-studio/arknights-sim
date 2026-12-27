//! The whole records of the skill that marks and of the trait that lets SP come while its operator
//! blocks, and the groups in them.
use super::*;
use crate::common::{CHARS, PREFABS};
use arknights_sim::stage::{GridPosition, Member};

const CHECKER: &str = "Torappu.Battle.Abilities.BlockedToggleChecker";
const MARKED: &str = "toddi_s_1[mark]";

/// Each buff that comes, by its key, and each that ends, both with their unit.
fn buffs_of(b: &BattleController) -> Vec<(u32, (u32, String))> {
    let mut keys = std::collections::BTreeMap::new();
    let mut found = Vec::new();
    for r in b.trace().unwrap() {
        match &r.event {
            Event::BuffOn { uid, buff, key, .. } => {
                keys.insert(*buff, key.clone());
                found.push((r.frame, (*uid, format!("+{key}"))));
            }
            Event::BuffOff { uid, buff } => {
                found.push((r.frame, (*uid, format!("-{}", keys[buff]))));
            }
            _ => {}
        }
    }
    found
}

fn told(rows: &[(u32, u32, &str)]) -> Vec<(u32, (u32, String))> {
    let rows = rows.iter();
    rows.map(|&(frame, uid, row)| (frame, (uid, row.into())))
        .collect()
}

#[test]
fn both_operators_deploy_at_each_unlocked_skill_level() {
    for (character, skill, levels) in [(CEMENT, BLAST, 6), (TODDIFONS, SWITCH, 7)] {
        let (_root, data) = lane(skill, |_, _| {});
        let input = input(&[(
            character,
            1,
            if skill == BLAST { (1, 4) } else { (2, 1) },
            1,
        )]);
        for level in 1..=levels {
            let run = load_with(&data, &PREFABS, input.clone(), level, [(300, 2)]).unwrap();
            let mut battle = replay::recorded(Arc::new(run), 0);
            replay::advance_to(&mut battle, 150);
            let (_, deployed) = battle.operators().next().unwrap();
            assert_eq!(deployed.character, character);
            assert_eq!(deployed.skill_level, level);
        }
    }
}

/// 100-p57-m, from its start to the second cast, without the third operator, who comes after it. In
/// F1759 the mark goes to the first of two slimes (#100617-100686), and in F3780 to the one of four
/// enemies that is the heaviest (#354989-354991).
#[test]
fn a_mark_goes_where_the_captured_one_did() {
    let member = |card, character: &str, phase, level, skill_level| Member {
        card,
        character: character.into(),
        phase,
        level,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level,
        module: None,
    };
    let (first, own) = (2147483784, 2147483804);
    let operation = |stamp, op, card, (row, col), direction| Operation {
        stamp,
        op,
        card,
        tile: GridPosition { row, col },
        direction,
    };
    let input = Input {
        squad: vec![
            member(first, "char_381_bubble", 1, 1, 7),
            member(own, TODDIFONS, 0, 50, 4),
        ],
        operations: vec![
            operation(0x412ffff5, 0, first, (3, 5), 3),
            operation(0x4203fff8, 0, own, (2, 3), 1),
            operation(0x426a887a, 2, own, (2, 3), 0),
            operation(0x42fbfff0, 2, own, (2, 3), 0),
        ],
    };
    let run = Run::load(&crate::common::MIRROR, "main_01-01", &PREFABS, &input).unwrap();
    // The capture starts at counter 12 after four deck previews and six enemy templates (2A2DCA0).
    let mut b = replay::recorded(Arc::new(run), 2);
    assert_eq!(b.global_counter(), 12);
    replay::advance_to(&mut b, 3781);
    let marks = buffs_of(&b).into_iter();
    let marks: Vec<_> = marks
        .filter(|row| row.1.1 == format!("+{MARKED}"))
        .collect();
    let expected = [(1759, 32), (3780, 76)];
    assert_eq!(
        marks,
        expected.map(|(frame, uid)| (frame, (uid, format!("+{MARKED}"))))
    );
    let keys = story(&b, |event| match event {
        Event::Spawn {
            uid, prefab_key, ..
        } if [32, 33, 76, 79, 82, 83].contains(uid) => Some(prefab_key.clone()),
        _ => None,
    });
    let keys: Vec<_> = keys.iter().map(|row| &*row.1).collect();
    let slime = "enemy_1007_slime_2";
    assert_eq!(
        keys,
        [slime, slime, "enemy_1030_wteeth", slime, slime, slime]
    );
}

/// The mark is found as the skill is cast and lasts by itself, also without its operator.
#[test]
fn a_mark_goes_to_the_tag_and_outlasts_its_operator() {
    let (_root, data) = field_of(|rows, _| tag(rows, 2, json!(["sarkaz"])));
    for leaves in [false, true] {
        let ops = [(150, 2), (400, 1)];
        let ops = ops.into_iter().take(1 + usize::from(leaves));
        let mut b = begin(&data, &PREFABS, ops);
        replay::advance_to(&mut b, 800);
        let over = if leaves { 400 } else { 751 };
        let mut expected = told(&[
            (150, OPERATOR, "+toddi_s_1[switch]"),
            (150, 10, "+toddi_s_1[mark]"),
            (over, OPERATOR, "-toddi_s_1[switch]"),
            (751, 10, "-toddi_s_1[mark]"),
        ]);
        expected.sort_by_key(|row| row.0);
        assert_eq!(buffs_of(&b), expected);
    }
}

/// Both operations are due in F150: she leaves after the cast and before the spells.
#[test]
fn a_withdrawal_in_the_frame_of_the_cast_lets_no_mark_come() {
    let (_root, data) = field_of(|_, _| {});
    for leaves in [false, true] {
        let mut own = input(&[(TODDIFONS, 1, (2, 1), 1)]);
        let deploy = own.operations[0];
        let ops = [(150., 2), (150.5, 1)].into_iter();
        let ops = ops.take(1 + usize::from(leaves));
        own.operations
            .extend(ops.map(|(frame, op): (f32, u8)| Operation {
                stamp: (frame / 30.).to_bits(),
                op,
                ..deploy
            }));
        let run = load_with(&data, &PREFABS, own, 1, []).unwrap();
        let mut b = replay::recorded(Arc::new(run), 0);
        replay::advance_to(&mut b, 200);
        assert_eq!(paid(&b, OPERATOR), [150]);
        let left = story(&b, |event| {
            matches!(event, Event::CharFinish { uid: OPERATOR, .. }).then_some(())
        });
        assert_eq!(left, leaves.then_some((150, ())).as_slice());
        let found = buffs_of(&b).into_iter();
        let found: Vec<_> = found.map(|(frame, (_, row))| (frame, row)).collect();
        let expected = ["+toddi_s_1[switch]", "+toddi_s_1[mark]"];
        let expected = expected.iter().filter(|_| !leaves);
        assert_eq!(
            found,
            expected.map(|&row| (150, row.into())).collect::<Vec<_>>()
        );
    }
}

/// The slime stands on her tile before she does. Her first update, in F201, asks before the block comes,
/// so the buff comes with the next one. It goes with her, in the order of the UIDs, whichever acts.
#[test]
fn a_block_from_the_first_update_on_lets_the_sp_come_until_she_leaves() {
    let (_root, data) = lane(BLAST, |_, _| {});
    let input = input(&[(CEMENT, 200, (1, 4), 1)]);
    let run = load_with(&data, &PREFABS, input, 1, [(300, 1)]).unwrap();
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 420);
    let blocks = story(&b, |event| {
        matches!(event, Event::Block { uid: 9, .. }).then_some(())
    });
    assert_eq!(blocks, [(201, ())]);
    let expected = told(&[
        (200, 9, "+sp_recovery_stopped"),
        (202, 9, "+sp_recovery"),
        (300, 9, "-sp_recovery_stopped"),
        (300, 9, "-sp_recovery"),
    ]);
    assert_eq!(buffs_of(&b), expected);
}

/// The first enemy that she blocks stops the effect of her skill (31D7F24), which ends the group but not
/// its switch. That has an effect until its cast of 300 updates ends in F350, after the operations of the
/// frame, so the group is not ready before F351 (2688E94, 306303C) and no child of the first cast is
/// left to end the second.
#[test]
fn a_child_that_outlives_its_group_holds_the_next_cast_back() {
    let (root, _) = lane(BLAST, |rows, skill| {
        ready(rows, skill);
        let level = &mut skill["levels"][0];
        level["prefabId"] = json!(SWITCH);
        level["duration"] = json!(9.99999);
        level["blackboard"] = json!([]);
    });
    let path = root.0.join(crate::common::TEMPLATES);
    let mut templates = read(path.to_str().unwrap());
    let all = read(&format!("data/{}", crate::common::TEMPLATES));
    let mut stop = all["kazema_switchbegin"].clone();
    let starts = &mut stop["eventToActions"]["ON_BUFF_START"];
    let stops = |node: &&Value| {
        node["$type"]
            .to_string()
            .contains("InterruptCharacterSkill")
    };
    *starts = json!([starts.as_array().unwrap().iter().find(stops).unwrap()]);
    templates["kazema_switchbegin"] = stop;
    std::fs::write(path, templates.to_string()).unwrap();
    let data = GameData::open(&root.0).unwrap();
    let mut character = record("character", CEMENT);
    let toggled = component(&mut character, TOGGLED);
    *nested(toggled, "_buffs.0.templateKey") = json!("kazema_switchbegin");
    let mut skill = record("skill", SWITCH);
    let own = component(&mut skill, "Torappu.Battle.CastSkill");
    *field(own, "_allowSpRecoveryWhenAffecting") = json!(1);
    let switch = component(&mut skill, ACTIVE);
    *nested(switch, "_buffs.0.templateKey") = json!("empty");
    *nested(switch, "_buffs.0.blackboard") = json!([]);
    let export = exported(&ENEMIES, |kind, key| match (kind, key) {
        ("character", CEMENT) => Some(character.clone()),
        ("skill", SWITCH) => Some(skill.clone()),
        _ => None,
    });
    let prefabs = PrefabData::open(&export.0).unwrap();
    let mut b = cement((&data, &prefabs), 1, [50, 350]).unwrap();
    replay::advance_to(&mut b, 700);
    assert_eq!(paid(&b, OPERATOR), [50, 351]);
    let ends = story(&b, |event| match *event {
        Event::CastEnd {
            uid: OPERATOR,
            reason,
            ..
        } => Some(reason),
        _ => None,
    });
    let blocked = story(&b, |event| {
        matches!(event, Event::Block { uid: OPERATOR, .. }).then_some(())
    });
    let stopped = blocked[0].0 + 1;
    assert!(ends.contains(&(stopped, 1)), "{ends:?}");
    // The mark and the switch of the first cast, the mark of the second, and its group within the end of
    // its own switch. Her attacks end in other frames.
    let ended = |frame| ends.iter().filter(|end| end.0 == frame).count();
    assert_eq!([51, 350, 352, 651].map(ended), [1, 1, 1, 2], "{ends:?}");
}

/// Every field of the groups and of what stands in them that a run would have to execute otherwise.
#[test]
fn a_field_of_a_group_or_its_children_that_no_battle_executes_is_refused() {
    let null = json!([0, 0]);
    let one = json!([{}]);
    let skills = [
        (GROUP, "_alsoInterruptSubAbilities", json!(1)),
        (GROUP, "_useEscaptime", json!(1)),
        (GROUP, "_alsoCheckChildrenAffecting", json!(0)),
        (GROUP, "_finishAllAbilitiesIfOneFinish", json!(1)),
        (GROUP, "_mainAbility", json!([0, 7])),
        (GROUP, "_timeMode", json!(0)),
        (GROUP, "_updateCooldownAfterSubAbilitiesAttached", json!(1)),
        (GROUP, "_abilities", json!([])),
        (ACTIVE, "_interruptAbilityOnDetach", json!(1)),
        (TO_TARGET, "m_Enabled", json!(0)),
        (TO_TARGET, "_waitForAttackEvent", json!(1)),
        (TO_TARGET, "_selectTargetTiming", json!(1)),
        (TO_TARGET, "_timeMode", json!(1)),
        (TO_TARGET, "_allowNoTarget", json!(0)),
        (TO_TARGET, "_animKey", json!("Skill")),
        (TO_TARGET, "_faceToDefault", json!(0)),
        (TO_TARGET, "_cooldown", json!("3f800000")),
        (TO_TARGET, "_actions", json!(["[{}]", []])),
        (TO_TARGET, "_selector", null.clone()),
    ];
    for (class, name, value) in skills {
        let mut r = record("skill", SWITCH);
        let ability = component(&mut r, class);
        assert_ne!(*field(ability, name), value, "{name}");
        *field(ability, name) = value;
        let (_export, prefabs) = edited(&ENEMIES, "skill", SWITCH, &r);
        let (_root, data) = field_of(|_, _| {});
        let error = load(&data, &prefabs, []).err();
        if matches!(
            name,
            "m_Enabled" | "_mainAbility" | "_abilities" | "_actions"
        ) {
            let error = error.unwrap_or_else(|| panic!("{name} accepted"));
            assert!(error.contains(name), "{name}\n{error}");
        } else {
            assert_eq!(error, None, "{name}");
        }
    }
    let traits = [
        (GROUP, "_alsoCheckChildrenAffecting", json!(1)),
        (GROUP, "_abilities", json!([])),
        (TOGGLED, "_checker", null),
        (TOGGLED, "_unmanagedBuffsWhenToggleOn", one.clone()),
        (TOGGLED, "_buffsWhenToggleOff", one.clone()),
        (TOGGLED, "_isInverseToggle", json!(1)),
        (TOGGLED, "_setToggleFalseOnDetached", json!(1)),
        (CHECKER, "_blockMinCnt", json!(2)),
        (CHECKER, "_blockMaxCnt", json!(1)),
        (CHECKER, "_buffsToBlockee", one),
    ];
    for (class, name, value) in traits {
        let mut r = record("character", CEMENT);
        let ability = component(&mut r, class);
        assert_ne!(*field(ability, name), value, "{name}");
        *field(ability, name) = value;
        let (_export, prefabs) = edited(&ENEMIES, "character", CEMENT, &r);
        let (_root, data) = lane(BLAST, |_, _| {});
        let error = cement((&data, &prefabs), 1, []).err();
        if matches!(
            name,
            "_abilities"
                | "_checker"
                | "_unmanagedBuffsWhenToggleOn"
                | "_buffsWhenToggleOff"
                | "_buffsToBlockee"
        ) {
            let error = error.unwrap_or_else(|| panic!("{name} accepted"));
            assert!(error.contains(name), "{name}\n{error}");
        } else {
            assert_eq!(error, None, "{name}");
        }
    }
}

/// The ID of a GameObject names no component.
#[test]
fn a_reference_to_an_object_in_the_place_of_a_component_is_refused_by_its_field() {
    for (kind, key, class, name) in [
        ("skill", SWITCH, TO_TARGET, "_selector"),
        ("character", CEMENT, TOGGLED, "_checker"),
    ] {
        let mut r = record(kind, key);
        let object = r[0][0].clone();
        *field(component(&mut r, class), name) = json!([0, object]);
        let (_export, prefabs) = edited(&ENEMIES, kind, key, &r);
        let error = if kind == "skill" {
            let (_root, data) = field_of(|_, _| {});
            load(&data, &prefabs, []).err()
        } else {
            let (_root, data) = lane(BLAST, |_, _| {});
            cement((&data, &prefabs), 1, []).err()
        };
        let error = error.unwrap();
        assert!(error.contains(name), "{class}.{name}\n{error}");
    }
}

/// The skill takes the one ability of its root (2A52F10), which would be either of two there, and an
/// ability that the group does not name would never be cast.
#[test]
fn an_ability_beside_a_group_or_unknown_to_it_is_refused() {
    let owner = |r: &mut Value, class: &str| {
        let ability = component(r, class);
        field(ability, "m_GameObject")[1].as_i64().unwrap()
    };
    let (_root, data) = field_of(|_, _| {});
    let refused = |r: &Value, field: &str| {
        let (_export, prefabs) = edited(&ENEMIES, "skill", SWITCH, r);
        super::refused(&data, &prefabs, field);
    };
    for class in [ACTIVE, TO_TARGET] {
        for place in [GROUP, ACTIVE] {
            let mut r = record("skill", SWITCH);
            let (other, on) = (component(&mut r, class).clone(), owner(&mut r, place));
            add(&mut r, other, 7, on);
            refused(&r, class);
        }
        // One that it names, but on the root.
        let mut r = record("skill", SWITCH);
        let root = owner(&mut r, GROUP);
        let child = take(&mut r, |o| o[1] == class);
        let id = child[0].as_i64().unwrap();
        add(&mut r, child, id, root);
        refused(&r, class);
    }
}

/// The mark searches with a selector of its own, which takes the range and the `max_target` of the level.
#[test]
fn a_level_changes_whom_the_mark_finds() {
    for (range, most, marks) in [(None, None, 1), (None, Some(2.), 2), (Some("0-1"), None, 0)] {
        let (_root, data) = field_of(|_, row| {
            if let Some(range) = range {
                row["rangeId"] = json!(range);
            }
            let board = row["blackboard"].as_array_mut().unwrap();
            board.extend(most.map(|most| json!({ "key": "max_target", "value": most })));
        });
        let mut b = begin(&data, &PREFABS, [(150, 2)]);
        replay::advance_to(&mut b, 260);
        let on = format!("+{MARKED}");
        let found = buffs_of(&b).iter().filter(|row| row.1.1 == on).count();
        assert_eq!(found, marks, "{range:?} {most:?}");
    }
}

/// 309C5C4: the checker takes it for the least number of enemies.
#[test]
fn a_board_can_change_what_counts_as_a_block() {
    let (root, _) = lane(BLAST, |_, _| {});
    let path = root.0.join(CHARS);
    let mut table = read(path.to_str().unwrap());
    table[CEMENT]["trait"] = json!({ "candidates": [{
        "unlockCondition": { "phase": 0, "level": 1 },
        "requiredPotentialRank": 0,
        "blackboard": [{ "key": "cnt", "value": 2., "valueStr": null }],
        "overrideDescripton": null, "prefabKey": null, "rangeId": null
    }] });
    std::fs::write(path, table.to_string()).unwrap();
    let data = GameData::open(&root.0).unwrap();
    let mut battle = cement((&data, &PREFABS), 1, []).unwrap();
    replay::advance_to(&mut battle, 150);
    assert!(battle.operators().next().is_some());
}
