use crate::common::{
    self, CHARS, CUT, DB, HEIGHTS, ID, LEVEL, LEVEL_ID, MIRROR, PREFABS, Root, SKILLS, TEMPLATES,
    replay::{advance_to, recorded},
};
use crate::members::CROISSANT;
use crate::modes::{add, object};
use crate::sequences::HERS;
use crate::slots::{BAIT, NCBOW, arena, fight};
use crate::unit_modes::{YOKAI, edited, exported, field, mode0, read, record, whole_export};
use arknights_sim::engine::{BattleController, PlayerSide};
use arknights_sim::stage::{
    Failure, GameData, GridPosition, Input, Member, Operation, PrefabData, Run, UnitRef,
};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

const RANG: &str = "char_503_rang";
pub(super) const MATOIMARU: &str = "char_289_gyuki";
pub(super) const PLUME: &str = "char_192_falco";
const BUBBLE: &str = "char_381_bubble";
const SPOT: &str = "char_284_spot";

pub(super) static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let mut cut = CUT.clone();
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/{file}")).unwrap()).unwrap()
    };
    let table = read(CHARS);
    for id in [RANG, BUBBLE, SPOT, "char_501_durin", "char_120_hibisc"] {
        cut[CHARS][id] = table[id].clone();
    }
    let ranges = "excel/range_table.json";
    cut[ranges] = read(ranges);
    cut[LEVEL]["options"]["initialCost"] = json!(98);
    cut
});

pub(super) fn input(chars: &[&str], ops: &[(u32, u8, u32)]) -> Input {
    Input {
        squad: chars
            .iter()
            .enumerate()
            .map(|(i, id)| Member {
                card: i as u32 + 1,
                character: (*id).into(),
                level: 1,
                phase: 0,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            })
            .collect(),
        operations: ops
            .iter()
            .map(|&(frame, op, card)| Operation {
                stamp: (frame as f32 / 30.).to_bits(),
                op,
                card,
                tile: if matches!(chars[card as usize - 1], BUBBLE | SPOT) {
                    GridPosition { row: 3, col: 5 }
                } else {
                    GridPosition { row: 1, col: 7 }
                },
                direction: 2,
            })
            .collect(),
    }
}

pub(super) fn run(cut: &Value, input: &Input, prefabs: &PrefabData) -> Result<Run, String> {
    let dir = Root::write(cut);
    Run::load(&GameData::open(&dir.0).unwrap(), ID, prefabs, input).map_err(|e| e.to_string())
}

fn play(cut: &Value, input: Input, end: u32) -> BattleController {
    let mut battle = recorded(Arc::new(run(cut, &input, &PREFABS).unwrap()), 0);
    advance_to(&mut battle, end);
    battle
}

pub(super) fn changes(b: &BattleController) -> Vec<(u32, i32)> {
    b.trace()
        .unwrap()
        .iter()
        .filter_map(|r| match r.event {
            Event::CostMod { delta, .. } => Some((r.frame, delta)),
            _ => None,
        })
        .collect()
}

/// The cost at the end of each frame from `from` on that has changed it.
pub(super) fn costs(b: &BattleController, from: u32) -> Vec<(u32, i32)> {
    let ends = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::Start { cost, .. } | Event::Snap { cost, .. } => Some((r.frame, cost)),
        _ => None,
    });
    let mut ends: Vec<_> = ends.collect();
    ends.dedup_by_key(|end| end.1);
    ends.retain(|end| end.0 >= from);
    ends
}

#[test]
fn full_cost_pauses_and_restarts_a_whole_period_after_spending() {
    let b = play(&FIXTURE, input(&[RANG], &[(74, 0, 1)]), 104);
    assert_eq!(costs(&b, 1), [(30, 99), (74, 92), (104, 93)]);
    // Refund reaches the cap partway through a period. No residual credit after spending.
    let b = play(
        &FIXTURE,
        input(&[RANG, SPOT], &[(1, 0, 1), (169, 1, 1), (175, 0, 2)]),
        205,
    );
    assert_eq!(costs(&b, 169), [(169, 99), (175, 84), (205, 85)]);
}

#[test]
fn initial_cost_is_clamped_and_invalid_period_does_not_tick() {
    let mut cut = FIXTURE.clone();
    cut[LEVEL]["options"]["initialCost"] = json!(105);
    cut[LEVEL]["options"]["costIncreaseTime"] = json!(-1);
    let b = play(&cut, input(&[RANG], &[(1, 0, 1)]), 60);
    assert_eq!(b.game().unwrap().cost(), 92);
}

#[test]
fn timer_and_stamp_use_distinct_epsilon_comparisons() {
    // Nearest binary32 periods straddling D + 42950 raw.
    let mut cut = FIXTURE.clone();
    for (raw, cost) in [
        (42_950, 98),
        (143_165_440 + 42_944, 99),
        (143_165_440 + 42_960, 98),
    ] {
        cut[LEVEL]["options"]["costIncreaseTime"] = json!(raw as f64 / 4294967296.);
        assert_eq!(
            play(&cut, Input::default(), 1).game().unwrap().cost(),
            cost,
            "period {raw}"
        );
    }
    for (stamp, frame) in [(0x3f82226d, 30), (0x3f82226e, 31)] {
        let mut i = input(&[RANG], &[(30, 0, 1)]);
        i.operations[0].stamp = stamp;
        assert_eq!(changes(&play(&FIXTURE, i, 31)), [(frame, -7)]);
    }
}

#[test]
fn replacement_refunds_the_occupant_and_normalizes_born_duration() {
    let mut i = input(&[SPOT, BUBBLE], &[(1, 0, 1), (3, 0, 2), (40, 1, 2)]);
    i.squad[1].favor = 1;
    let b = play(&FIXTURE, i, 45);
    assert_eq!(changes(&b), [(1, -15), (3, 7), (3, -17), (40, 8)]);
    let records = b.trace().unwrap();
    assert!(
        records
            .iter()
            .any(|r| r.frame == 34 && matches!(r.event, Event::UnitState { from: 7, to: 1, .. }))
    );
    // Bubble's first trust step gives DEF 232 + round_even(1.5).
    assert!(
        records
            .iter()
            .any(|r| r.frame == 3
                && matches!(&r.event,Event::Panel{slots,..} if slots.0[2]==234<<32))
    );
}

#[test]
fn ready_precedes_retries_and_refunds_use_live_redeploy_cost() {
    let mut cut = FIXTURE.clone();
    for frame in cut[CHARS][RANG]["phases"][0]["attributesKeyFrames"]
        .as_array_mut()
        .unwrap()
    {
        frame["data"]["respawnTime"] = json!(1);
    }
    let b = play(
        &cut,
        input(
            &[RANG],
            &[
                (1, 0, 1),
                (2, 1, 1),
                (3, 0, 1),
                (34, 1, 1),
                (35, 0, 1),
                (66, 1, 1),
                (67, 0, 1),
            ],
        ),
        98,
    );
    assert_eq!(
        changes(&b),
        [
            (1, -7),
            (2, 3),
            (33, -10),
            (34, 5),
            (65, -14),
            (66, 7),
            (97, -14)
        ]
    );
}

/// OnTick 26D94EC-26D9560 passes over an inactive player, but not his operations (26D9618).
#[test]
fn a_card_waits_only_in_the_frames_of_an_active_player() {
    let mut cut = FIXTURE.clone();
    let frames = &mut cut[CHARS][RANG]["phases"][0]["attributesKeyFrames"];
    for frame in frames.as_array_mut().unwrap() {
        frame["data"]["respawnTime"] = json!(1);
    }
    let input = input(&[RANG], &[(1, 0, 1), (2, 1, 1), (3, 0, 1)]);
    for (inactive, ready) in [(vec![], 33), (vec![2, 10, 11, 12, 13, 14, 33], 39)] {
        let run = run(&cut, &input, &PREFABS).unwrap();
        let mut b = recorded(Arc::new(run), 0);
        for frame in 1..=40 {
            b.mark_player_active(PlayerSide::Default, !inactive.contains(&frame));
            advance_to(&mut b, frame);
        }
        assert_eq!(changes(&b), [(1, -7), (2, 3), (ready, -10)]);
    }
}

#[test]
fn retry_precedes_new_input_and_success_discards_stale_withdraw() {
    let mut cut = FIXTURE.clone();
    cut[LEVEL]["options"]["characterLimit"] = json!(1);
    let b = play(
        &cut,
        input(&[RANG, SPOT], &[(1, 0, 1), (2, 0, 2), (3, 1, 1), (4, 1, 2)]),
        5,
    );
    assert_eq!(changes(&b), [(1, -7), (3, 3), (4, -15), (4, 7)]);
    // Replacement ends the first deployment, so the subsequent withdraw is stale.
    for frame in cut[CHARS][SPOT]["phases"][0]["attributesKeyFrames"]
        .as_array_mut()
        .unwrap()
    {
        frame["data"]["respawnTime"] = json!(1);
    }
    let b = play(
        &cut,
        input(
            &[SPOT, BUBBLE],
            &[(1, 0, 1), (2, 0, 2), (3, 1, 1), (4, 0, 1)],
        ),
        35,
    );
    assert_eq!(changes(&b), [(1, -15), (2, 7), (2, -17), (4, 8), (33, -22)]);
}

#[test]
fn level_and_favor_round_independently_before_addition() {
    let mut i = input(&[BUBBLE], &[(1, 0, 1)]);
    i.squad[0].level = 23;
    i.squad[0].favor = 1;
    let b = play(&FIXTURE, i, 2);
    // DEF: round_even(289.5) + round_even(1.5), not round_even(291).
    assert!(
        b.trace()
            .unwrap()
            .iter()
            .any(|r| matches!(&r.event,Event::Init{slots,..} if slots.0[2]==292<<32))
    );
}

/// The level names the battle phase of a predefined operator `favorPoint`.
#[test]
fn a_predefined_operator_has_the_battle_phase_of_its_level() {
    let mut cut = FIXTURE.clone();
    cut[LEVEL]["predefines"] = json!({
        "characterInsts": [{
            "position": {"row": 3, "col": 5}, "direction": 1, "hidden": false, "alias": null,
            "uniEquipIds": null, "masterInfos": null, "skillIndex": -1, "mainSkillLvl": 0,
            "inst": {"characterKey": BUBBLE, "level": 1, "phase": 0, "favorPoint": 1, "potentialRank": 0},
        }],
        "tokenInsts": [], "characterCards": [], "tokenCards": [],
    });
    let b = play(&cut, input(&[], &[]), 1);
    let mut records = b.trace().unwrap().iter();
    let def = records.find_map(|r| match &r.event {
        Event::Init { slots, .. } => Some(slots.0[2]),
        _ => None,
    });
    // 232 + round_even(1.5)
    assert_eq!(def, Some(234 << 32));
}

#[test]
fn run_admission_rejects_an_unlocked_talent_that_no_run_executes() {
    const HMAU: &str = "char_226_hmau";
    let mut cut = FIXTURE.clone();
    let table = std::fs::read(format!("data/{CHARS}")).unwrap();
    cut[CHARS][HMAU] = serde_json::from_slice::<Value>(&table).unwrap()[HMAU].clone();
    for (id, [locked, unlocked], refusal) in [
        (
            HMAU,
            [(0, 1), (1, 1)],
            Some("char_226_hmau.talents[0].candidates[0] template hmau_t_1"),
        ),
        (RANG, [(0, 29), (0, 30)], None),
        ("char_501_durin", [(0, 29), (0, 30)], None),
    ] {
        let mut i = input(&[id], &[(1, 0, 1)]);
        if id == HMAU {
            i.operations[0].tile = GridPosition { row: 3, col: 5 };
        }
        (i.squad[0].phase, i.squad[0].level) = locked;
        run(&cut, &i, &PREFABS).unwrap();
        (i.squad[0].phase, i.squad[0].level) = unlocked;
        let error = run(&cut, &i, &PREFABS).err();
        match refusal {
            Some(refusal) => assert!(error.unwrap().contains(refusal)),
            None => assert_eq!(error, None),
        }
    }
}

#[test]
fn run_admission_rejects_unsupported_inputs_with_context() {
    let reject = |i: Input, field: &str| {
        let error = run(&FIXTURE, &i, &PREFABS)
            .err()
            .expect("invalid run accepted");
        assert!(
            error.contains(field) && error.contains("require"),
            "{error}"
        );
    };
    let mut i = input(&[RANG], &[(1, 3, 1)]);
    reject(i.clone(), "operation.op");
    i.operations[0].op = 0;
    i.squad[0].potential = 6;
    reject(i, "potential");
    // 27850A0: even a reserve with no log participates in both deck previews.
    run(&FIXTURE, &input(&[RANG, BUBBLE], &[(1, 0, 1)]), &PREFABS).unwrap();
    let mut missing = input(&[RANG], &[(1, 0, 1)]);
    missing.operations[0].card = 2;
    reject(missing, "operation.card");
    let mut invalid = input(&[RANG], &[(1, 0, 1)]);
    invalid.operations[0].stamp = f32::MAX.to_bits();
    reject(invalid, "stamp");
    let mut cut = FIXTURE.clone();
    cut[CHARS][RANG]["subProfessionId"] = json!("closerange");
    run(&cut, &input(&[RANG], &[(1, 0, 1)]), &PREFABS).unwrap();
    let mut cut = FIXTURE.clone();
    cut[CHARS]["other"] = cut[CHARS][RANG].clone();
    let error = run(&cut, &input(&["other"], &[(1, 0, 1)]), &PREFABS)
        .err()
        .unwrap();
    assert!(error.contains("prefab"), "{error}");
}

/// 26DB694 numbers a device of the level when it places it, and a replay finds it by that number
/// (270BB94). It has no card to deploy.
#[test]
fn a_replay_casts_the_skill_of_a_device_of_the_level_by_its_number() {
    let load = |id: &str, second: u8, op, card| {
        let operation = Operation {
            stamp: f32::from(second).to_bits(),
            op,
            card,
            tile: GridPosition { row: 0, col: 0 },
            direction: 0,
        };
        let input = Input {
            operations: vec![operation],
            ..input(&[], &[])
        };
        Run::load(&MIRROR, id, &PREFABS, &input).map_err(|e| e.to_string())
    };
    // The only device of 1-8 has a manual skill, and like every unit of the level it cannot be withdrawn (2B5C2A8).
    let play = |second, op, card| {
        let run = load("main_01-08", second, op, card).unwrap();
        let mut battle = recorded(Arc::new(run), 0);
        advance_to(&mut battle, 700);
        let rows = battle.trace().unwrap().iter();
        let of_the_device = rows.filter_map(|r| match r.event {
            Event::Deploy { card, .. } => Some((r.frame, format!("deploy {card}"))),
            Event::Cast { uid: 9, .. } => Some((r.frame, "cast".into())),
            Event::CharRecycle { uid: 9 } => Some((r.frame, "recycle".into())),
            _ => None,
        });
        of_the_device.collect::<Vec<_>>()
    };
    let placed = (0, "deploy 1".to_string());
    for (second, op, card) in [(20, 2, 2), (20, 1, 1)] {
        assert_eq!(play(second, op, card), [placed.clone()], "{op} {card}");
    }
    let spent = [placed, (600, "cast".into()), (675, "recycle".into())];
    assert_eq!(play(20, 2, 1), spent);
    for (id, op, card) in [
        ("main_01-08", 0, 1),
        ("main_01-08", 1, 0),
        ("main_01-08", 1, 1 << 28),
        ("main_00-01", 1, 1),
    ] {
        let error = load(id, 1, op, card).err().unwrap();
        assert!(
            error.contains("operation.card"),
            "{id} {op} {card}: {error}"
        );
    }
}

/// Every load needs the height of the high ground, where the search for the nearest tile measures it, too.
#[test]
fn a_fixed_table_is_read_once_and_a_missing_one_is_told_to_every_load_that_needs_it() {
    let load = |data: &GameData, id| {
        let input = input(&[id], &[]);
        Run::load(data, ID, &PREFABS, &input).map(|_| ())
    };
    let root = Root::write(&FIXTURE);
    let data = GameData::open(&root.0).unwrap();
    load(&data, RANG).unwrap();
    for table in ["excel/range_table.json", HEIGHTS] {
        std::fs::remove_file(root.0.join(table)).unwrap();
    }
    load(&data, RANG).unwrap();

    let root = Root::write(&FIXTURE);
    let file = root.0.join(HEIGHTS);
    std::fs::remove_file(&file).unwrap();
    let data = GameData::open(&root.0).unwrap();
    for id in [BUBBLE, RANG] {
        let failure = common::only(load(&data, id));
        assert!(matches!(failure, Failure::Read { path, .. } if path == file));
    }
}

/// A level without an entry is flat for a squad that stays on the low ground. An entry that is there holds a height.
#[test]
fn only_a_level_without_an_entry_has_no_height() {
    let broken = json!({LEVEL_ID: {"_debug": 1}});
    for (heights, squad, loads) in [
        (json!({}), &[][..], true),
        (json!({}), &[RANG], false),
        (broken, &[], false),
    ] {
        let mut cut = FIXTURE.clone();
        cut[HEIGHTS] = heights;
        let root = Root::write(&cut);
        let data = GameData::open(&root.0).unwrap();
        let run = Run::load(&data, ID, &PREFABS, &input(squad, &[]));
        if loads {
            run.unwrap();
        } else {
            let failure = common::only(run).to_string();
            assert!(failure.contains("highlandHeight"), "{failure}");
        }
    }
}

/// Without a skill at level 1 of phase 0, without one fully developed, then with each skill at level 7:
/// what the refusal names, or an empty text when the member loads.
#[test]
fn exported_operators_load_or_name_the_missing_dependency() {
    let mut cut = FIXTURE.clone();
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/{file}")).unwrap()).unwrap()
    };
    let (table, skills) = (read(CHARS), read(SKILLS));
    let templates = HERS.as_object().unwrap().clone();
    cut[TEMPLATES].as_object_mut().unwrap().extend(templates);
    let cases: [(&str, &[&str]); 17] = [
        (CROISSANT, &[""; 4]),
        (RANG, &[""; 2]),
        (SPOT, &[""; 3]),
        (BUBBLE, &["", "", "", "bubble_s_2"]),
        ("char_143_ghost", &[""; 4]),
        ("char_281_popka", &[""; 3]),
        ("char_126_shotst", &[""; 4]),
        ("char_500_noirc", &[""; 2]),
        (MATOIMARU, &[""; 4]),
        ("char_120_hibisc", &[""; 3]),
        ("char_209_ardign", &[""; 3]),
        (PLUME, &[""; 3]),
        ("char_211_adnach", &[""; 3]),
        (
            "char_363_toddi",
            &[
                "",
                "talents[0].candidates[2] template filtertag_enhance",
                "talents[0].candidates[2] template filtertag_enhance",
                "skchr_toddi_2",
            ],
        ),
        (
            "char_464_cement",
            &[
                "",
                "talents[0].candidates[2] template cement_t_1",
                "talents[0].candidates[2] template cement_t_1",
                "skchr_cement_2",
            ],
        ),
        (
            "char_402_tuye",
            &[
                "",
                "talents[0].candidates[2] template tuye_tal[atk_scale_up]",
                "skchr_tuye_1 level 7 template tuye_s_1[shield]",
                "skchr_tuye_2 level 7 template tuye_s_2[trigger_heal]",
            ],
        ),
        (
            "char_4016_kazema",
            &[
                "",
                "",
                "",
                "playerInstId: require the original player slot for a linked token uid",
            ],
        ),
    ];
    let mut differences = Vec::new();
    for (id, expected) in cases {
        assert!(PREFABS.modes(id).is_ok(), "{id}");
        cut[CHARS][id] = table[id].clone();
        let slots = table[id]["skills"].as_array().unwrap();
        for slot in slots {
            let skill = slot["skillId"].as_str().unwrap();
            cut[SKILLS][skill] = skills[skill].clone();
        }
        let phases = table[id]["phases"].as_array().unwrap();
        let top = phases.len() - 1;
        let max = phases[top]["maxLevel"].as_i64().unwrap() as i32;
        let bare = [(0, 1, -1), (top, max, -1)];
        let builds = bare
            .into_iter()
            .chain((0..slots.len() as i32).map(|skill| (top, max, skill)));
        assert_eq!(builds.clone().count(), expected.len(), "{id}");
        for (build, field) in builds.zip(expected) {
            let mut input = input(&[id], &[(1, 0, 1)]);
            if table[id]["position"] == "MELEE" {
                input.operations[0].tile = GridPosition { row: 3, col: 5 };
            }
            let member = &mut input.squad[0];
            (member.phase, member.level, member.skill) = build;
            member.skill_level = if member.skill < 0 { 0 } else { 7 };
            let error = run(&cut, &input, &PREFABS).err().unwrap_or_default();
            if error.is_empty() != field.is_empty() || !error.contains(field) {
                differences.push(format!("{id} {build:?}: {error}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn defined_leaves_override_and_undefined_ones_keep_the_earlier_value() {
    let mut cut = FIXTURE.clone();
    let attr = &mut cut[LEVEL]["enemyDbRefs"][1]["overwrittenData"]["attributes"];
    attr["def"] = json!({"m_defined":true,"m_value":0});
    attr["atk"] = json!({"m_defined":false,"m_value":1});
    let b = play(&cut, Input::default(), 2300);
    assert!(
        b.trace().unwrap().iter().any(
            |r| matches!(&r.event,Event::Init{slots,..} if slots.0[1]==200<<32 && slots.0[2]==0)
        )
    );
    // A member that no layer defines keeps the AttributesData constructor's value.
    let enemies = cut[DB]["enemies"].as_array_mut().unwrap();
    for row in enemies {
        row["value"][0]["enemyData"]["attributes"]["maxHp"]["m_defined"] = json!(false);
    }
    let b = play(&cut, Input::default(), 2300);
    assert!(
        b.trace()
            .unwrap()
            .iter()
            .any(|r| matches!(&r.event,Event::Init{slots,..} if slots.0[0]==100<<32))
    );
    cut[LEVEL]["enemyDbRefs"][1]["overwrittenData"]["attributes"]["def"]["m_defined"] = json!(1);
    let err = run(&cut, &Input::default(), &PREFABS).err().unwrap();
    let path = "enemyDbRefs[1].overwrittenData.attributes.def.m_defined";
    assert!(err.contains(path), "{err}");
}

#[test]
fn level_block_volume_controls_admission() {
    let mut cut = FIXTURE.clone();
    let mut squad = input(&[SPOT], &[(160, 0, 1)]);
    squad.operations[0].tile = GridPosition { row: 2, col: 2 };
    let slime = cut[LEVEL]["enemyDbRefs"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| v["id"] == common::SLIME)
        .unwrap();
    cut[LEVEL]["enemyDbRefs"][slime]["overwrittenData"] =
        cut[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
    for (volume, expected) in [(2, Some(2)), (3, None)] {
        cut[LEVEL]["enemyDbRefs"][slime]["overwrittenData"]["attributes"]["blockVolume"] =
            json!({"m_defined":true,"m_value":volume});
        let b = play(&cut, squad.clone(), 600);
        assert_eq!(
            b.trace().unwrap().iter().find_map(|r| match r.event {
                Event::Block { volume, .. } => Some(volume),
                _ => None,
            }),
            expected
        );
    }
}

#[test]
fn unblocked_attack_stops_movement_until_the_cast_finishes() {
    let mut i = input(&[RANG], &[(210, 0, 1)]);
    i.operations[0].tile = GridPosition { row: 2, col: 5 };
    let run = Run::load(&common::MIRROR, "main_01-09", &PREFABS, &i).unwrap();
    let mut b = recorded(Arc::new(run), 0);
    advance_to(&mut b, 1500);
    let events = b.trace().unwrap();
    let uid = events
        .iter()
        .find_map(|r| match &r.event {
            Event::Create { uid, key, .. } if key == "enemy_1028_mocock" => Some(*uid),
            _ => None,
        })
        .unwrap();
    let ticks = events
        .iter()
        .filter_map(|r| match r.event {
            Event::UnitEnd {
                uid: id,
                state,
                position,
                ..
            } if id == uid => Some((state, position)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let first = ticks
        .iter()
        .position(|t| t.0 == 2)
        .expect("must enter ATTACK");
    let duration = ticks[first..].iter().take_while(|t| t.0 == 2).count();
    assert!(duration > 1);
    assert!(
        ticks[first..first + duration]
            .iter()
            .all(|t| t.1 == ticks[first - 1].1)
    );
    assert_eq!(ticks[first + duration].0, 1);
}

fn combat_export() -> (Root, Value) {
    let root = exported(&[common::SABER, common::SLIME], |kind, key| {
        matches!(
            (kind, key),
            ("enemy" | "bake", common::SABER)
                | ("character", RANG)
                | ("projectile", "projectile_arrow")
        )
        .then(|| record(kind, key))
    });
    let manifest = read(root.0.join("manifest.json").to_str().unwrap());
    (root, manifest)
}

#[test]
fn a_missing_spine_only_rejects_the_affected_run() {
    let root = whole_export(&[common::SABER, common::SLIME], |_, _| None);
    let mut manifest = read(root.0.join("manifest.json").to_str().unwrap());
    let entries = manifest["prefabs"].as_array_mut().unwrap();
    let spine = "CAB-101e7b2637ef94dc805cfeb0f017b91a_1189542449334074591";
    entries.retain(|e| e["key"] != spine);
    common::export::save(&root, &manifest);
    let p = PrefabData::open(&root.0).unwrap();
    run(&FIXTURE, &Input::default(), &p).unwrap();
    let err = run(&FIXTURE, &input(&[RANG], &[(1, 0, 1)]), &p)
        .err()
        .unwrap();
    let expected = "char_503_rang.defaultskin SkeletonAnimation [0,-6056659362557684637].\
                    skeletonDataAsset [0,1189542449334074591]: require";
    assert!(err.contains(expected), "{err}");
}

#[test]
fn invalid_attack_data_is_local_to_its_users() {
    use common::{SABER, export};
    let (root, mut manifest) = combat_export();
    let schema = read(&format!("{}/schema.json", common::PREFAB_DIR));
    for (key, class, field, bad) in [
        (SABER, "MeleeAttack", "_faceToTarget", json!(2)),
        (SABER, "MeleeAttack", "_timeMode", json!(4)),
        (SABER, "MeleeAttack", "_activeBuffs", json!([1])),
        (SABER, "MeleeAttack", "_resetCdStrategy", json!(4)),
        (SABER, "SkeletonAnimation", "timeScale", json!("40000000")),
        (RANG, "Character", "_clearProjectileWhenDead", json!(2)),
        (RANG, "Character", "_isFixedRotation", json!(2)),
        (RANG, "RangedAttack", "_atkScale", json!("7fc00000")),
        (RANG, "SelectorTrigger", "_keepTarget", json!(2)),
        (
            "projectile_arrow",
            "SimpleProjectile",
            "_randomDelayToBorn",
            json!("7fc00000"),
        ),
    ] {
        let entry = manifest["prefabs"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["key"] == key && r["kind"] != "bake")
            .unwrap();
        let file = root
            .0
            .join(format!("{}/{key}.json", entry["kind"].as_str().unwrap()));
        let original = std::fs::read_to_string(file).unwrap();
        let mut v: Value = serde_json::from_str(&original).unwrap();
        let c = v
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c[1].as_str().unwrap().ends_with(class))
            .unwrap();
        let ty = schema
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["type"] == c[1])
            .unwrap();
        let slot = ty["tree"][3]
            .as_array()
            .unwrap()
            .iter()
            .position(|f| f[1] == field)
            .unwrap();
        c[2][slot] = bad;
        export::replace(&root, entry, &v.to_string());
        export::save(&root, &manifest);
        let p = root.prefabs();
        let empty = run(&FIXTURE, &Input::default(), &p);
        let error = if key != SABER {
            empty.unwrap();
            run(&FIXTURE, &input(&[RANG], &[(1, 0, 1)]), &p)
        } else {
            empty
        };
        let message = error
            .err()
            .unwrap_or_else(|| panic!("accepted {key}.{field}"));
        assert!(message.contains(field), "{message}");
        let entry = manifest["prefabs"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["key"] == key && r["kind"] != "bake")
            .unwrap();
        export::replace(&root, entry, &original);
    }
    let entry = manifest["prefabs"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["key"] == SABER && r["kind"] == "bake")
        .unwrap();
    let mut bake: Value = serde_json::from_str(
        PREFABS
            .asset_record(arknights_sim::stage::AssetKind::Bake, SABER)
            .unwrap(),
    )
    .unwrap();
    let duplicate = bake["events"][0].clone();
    bake["events"].as_array_mut().unwrap().push(duplicate);
    export::replace(&root, entry, &bake.to_string());
    export::save(&root, &manifest);
    let p = root.prefabs();
    assert!(
        run(&FIXTURE, &Input::default(), &p)
            .err()
            .unwrap()
            .contains("Attack.events")
    );
}

const ADVANCED: &str = "Torappu.Battle.AdvancedSelector";
const BLOCKED: &str = "Torappu.Battle.BlockedOrAdvancedSelector";
const TRIGGER: &str = "Torappu.Battle.SelectorTrigger";
const CIRCLE: &str = "Torappu.Battle.CircleRange";
const BOX: &str = "Torappu.Battle.AutoLoadBoxRange";
const COLLIDER: &str = "CircleCollider2D";
const SECONDARY: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";

fn component<'a>(record: &'a mut Value, class: &str) -> &'a mut Value {
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    objects.find(|o| o[1] == class).unwrap()
}

/// Why a run with `operator` against a shooter is refused once `edit` has changed the record.
fn refusal(operator: &str, key: &str, edit: impl Fn(&mut Value)) -> Option<String> {
    let kind = if key == NCBOW { "enemy" } else { "character" };
    let mut r = record(kind, key);
    edit(&mut r);
    let (_export, prefabs) = edited(&[NCBOW], kind, key, &r);
    let (_root, data) = arena(NCBOW, |_| {});
    let deploy = if operator == RANG {
        BAIT
    } else {
        (operator, 1, (1, 1), 2)
    };
    let squad = crate::slots::input(&[deploy]);
    let run = Run::load(&data, ID, &prefabs, &squad);
    run.err().map(|e| e.to_string())
}

#[test]
fn a_selector_a_trigger_and_a_range_are_refused_only_by_what_no_run_reads() {
    let refused = |key: &str, class: &str, name: &str, value: &Value| {
        let operator = if key == NCBOW { SPOT } else { key };
        refusal(operator, key, |r| {
            *field(component(r, class), name) = value.clone()
        })
    };
    for (key, class, name, value) in [
        (NCBOW, ADVANCED, "_postFilter", json!(999)),
        (NCBOW, ADVANCED, "_abilityInputTargetAsSortSource", json!(2)),
        (RANG, SECONDARY, "_secondaryFilter", json!(99)),
        (
            RANG,
            SECONDARY,
            "_excludeEnemyInRootTileAtFirst",
            json!("x"),
        ),
    ] {
        let error = refused(key, class, name, &value);
        let error = error.unwrap_or_else(|| panic!("{class}.{name} is not checked"));
        let why = if matches!(name, "_postFilter" | "_secondaryFilter") {
            "not registered"
        } else {
            "require "
        };
        let expected = format!("{key}._modes[0]._attackTrigger.selector.{name}: {why}");
        assert!(error.contains(&expected), "{error}");
    }
    for (key, class, name, value) in [
        (NCBOW, TRIGGER, "_keepTarget", json!(1)),
        (NCBOW, TRIGGER, "_minTargetNum", json!(0)),
        (NCBOW, TRIGGER, "_overrideSearchTargetTick", json!(1)),
        (NCBOW, ADVANCED, "_targetSide", json!(1)),
        (NCBOW, ADVANCED, "_targetMotion", json!(2)),
        (NCBOW, ADVANCED, "_targetCategory", json!(3)),
        (NCBOW, ADVANCED, "_postFilter", json!(3)),
        (NCBOW, ADVANCED, "_ignoreTargetFree", json!(1)),
        (NCBOW, ADVANCED, "_onlyIgnoreSomeOfTargetFreeCase", json!(1)),
        (NCBOW, ADVANCED, "_ignoreAllyTargetFree", json!(1)),
        (NCBOW, ADVANCED, "_ignoreHealFree", json!(1)),
        (NCBOW, ADVANCED, "_ignoreMotionMode", json!(1)),
        (NCBOW, ADVANCED, "_forceIgnoreCamouflage", json!(1)),
        (NCBOW, ADVANCED, "_needProfessionMask", json!(1)),
        (NCBOW, ADVANCED, "_limitTargetNum", json!(0)),
        (NCBOW, ADVANCED, "_maxTargetKey", json!("other")),
        (NCBOW, ADVANCED, "_maxTargetExtraKey", json!("extra")),
        (NCBOW, ADVANCED, "_maxNum", json!(2)),
        (NCBOW, ADVANCED, "_excludeOwner", json!(1)),
        (NCBOW, ADVANCED, "_sortByTauntAtLast", json!(1)),
        (NCBOW, ADVANCED, "_ignoreHitRange", json!(1)),
        (NCBOW, ADVANCED, "_checkUnitType", json!(1)),
        (NCBOW, ADVANCED, "_targetOptionHookedKeys", json!(["key"])),
        (NCBOW, CIRCLE, "_useBlackboardRangeId", json!(1)),
        (NCBOW, CIRCLE, "_extendable", json!(1)),
        (NCBOW, CIRCLE, "_scaleble", json!(1)),
        (SPOT, BLOCKED, "_limitedMaxTargetNumToBlockedCnt", json!(1)),
        (SPOT, BLOCKED, "_allowZeroBlockCntLimit", json!(1)),
        (SPOT, BOX, "_useBlackboardRangeId", json!(1)),
    ] {
        assert_eq!(refused(key, class, name, &value), None, "{class}.{name}");
    }
    assert_eq!(
        refusal(RANG, RANG, |r| {
            component(r, SECONDARY)[1] = json!("Torappu.Battle.EnemyHostSelector");
        }),
        None
    );
    // Another class is not run as a plain search or range.
    for (class, other, place) in [
        (SECONDARY, "ArkDexAdvancedSelector", "selector"),
        (
            BOX,
            "HollowInfiniteLineRange",
            "selector.HollowInfiniteLineRange",
        ),
        (
            TRIGGER,
            "LegionFindLibraryCardTrigger",
            "LegionFindLibraryCardTrigger",
        ),
    ] {
        let named = format!("Torappu.Battle.{other}");
        let error = refusal(RANG, RANG, |r| component(r, class)[1] = json!(named)).unwrap();
        let expected = format!("{RANG}._modes[0]._attackTrigger.{place}");
        let why = "not registered";
        assert!(error.contains(&expected) && error.contains(why), "{error}");
    }
    // A second selector searches again for the cast.
    let shoot = "Torappu.Battle.Abilities.RangedAttack";
    let selector = |r: &mut Value| component(r, ADVANCED)[0].clone();
    let error = refusal(SPOT, NCBOW, |r| {
        let selector = selector(r);
        *field(component(r, shoot), "_selector") = json!([0, selector]);
        *field(component(r, shoot), "_selectTargetSource") = json!(1);
    });
    assert_eq!(error, None);

    // Every class and both motions are taken from the record, whoever has it.
    for (key, class, motion) in [
        (NCBOW, ADVANCED, 3),
        (SPOT, BLOCKED, 3),
        (RANG, SECONDARY, 1),
    ] {
        let operator = if key == NCBOW { SPOT } else { key };
        let edit = |r: &mut Value| *field(component(r, class), "_targetMotion") = json!(motion);
        assert_eq!(refusal(operator, key, edit), None);
    }
    // A negative radius leaves that of the collider.
    let (_root, data) = arena(NCBOW, |e| {
        e["rangeRadius"] = json!({ "m_defined": true, "m_value": -1. });
    });
    let squad = crate::slots::input(&[(SPOT, 1, (1, 1), 2)]);
    Run::load(&data, ID, &PREFABS, &squad).unwrap();
}

/// Enemy.GetModeRangeRadius 2B7F2F4 and CircleRange 2A9BA08: without a radius in the data that of the collider
/// decides, which is `own`, and 0 is a radius. With `_scaleble` the data give a factor of it.
#[test]
fn an_enemy_reaches_as_far_as_its_data_say() {
    let first = |own: f32, radius: Option<f32>, factor: i32| {
        let (_root, data) = arena(NCBOW, |enemy| {
            let value = radius.unwrap_or(0.);
            let defined = radius.is_some();
            enemy["rangeRadius"] = json!({ "m_defined": defined, "m_value": value });
        });
        let mut r = record("enemy", NCBOW);
        *field(component(&mut r, CIRCLE), "_scaleble") = json!(factor);
        *field(range_collider(&mut r), "m_Radius") = json!(format!("{:08x}", own.to_bits()));
        let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &r);
        let rows = fight(&data, &prefabs, &[BAIT], 400);
        let mut spawns = rows.iter().filter_map(|r| match r.event {
            Event::Create { uid, .. } => Some(uid),
            _ => None,
        });
        let enemy = spawns.next().unwrap();
        let mut casts = rows.iter();
        casts.find_map(|r| match r.event {
            Event::Cast { uid, .. } if uid == enemy => Some(r.frame),
            _ => None,
        })
    };
    let (one, more) = (
        first(1., Some(1.), 0).unwrap(),
        first(1., Some(1.5), 0).unwrap(),
    );
    assert!(more < one);
    assert_eq!(first(1., None, 0), Some(one));
    assert_eq!(first(1., None, 1), Some(one));
    assert_eq!(first(0.5, Some(2.), 1), Some(one));
    assert_eq!(first(0.5, Some(2.), 0), Some(more));
    assert_eq!(first(1., Some(0.), 0), None);
}

#[test]
fn a_heal_field_without_a_model_is_refused_by_name() {
    const HEAL: &str = "Torappu.Battle.Abilities.RangedHeal";
    // Both classes occur once in the record of Spot, in its second mode.
    let why = |class: &str, name: &str, value: &Value| {
        let mut r = record("character", SPOT);
        *field(component(&mut r, class), name) = value.clone();
        let (_export, prefabs) = edited(&[NCBOW], "character", SPOT, &r);
        let squad = crate::slots::input(&[(SPOT, 1, (1, 1), 2)]).squad;
        let unit = MIRROR.assemble(&prefabs, UnitRef::Member(&squad[0]));
        let mut unit = unit.unwrap();
        assert!(unit.modes[0].unsupported.is_none());
        unit.modes.remove(1).unsupported.map(|e| e.to_string())
    };
    for (class, name, value) in [
        (HEAL, "_isCont", json!(1)),
        (HEAL, "_isHpRatio", json!(1)),
        (HEAL, "_hasNoActionNode", json!(1)),
        (HEAL, "_ignoreHealFree", json!(1)),
        (HEAL, "_applyEPHeal", json!(1)),
        (HEAL, "_applyHealScaleToEPHealScale", json!(1)),
        (HEAL, "_selectTargetSource", json!(1)),
        (HEAL, "_waitForAttackEvent", json!(0)),
        (HEAL, "_cooldown", json!("3f800000")),
        (HEAL, "_mountPointType", json!(1)),
    ] {
        assert_eq!(why(class, name, &value), None, "{name}");
    }
    let seconds = "require nonnegative FP-representable seconds";
    for (class, name, value, reason) in [
        (HEAL, "_useCachedAtkOnly", json!(2), "require 0 or 1"),
        (
            HEAL,
            "_projectileKey",
            json!("missing_projectile"),
            "missing_projectile: require the prefab of this projectile",
        ),
        (HEAL, "_escapeTime", json!("bf800000"), seconds),
        (HEAL, "_escapeTime", json!("7fc00000"), seconds),
        (ADVANCED, "_postFilter", json!(999), "not registered"),
    ] {
        let error = why(class, name, &value);
        let error = error.unwrap_or_else(|| panic!("{class}.{name} is not checked"));
        let slot = if class == HEAL {
            "_attack"
        } else {
            "_attackTrigger.selector"
        };
        let expected = format!("{SPOT}._modes[1].{slot}.{name}");
        let own = |line: &str| line.contains(&expected) && line.ends_with(reason);
        assert!(error.lines().any(own), "{expected}: {reason}\n{error}");
    }
    // A projectile carries the actions of whichever ability launches it.
    assert_eq!(why(HEAL, "_preDelay", &json!("40000000")), None);
    assert_eq!(why(HEAL, "_useCachedAtkOnly", &json!(1)), None);
    let error = refusal(RANG, RANG, |r| {
        let shoot = component(r, "Torappu.Battle.Abilities.RangedAttack");
        *field(shoot, "_projectileKey") = json!("projectile_spot");
    });
    assert_eq!(error, None);
}

fn owner(component: &mut Value) -> i64 {
    field(component, "m_GameObject")[1].as_i64().unwrap()
}

/// The component `class` on the GameObject that has the component `beside`.
fn sibling<'a>(record: &'a mut Value, beside: &str, class: &str) -> &'a mut Value {
    let owner = owner(component(record, beside));
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    // `m_GameObject` is the first field of a component.
    let own = objects.find(|o| o[1] == class && o[2][0][1] == owner);
    own.unwrap()
}

fn transform<'a>(record: &'a mut Value, class: &str) -> &'a mut Value {
    sibling(record, class, "Transform")
}

/// The collider that the CircleRange of the shooter binds; the root has another.
fn range_collider(record: &mut Value) -> &mut Value {
    sibling(record, CIRCLE, COLLIDER)
}

fn switch_off(record: &mut Value, class: &str) {
    let owner = owner(component(record, class));
    *field(object(record, owner), "m_IsActive") = json!(false);
}

/// `(name, unit, edit, refused field)`; `None` for an edit that still loads.
type Case<'a> = (&'a str, &'a str, &'a dyn Fn(&mut Value), Option<&'a str>);

/// The cases that end otherwise, with their refusal.
fn unexpected(cases: &[Case<'_>]) -> Vec<String> {
    let wrong = cases.iter().filter_map(|&(name, key, edit, field)| {
        let operator = if key == NCBOW { SPOT } else { key };
        let error = refusal(operator, key, edit);
        let expected = |field| format!("{key}._modes[0].{field}: require ");
        let named = match (&error, field) {
            (Some(error), Some(field)) => error.contains(&expected(field)),
            (error, field) => error.is_none() && field.is_none(),
        };
        (!named).then(|| format!("{name}: {error:?}"))
    });
    wrong.collect()
}

#[test]
fn a_range_is_scaled_and_turned_as_long_as_its_axes_follow_the_map() {
    let scale = |bits: &'static str| {
        move |r: &mut Value, class: &str| {
            *field(transform(r, class), "m_LocalScale") = json!([bits, bits, bits]);
        }
    };
    let (eighth, double) = (scale("3e000000"), scale("40000000"));
    let turn = |r: &mut Value, z: &str, w: &str| {
        *field(transform(r, BOX), "m_LocalRotation") = json!(["00000000", "00000000", z, w]);
    };
    let second = |r: &mut Value, class: &str, to: &str| {
        let mut extra = component(r, class).clone();
        extra[1] = json!(to);
        let owner = owner(&mut extra);
        add(r, extra, 1, owner);
    };
    let scaled = |r: &mut Value, flag: i32, radius: &str| {
        *field(component(r, CIRCLE), "_scaleble") = json!(flag);
        *field(range_collider(r), "m_Radius") = json!(radius);
    };
    let wrong = unexpected(&[
        // GetWorldRadius 2A99C1C-CAC measures the collider after every scale above it.
        ("scaled", NCBOW, &|r| eighth(r, CIRCLE), None),
        (
            "scaled above",
            NCBOW,
            &|r| double(r, "Torappu.Battle.UnitMode"),
            None,
        ),
        // Its boxes are components of the same object (2A942E8), placed by its whole matrix (Unity 56E99C).
        ("scaled boxes", RANG, &|r| double(r, BOX), None),
        (
            "boxes turned by a quarter",
            RANG,
            &|r| turn(r, "3f3504f3", "3f3504f3"),
            None,
        ),
        (
            "boxes turned by an eighth",
            RANG,
            &|r| turn(r, "3ec3ef15", "3f6c835e"),
            Some("_attackTrigger.selector.AutoLoadBoxRange.m_LocalRotation"),
        ),
        // It finds nobody (2A9B838).
        (
            "no collider",
            NCBOW,
            &|r| {
                let collider = range_collider(r);
                let (id, owner) = (collider[0].clone(), owner(collider));
                let links = object(r, owner)[2][0].as_array_mut().unwrap();
                links.retain(|link| link[0][1] != id);
                r.as_array_mut().unwrap().retain(|o| o[0] != id);
            },
            None,
        ),
        (
            "two colliders",
            NCBOW,
            &|r| {
                let mut extra = range_collider(r).clone();
                let owner = owner(&mut extra);
                add(r, extra, 1, owner);
            },
            None,
        ),
        (
            "a collider below",
            NCBOW,
            &|r| {
                let collider = range_collider(r).clone();
                let parent = transform(r, CIRCLE);
                let mut child = parent.clone();
                field(parent, "m_Children")
                    .as_array_mut()
                    .unwrap()
                    .push(json!([0, 2]));
                let parent = parent[0].clone();
                let host = owner(&mut child);
                let mut host = object(r, host).clone();
                (host[0], host[2][0]) = (json!(1), json!([]));
                *field(&mut child, "m_Father") = json!([0, parent]);
                r.as_array_mut().unwrap().push(host);
                add(r, child, 2, 1);
                add(r, collider, 3, 1);
            },
            None,
        ),
        (
            "a collider beside boxes",
            RANG,
            &|r| {
                let owner = owner(component(r, BOX));
                let circle = range_collider(&mut record("enemy", NCBOW)).clone();
                add(r, circle, 1, owner);
            },
            None,
        ),
        // GetComponent takes the first.
        (
            "two ranges",
            RANG,
            &|r| second(r, BOX, "Torappu.Battle.GlobalRange"),
            None,
        ),
        (
            "a flag of 2",
            NCBOW,
            &|r| scaled(r, 2, "3f800000"),
            Some("_attackTrigger.selector.CircleRange._scaleble"),
        ),
        (
            "a unit collider",
            NCBOW,
            &|r| scaled(r, 1, "3f800000"),
            None,
        ),
    ]);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_component_is_refused_by_each_field_that_no_run_executes() {
    const SHOOT: &str = "Torappu.Battle.Abilities.RangedAttack";
    const SPINE: &str = "Spine.Unity.SkeletonAnimation";
    let wrong = unexpected(&[
        (
            "a disabled ability",
            NCBOW,
            &|r| *field(component(r, SHOOT), "m_Enabled") = json!(0),
            Some("_attack.m_Enabled"),
        ),
        (
            "a face towards whoever was the target at the start",
            NCBOW,
            &|r| {
                let name = "_checkFaceToFirstCastTargetDownAttack";
                *field(component(r, SHOOT), name) = json!(1);
            },
            None,
        ),
        // The range does not turn with the operator then.
        (
            "a body beside the range",
            RANG,
            &|r| {
                let other = transform(r, "Torappu.Battle.ShadowController")[0].clone();
                *field(mode0(r), "_bodyTransform") = json!([0, other]);
            },
            None,
        ),
        // Its own object is the body then, which is above the range (2BD0FEC).
        (
            "no other body",
            RANG,
            &|r| *field(mode0(r), "_bodyTransform") = json!([0, 0]),
            None,
        ),
    ]);
    assert!(wrong.is_empty(), "{wrong:#?}");
    // It would mirror the mount points.
    let mirrored = |r: &mut Value| *field(component(r, SPINE), "initialFlipX") = json!(1);
    let error = refusal(SPOT, NCBOW, mirrored).unwrap();
    let expected = format!("{NCBOW}.SkeletonAnimation.initialFlipX: require 0");
    assert!(error.contains(&expected), "{error}");
}

#[test]
fn a_trigger_and_an_ability_must_awake_with_the_prefab() {
    const SHOOT: &str = "Torappu.Battle.Abilities.RangedAttack";
    let wrong = unexpected(&[
        (
            "trigger",
            NCBOW,
            &|r| switch_off(r, TRIGGER),
            Some("_attackTrigger.m_IsActive"),
        ),
        (
            "ability",
            NCBOW,
            &|r| switch_off(r, SHOOT),
            Some("_attack.m_IsActive"),
        ),
        // The modes are initialized before the first one switches its object on (2BCA488, 2BCA4F4).
        (
            "mode",
            NCBOW,
            &|r| switch_off(r, "Torappu.Battle.UnitMode"),
            Some("_combat.m_IsActive"),
        ),
        // The pool spawns the root active.
        (
            "root",
            RANG,
            &|r| switch_off(r, "Torappu.Battle.Character"),
            None,
        ),
    ]);
    assert!(wrong.is_empty(), "{wrong:#?}");

    // A trigger that awoke works on below the object of another mode, which is off then.
    let mut r = record("character", BUBBLE);
    let modes = PREFABS.modes(BUBBLE).unwrap();
    let ids = modes
        .iter()
        .map(|m| (m.path_id, m.attack.as_ref().unwrap().path_id));
    let [_, (second, attack)] = ids.collect::<Vec<_>>()[..] else {
        panic!("bubble has two modes");
    };
    let trigger = field(mode0(&mut r), "_attackTrigger").clone();
    let mode = object(&mut r, second);
    *field(mode, "_attackTrigger") = trigger;
    *field(mode, "_animatorHooker") = json!([0, 0]);
    *field(object(&mut r, attack), "_animKey") = json!("Attack");
    let (_export, prefabs) = edited(&[NCBOW], "character", BUBBLE, &r);
    let member = crate::slots::input(&[(BUBBLE, 1, (1, 1), 2)])
        .squad
        .remove(0);
    let unit = common::MIRROR
        .assemble(&prefabs, UnitRef::Member(&member))
        .unwrap();
    let reason = unit.modes[1].unsupported.as_ref().map(|e| e.to_string());
    assert_eq!(reason, None);
}

#[test]
fn only_the_selector_class_makes_a_ranged_operator_prefer_flyers() {
    // (frame, whether the target flies) while a yokai flies through the range.
    let casts = |key: &str, plain: bool| {
        let mut r = record("character", key);
        if plain {
            let fields = component(&mut record("character", "char_501_durin"), ADVANCED)[2]
                .as_array()
                .unwrap()
                .len();
            let selector = component(&mut r, SECONDARY);
            selector[1] = json!(ADVANCED);
            selector[2].as_array_mut().unwrap().truncate(fields);
        }
        let enemies = [YOKAI, common::SLIME, "enemy_1000_gopro", "enemy_1027_mob"];
        let (_export, prefabs) = edited(&enemies, "character", key, &r);
        let input = crate::slots::input(&[(key, 30, (5, 7), 2)]);
        let run = Run::load(&common::MIRROR, "main_00-05", &prefabs, &input).unwrap();
        let mut b = recorded(Arc::new(run), 0);
        advance_to(&mut b, 2480);
        let operator = b.instance_uid(b.operators().next().unwrap().0);
        let mut flyers = Vec::new();
        let mut casts = Vec::new();
        for r in b.trace().unwrap() {
            match &r.event {
                Event::Create { uid, key, .. } if key == YOKAI => flyers.push(*uid),
                Event::Cast { uid, target, .. } if *uid == operator && r.frame > 2280 => {
                    casts.push((r.frame, flyers.contains(target)));
                }
                _ => {}
            }
        }
        casts
    };
    let ranger = [2286, 2316, 2346, 2376, 2406, 2436, 2466];
    assert_eq!(casts(RANG, false), ranger.map(|frame| (frame, true)));
    // By hatred alone the enemies on the ground that come nearer to the exit are first.
    let ground = [2376, 2406];
    let plain = ranger.map(|frame| (frame, !ground.contains(&frame)));
    assert_eq!(casts(RANG, true), plain);
    let durin = [(2326, true), (2375, false), (2424, true), (2473, true)];
    assert_eq!(casts("char_501_durin", false), durin);
}
