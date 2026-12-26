//! `characterLimit`: who takes a place, from when to when, and the operator fields that a run
//! refuses. An enemy shoots the operator at (2,1), which one hit kills at F53.
use crate::common::{ID, PREFAB_DIR, PREFABS, Root, replay};
use crate::slots::{NCBOW, RANG, SPOT, stage};
use crate::unit_modes::{edited, field, read, record};
use arknights_sim::engine::{BattleController, Phase};
use arknights_sim::stage::{GameData, GridPosition, Input, Member, Operation, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::sync::Arc;

const DURIN: &str = "char_501_durin";
const CHARACTER: &str = "Torappu.Battle.Character";
const SHOT: (i32, i32) = (2, 1);
const GROUND: (i32, i32) = (5, 5);
const DEATH: u32 = 53;
const RECYCLE: u32 = 82;

/// Cards from 1 on, each with its tile, and `(frame, op, card)`; several may share a frame.
fn input(squad: &[(&str, (i32, i32))], ops: &[(u32, u8, u32)]) -> Input {
    let member = |(card, &(character, _)): (u32, &(&str, _))| Member {
        card,
        character: character.into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
        module: None,
    };
    let operation = |(i, &(frame, op, card)): (usize, &(u32, u8, u32))| {
        let (row, col) = squad[card as usize - 1].1;
        Operation {
            stamp: ((frame as f32 + i as f32 * 0.05) / 30.).to_bits(),
            op,
            card,
            tile: GridPosition { row, col },
            direction: 2,
        }
    };
    Input {
        squad: (1..).zip(squad).map(member).collect(),
        operations: ops.iter().enumerate().map(operation).collect(),
    }
}

fn arena(limit: usize) -> (Root, GameData) {
    stage(NCBOW, |level, enemy| {
        level["options"]["characterLimit"] = json!(limit);
        enemy["attributes"]["atk"]["m_value"] = json!(9000);
    })
}

fn begin(data: &GameData, prefabs: &PrefabData, input: &Input) -> BattleController {
    let run = Run::load(data, ID, prefabs, input).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// The rows of cards, costs and operators from `frame` on, with their phase from 1 on.
fn rows(b: &BattleController, frame: u32) -> Vec<(u32, usize, String)> {
    let phase = |p| Phase::ALL.iter().position(|&other| other == p).unwrap() + 1;
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let word = |e: &Event| {
        Some(match e {
            Event::Card { card, from, to, .. } => format!("card {card} {from}>{to}"),
            Event::CostMod { delta, .. } => format!("cost {delta}"),
            Event::Deploy { card, .. } => format!("deploy {card}"),
            Event::CharFinish { reason, .. } => format!("finish {reason}"),
            Event::CharRecycle { .. } => "recycle".into(),
            _ => return None,
        })
    };
    let rows = records.filter_map(|r| Some((r.frame, r.phase.map_or(0, phase), word(&r.event)?)));
    rows.collect()
}

#[track_caller]
fn assert_rows(b: &BattleController, frame: u32, expected: &[(u32, usize, &str)]) {
    let actual = rows(b, frame);
    let actual: Vec<_> = actual.iter().map(|(f, p, w)| (*f, *p, &**w)).collect();
    assert_eq!(actual, expected);
}

#[test]
fn a_dead_operator_keeps_its_place_until_the_recycle_and_every_spawn_before_is_refused() {
    let (_root, data) = arena(1);
    let squad = [(RANG, SHOT), (SPOT, GROUND)];
    let start = |frame| begin(&data, &PREFABS, &input(&squad, &[(1, 0, 1), (frame, 0, 2)]));
    // The control asks only after the end of the test.
    let (mut b, mut control) = (start(DEATH + 1), start(1000));
    for frame in 1..=RECYCLE {
        replay::advance_to(&mut b, frame);
        replay::advance_to(&mut control, frame);
        // Neither the cost nor a card nor a unit shows the refusals, whichever tick it is.
        assert!(b.trace() == control.trace(), "F{frame}");
        let (cost, expected) = (b.game().unwrap().cost(), control.game().unwrap().cost());
        assert_eq!(cost, expected, "F{frame}");
        assert!(cost > 50, "F{frame}: the cost is no reason to refuse");
        assert_eq!(
            b.operators().count(),
            usize::from(frame < DEATH),
            "F{frame}"
        );
    }
    replay::advance_to(&mut b, RECYCLE + 10);
    assert_rows(
        &b,
        DEATH,
        &[
            (DEATH, 3, "finish 2"),
            (DEATH, 3, "card 1 2>3"),
            (RECYCLE, 7, "recycle"),
            (RECYCLE + 1, 5, "deploy 2"),
            (RECYCLE + 1, 5, "cost -15"),
            (RECYCLE + 1, 5, "card 2 1>2"),
        ],
    );
}

#[test]
fn a_withdrawn_operator_gives_its_place_back_in_the_same_input_phase() {
    let (_root, data) = arena(1);
    let ops = [(1, 0, 1), (20, 0, 2), (30, 1, 1), (30, 0, 3)];
    let squad = [(RANG, SHOT), (SPOT, GROUND), (DURIN, (2, 2))];
    let mut b = begin(&data, &PREFABS, &input(&squad, &ops));
    replay::advance_to(&mut b, 29);
    assert_rows(&b, 2, &[]);
    replay::advance_to(&mut b, 30);
    // The spawn refused since F20 is retried before the withdrawal, and the new one follows it.
    let expected = [
        "cost 3",
        "finish 4",
        "card 1 2>3",
        "recycle",
        "deploy 3",
        "cost -12",
        "card 3 1>2",
    ];
    assert_rows(&b, 2, &expected.map(|word| (30, 5, word)));
}

#[test]
fn an_operator_without_the_flag_needs_no_place_and_takes_none() {
    let mut spot = record("character", SPOT);
    *field(character(&mut spot), "_occupiedRemainingCharacterCnt") = json!(0);
    let (_export, prefabs) = edited(&[NCBOW], "character", SPOT, &spot);
    let (_root, data) = arena(1);
    let squad = [(RANG, SHOT), (SPOT, GROUND), (DURIN, (2, 2))];
    let cards = |prefabs, ops: &[_]| {
        let mut b = begin(&data, prefabs, &input(&squad, ops));
        replay::advance_to(&mut b, 20);
        let cards = b.operators().map(|(_, member)| member.card);
        cards.collect::<Vec<_>>()
    };
    let full = [(1, 0, 1), (5, 0, 2), (9, 0, 3)];
    assert_eq!(cards(&prefabs, &full), [1, 2]);
    assert_eq!(cards(&PREFABS, &full), [1]);
    // The first one leaves the place to the second.
    let first = [(1, 0, 2), (5, 0, 1), (9, 0, 3)];
    assert_eq!(cards(&prefabs, &first), [1, 2]);
    assert_eq!(cards(&PREFABS, &first), [2]);
}

#[test]
fn enemies_and_projectiles_take_no_place() {
    let (_root, data) = arena(2);
    let squad = [(RANG, SHOT), (SPOT, GROUND)];
    // The arrow of F50 flies until F53.
    let mut b = begin(&data, &PREFABS, &input(&squad, &[(1, 0, 1), (51, 0, 2)]));
    replay::advance_to(&mut b, 51);
    let launched = |e: &Event| matches!(e, Event::Launch { .. });
    let reached = |e: &Event| matches!(e, Event::ProjReached { .. });
    let seen = |of: &dyn Fn(&Event) -> bool| b.trace().unwrap().iter().any(|r| of(&r.event));
    assert!(b.enemies().count() == 1 && seen(&launched) && !seen(&reached));
    assert_eq!(b.operators().count(), 2);
}

#[test]
fn the_tile_of_a_dead_operator_is_free_before_its_place_is() {
    let squad = [(RANG, SHOT), (DURIN, SHOT)];
    let ops = [(1, 0, 1), (DEATH + 1, 0, 2)];
    for (limit, frame) in [(2, DEATH + 1), (1, RECYCLE + 1)] {
        let (_root, data) = arena(limit);
        let mut b = begin(&data, &PREFABS, &input(&squad, &ops));
        replay::advance_to(&mut b, RECYCLE + 1);
        let deploys = rows(&b, 2).into_iter().filter(|r| r.2 == "deploy 2");
        assert_eq!(deploys.map(|r| r.0).collect::<Vec<_>>(), [frame], "{limit}");
    }
}

#[test]
fn a_card_that_is_ready_before_the_recycle_waits_and_nothing_happens_twice() {
    let (root, _) = arena(1);
    let table = root.0.join("excel/character_table.json");
    let mut rows = read(table.to_str().unwrap());
    let frames = rows[RANG]["phases"][0]["attributesKeyFrames"].as_array_mut();
    for frame in frames.unwrap() {
        frame["data"]["respawnTime"] = json!(0);
    }
    std::fs::write(table, rows.to_string()).unwrap();
    let data = GameData::open(&root.0).unwrap();
    let squad = [(RANG, SHOT), (SPOT, GROUND)];
    let ops = [(1, 0, 1), (DEATH, 0, 1), (DEATH + 1, 0, 2)];
    let mut b = begin(&data, &PREFABS, &input(&squad, &ops));
    replay::advance_to(&mut b, RECYCLE + 10);
    // The one place that comes back goes to the earlier request.
    assert_rows(
        &b,
        2,
        &[
            (DEATH, 3, "finish 2"),
            (DEATH, 3, "card 1 2>3"),
            (DEATH + 1, 2, "card 1 3>1"),
            (RECYCLE, 7, "recycle"),
            (RECYCLE + 1, 5, "deploy 1"),
            (RECYCLE + 1, 5, "cost -10"),
            (RECYCLE + 1, 5, "card 1 1>2"),
        ],
    );
}

fn character(record: &mut Value) -> &mut Value {
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    objects.find(|o| o[1] == CHARACTER).unwrap()
}

/// The value at `path`, the first name of which is a field of the character.
fn at<'a>(record: &'a mut Value, path: &str) -> &'a mut Value {
    let schema = read(&format!("{}/schema.json", PREFAB_DIR));
    let types = schema.as_array().unwrap();
    let mut node = &types.iter().find(|t| t["type"] == CHARACTER).unwrap()["tree"];
    let mut value = &mut character(record)[2];
    for name in path.split('.') {
        let fields = node[3].as_array().unwrap();
        let index = fields.iter().position(|f| f[1] == *name).unwrap();
        (node, value) = (&fields[index], &mut value[index]);
    }
    value
}

#[test]
fn an_operator_field_that_a_run_does_not_execute_is_refused_by_name() {
    let (_root, data) = arena(1);
    let load = |tile, path: &str, value: &Value| {
        let mut r = record("character", RANG);
        *at(&mut r, path) = value.clone();
        let (_export, prefabs) = edited(&[NCBOW], "character", RANG, &r);
        let input = input(&[(RANG, tile)], &[(1, 0, 1)]);
        Run::load(&data, ID, &prefabs, &input).map_err(|e| e.to_string())
    };
    for (path, value) in [
        ("_motionMode", json!(1)),
        ("_blockMode", json!(1)),
        ("_ignoreBlockMode", json!(1)),
        ("_occupiedRemainingCharacterCnt", json!(2)),
        ("_buildCondition.buildableType", json!(4)),
        (
            "_buildCondition.extraBuildConditionArray.SerializedState",
            json!("[{}]"),
        ),
    ] {
        let error = load(SHOT, path, &value)
            .err()
            .unwrap_or_else(|| panic!("{path} is not checked"));
        assert!(
            error.contains(&format!("{RANG}.{path}: require ")),
            "{error}"
        );
    }
    // 2BEEE90: these conditions are checked when the request runs, not when it loads.
    for (path, value) in [
        ("_useSpecificDeadAnim", json!(1)),
        ("_buildCondition.buildableType", json!(0)),
        ("_buildCondition.isTryingOverlapCharacater", json!(1)),
        ("_buildCondition.needSpecifyDirection", json!(0)),
        ("_buildCondition.limitByHostAttackRange", json!(1)),
        ("_buildCondition.limitByHostAbilityRange", json!(1)),
        ("_buildCondition.canNotBuildInHostAttackRange", json!(1)),
        ("_buildCondition.tileKey", json!("tile_road")),
        ("_buildCondition.ignoreBuildableTypeTileTypes", json!(1)),
        ("_buildCondition.advancedBuildableMask", json!(3)),
        ("_buildCondition.overlapOptions._verifySourceId", json!(1)),
        (
            "_buildCondition.overlapOptions._verifySourceProfession",
            json!(1),
        ),
        ("_buildCondition.overlapOptions._overlapPriority", json!(1)),
        (
            "_buildCondition.overlapOptions._changeTargetGraphicColor",
            json!(1),
        ),
        ("_buildCondition.overlapOptions._excludeSourceId", json!(1)),
        (
            "_buildCondition.overlapOptions._verifySourceTargetTokenRelationship",
            json!(1),
        ),
        ("_buildCondition.excludeNoTargetTile", json!(1)),
        ("_buildCondition.extraLocateRange", json!("1-1")),
        ("_buildCondition.checkManuallyBuildableType", json!(1)),
        ("_buildCondition._excludeOccupiedByWalkEnemy", json!(1)),
        ("_buildCondition._checkUpdateBuildable", json!(1)),
    ] {
        load(SHOT, path, &value).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    load(SHOT, "_preprocessData", &json!(1)).unwrap();
    // An empty list of conditions is none, as 50 operators have it.
    let list = "_buildCondition.extraBuildConditionArray.SerializedState";
    load(SHOT, list, &json!("[]")).unwrap();
    // The prefab says on which tiles, whatever the profession.
    let tiles = "_buildCondition.buildableType";
    for (value, ground, highland) in [(1, true, false), (2, false, true), (3, true, true)] {
        let deployed = |tile| {
            let mut b = replay::recorded(Arc::new(load(tile, tiles, &json!(value)).unwrap()), 0);
            replay::advance_to(&mut b, 1);
            b.operators().next().is_some()
        };
        assert_eq!(
            [deployed(GROUND), deployed(SHOT)],
            [ground, highland],
            "{value}"
        );
    }
}
