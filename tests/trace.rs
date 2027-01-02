use arknights_sim::engine::{BattleController, Phase, SchedulerCounts};
use arknights_sim::stage::{GameData, PrefabData, Run};
use arknights_sim::trace::*;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

const FULL: &str = "trace 4 test
stage test_01
run seed=-17
F 0
- state 0 1 0 0
- start 10 99 0 8 2
- wave 0 0
F 4
7 action 0 3 1
7 allocate 40 PreviewCursor
7 foot 41 80000000 3eaaaaab
7 create 41 ant 0 2 3f000000 bf800000
7 spawn 1,1,0,1,1,0,0,0
7 foot 42 3e800000 00000000
7 create 42 ant 1 5 40000000 3fc00000
7 spawn 2,2,1,2,1,0,0,0
7 foot 43 be800000 3dcccccd
7 create 43 bee 0 1 40400000 3f000000
7 spawn 3,3,1,3,1,0,0,0
7 wave 0 3
F 5
3 recycle 41
3 ledger 0,2,0,3,1,1,0,1
- unit_end 42 40 50 5 4 3 100 1 0 1,2,3,4,5 2 1 3f800000 00000000 4 beaaaaab 80000000
- unit_end 43 90 90 8 1 6 80 0 9 - 0 1 40400000 3f000000 7 7fc00001 3dcccccd
- snap - 1 19 8 1 0 0,2,0,3,1,1
F 6
3 log 1 0 - 0 0 0 0 - 0 0 0 00000000 00000000 2 -
- unit_end 42 40 50 5 4 3 100 1 0 - 0 -1 3f800001 00000000 5 00000000 00000000
- snap - 0 19 8 2 0 0,2,0,3,1,2
";
const HEAD: &str = "trace 4 test\nstage s\nrun seed=0\nF 1\n";
const LAST: &str = "- snap - 0 19 8 2 0 0,2,0,3,1,2";

#[test]
fn display_reproduces_the_parsed_text_byte_for_byte() {
    assert_eq!(Trace::parse(FULL).unwrap().to_string(), FULL);
}

#[test]
fn phase_tokens_are_ordinal_plus_one_and_a_dash_outside_ticks() {
    for (token, phase) in std::iter::once(("-".to_owned(), None)).chain(
        Phase::ALL
            .into_iter()
            .enumerate()
            .map(|(i, p)| ((i + 1).to_string(), Some(p))),
    ) {
        let text = format!("{HEAD}{token} allocate 2 Enemy\n");
        let trace = Trace::parse(&text).unwrap();
        assert_eq!(trace.records[0].phase, phase, "{token}");
        assert_eq!(trace.to_string(), text);
    }
}

#[test]
fn parse_decodes_the_header() {
    assert_eq!(
        Trace::parse(FULL).unwrap().header,
        Header {
            resource: "test".into(),
            stage_id: "test_01".into(),
            seed: -17,
            input: Default::default(),
        }
    );
}

#[test]
fn parse_decodes_frame_phase_and_fields_of_every_event_kind() {
    use Event::*;
    let records = Trace::parse(FULL).unwrap().records;
    let p3 = Some(Phase::ObjectFixedUpdate);
    let p7 = Some(Phase::CoroutineSimulateTick);
    let check = |ordinal: usize, frame, phase, event| {
        assert_eq!(
            records[ordinal - 1],
            Record {
                frame,
                phase,
                event
            },
            "record {ordinal}"
        );
    };
    check(
        1,
        0,
        None,
        State {
            from: 0,
            to: 1,
            objects: 0,
            buffs: 0,
        },
    );
    check(
        2,
        0,
        None,
        Start {
            cost: 10,
            cost_max: 99,
            cost_min: 0,
            limit: 8,
            life: 2,
        },
    );
    check(
        3,
        0,
        None,
        Wave {
            completed: 0,
            state: 0,
        },
    );
    check(
        4,
        4,
        p7,
        Action {
            completed: 0,
            index: 3,
            action_type: 1,
        },
    );
    check(
        5,
        4,
        p7,
        Allocate {
            uid: 40,
            class: "PreviewCursor".into(),
        },
    );
    check(
        6,
        4,
        p7,
        Foot {
            uid: 41,
            offset: (0x80000000, 0x3eaaaaab),
        },
    );
    check(
        10,
        4,
        p7,
        Create {
            uid: 42,
            key: "ant".into(),
            extra: 1,
            route: 5,
            position: (0x40000000, 0x3fc00000),
        },
    );
    check(
        11,
        4,
        p7,
        Spawn {
            counts: SchedulerCounts {
                wave_enemies: 2,
                final_enemies: 2,
                blocking: 1,
                spawned_enemies_cnt: 2,
                spawned_waves_cnt: 1,
                finished_enemies_cnt: 0,
                killed: 0,
                valid_missed: 0,
            },
        },
    );
    check(16, 5, p3, Recycle { uid: 41 });
    check(
        17,
        5,
        p3,
        Ledger {
            counts: SchedulerCounts {
                wave_enemies: 0,
                final_enemies: 2,
                blocking: 0,
                spawned_enemies_cnt: 3,
                spawned_waves_cnt: 1,
                finished_enemies_cnt: 1,
                killed: 0,
                valid_missed: 1,
            },
        },
    );
    check(
        18,
        5,
        None,
        UnitEnd {
            uid: 42,
            hp: 40,
            max_hp: 50,
            atk: 5,
            def: 4,
            res: 3,
            aspd: 100,
            sp: 1,
            es: 0,
            ep: Some([1, 2, 3, 4, 5]),
            buffs: 2,
            state: 1,
            position: (0x3f800000, 0),
            cursor: 4,
            velocity: (0xbeaaaaab, 0x80000000),
        },
    );
    check(
        23,
        6,
        None,
        Snap {
            hash: (),
            life: 0,
            cost: 19,
            limit: 8,
            finished: 2,
            killed: 0,
            rest: [0, 2, 0, 3, 1, 2],
        },
    );
    let slots = " 0".repeat(38);
    let text = format!(
        "{HEAD}- card 7 0 1 0 0
- cost_mod 0 -2
- cost_max 0 99
- cost_min 1 1
- life_temp 2 3
- deploy 3 7 op 80000000 00000000 1
- init 3{slots}
- panel 3 42{slots}
- unit_state 3 0 -1
- char_recycle 3
7 fragment 1 2
3 modify 3 2 0 1 100 20 1 0
3 hp 3 20 0
3 sp 3 2 3
3 es 3 1 0
3 ep 3 2 10 1
3 hp_zero 3 0 1
3 cast 3 Ability 2 99
3 effect 3 Ability 2
3 cast_end 3 Ability 0 1 2
9 anim_event 3 Ability
3 buff_new 3 12 2 key
3 buff_on 3 12
3 buff_off 3 12
7 draw 55 3f80000000000001
7 dice 80000000 1
7 range -4 5 0
3 launch 4 3 1 key
3 fly 4 01234567 ffffffff 1 50
3 proj_stop 4 1 50
3 proj_reached 4
3 proj_recycle 4
3 impact 4 2 1 0
7 search 3 1
7 block 3 2 1 1
7 unblock 3 2 0 0
7 unblock_all 3 2,5
7 touch 4 Hit 0 0
7 untouch 4 Hit 0 3
7 touch_clear 3 Aura 2
- aura_end 3 Aura 4 2:1,8:2
- block_end 3 2 5,2
"
    );
    let extra = Trace::parse(&text).unwrap();
    assert_eq!(extra.to_string(), text);
    assert_eq!(
        extra.records[24].event,
        Draw {
            index: 55,
            value: 0x3f80000000000001
        }
    );
    assert_eq!(
        extra.records[40].event,
        AuraEnd {
            uid: 3,
            class: "Aura".into(),
            index: 4,
            targets: vec![(2, 1), (8, 2)]
        }
    );
    assert_eq!(
        extra.records[41].event,
        BlockEnd {
            uid: 3,
            volume: 2,
            enemies: vec![5, 2]
        }
    );
}

#[test]
fn a_cancelled_modifier_round_trips_and_names_its_fields() {
    let text = format!("{HEAD}3 modify 7 0 0 1 5 0 0 1\n");
    let trace = Trace::parse(&text).unwrap();
    assert_eq!(
        trace.records[0].event,
        Event::Modify {
            uid: 7,
            source: 0,
            target_type: 0,
            damage_type: 1,
            amount: 5,
            real: 0,
            applied: 0,
            reason: 1
        }
    );
    assert_eq!(trace.to_string(), text);
    reject_row("modify 7 0 0 1 5 0 0", "reason: decimal i32");
    reject_row("modify 7 0 0 1 5 0 0 1 2", "modify uid source reason extra");
}

#[test]
fn a_recovery_row_round_trips_and_names_its_fields() {
    let text = format!("{HEAD}3 hp 7 4294967296 12884901888\n");
    let trace = Trace::parse(&text).unwrap();
    assert_eq!(
        trace.records[0].event,
        Event::Hp {
            uid: 7,
            before: 1 << 32,
            after: 3 << 32
        }
    );
    assert_eq!(trace.to_string(), text);
    reject_row("hp 7 1", "after: decimal i64");
    reject_row("hp 7 1 2 3", "hp uid before after extra");
}

#[test]
fn buff_and_skill_rows_round_trip_and_name_their_fields() {
    let text = format!("{HEAD}- buff_new 7 1 0 stun\n3 buff_off 7 1\n5 sp 7 171798691840 0\n");
    let trace = Trace::parse(&text).unwrap();
    assert_eq!(
        trace.records[0].event,
        Event::BuffNew {
            uid: 7,
            buff: 1,
            source: 0,
            key: "stun".into()
        }
    );
    assert_eq!(trace.records[1].event, Event::BuffOff { uid: 7, buff: 1 });
    assert_eq!(
        trace.records[2].event,
        Event::Sp {
            uid: 7,
            before: 40 << 32,
            after: 0
        }
    );
    assert_eq!(trace.to_string(), text);
    reject_row("buff_new 7 1 0", "key: one non-empty token");
    reject_row("buff_off 7 1 2", "buff_off uid buff extra");
    reject_row("sp 7", "before: decimal i64");
    reject_row("sp 7 1 2 3", "sp uid before after extra");
}

fn assert_rejected(text: &str, line: usize, tokens: &str) {
    let error = Trace::parse(text).unwrap_err();
    assert_eq!(error.line, line, "{text}: {error}");
    for token in tokens.split_whitespace() {
        assert!(
            error
                .expected
                .split([' ', '<', '>', '|', ',', '='])
                .any(|word| word == token),
            "{error} should mention {token}"
        );
    }
}
fn reject_row(row: &str, tokens: &str) {
    assert_rejected(&format!("{HEAD}- {row}\n"), 5, tokens);
}
fn reject_edits(cases: &[(&str, &str, usize, &str)]) {
    for &(from, to, line, tokens) in cases {
        assert_rejected(&FULL.replacen(from, to, 1), line, tokens);
    }
}

#[test]
fn parse_requires_lf_terminated_lines() {
    assert_rejected("", 1, "trace");
    assert_rejected(&FULL.replace('\n', "\r\n"), 1, "trace");
    assert_rejected(
        FULL.strip_suffix('\n').unwrap(),
        FULL.lines().count(),
        "followed LF",
    );
    reject_edits(&[("7 allocate", "\n7 allocate", 10, "phase: - 1 9")]);
}

#[test]
fn parse_requires_version_resource_one_stage_token_then_the_run_line() {
    reject_edits(&[
        ("trace 4 test\n", "", 1, "trace 4"),
        ("trace 4", "trace 3", 1, "trace 4"),
        ("trace 4 test", "trace 4 ", 1, "resVersion"),
        ("trace 4 test", "trace 4 é", 1, "resVersion"),
        ("stage test_01\n", "", 2, "stage"),
        ("stage test_01", "stage ", 2, "stage"),
        ("stage test_01", "stage test 01", 2, "stage"),
        ("stage test_01", "stage test_01\nstage test_01", 3, "seed"),
    ]);
}

#[test]
fn parse_names_the_invalid_run_field() {
    for body in [
        "seed=+17",
        "seed=-0",
        "seed=-017",
        "seed=2147483648",
        "counter=23 seed=-17",
        "seed=-17 counter=23",
        "seed=-17 ",
    ] {
        assert_rejected(&FULL.replace("seed=-17", body), 3, "seed");
    }
}

#[test]
fn member_skin_is_an_optional_final_token_with_or_without_a_module() {
    let text = |tail: &str| {
        FULL.replacen(
            "F 0",
            &format!("member 7 char_212_ansel 1 55 0 0 0 1{tail}\nF 0"),
            1,
        )
    };
    for module in ["", " boots 3"] {
        let source = text(&format!("{module} skin=char_212_ansel@summer#1"));
        let trace = Trace::parse(&source).unwrap();
        assert_eq!(trace.to_string(), source);
    }
    for tail in [" skin=", " skin=a skin=b", " skin=a 3", " boots 3 skin="] {
        assert_rejected(&text(tail), 4, "member skin");
    }
}

#[test]
fn simulation_checks_the_selected_skin_before_frame_zero() {
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let load = |id: &str, prefabs: &PrefabData| {
        let source = format!(
            "trace 4 test\nstage main_00-01\nrun seed=0\nmember 7 char_212_ansel 1 55 0 0 0 1 skin={id}\nF 0\n- state 0 1 0 0\n"
        );
        let header = Trace::parse(&source).unwrap().header;
        simulate(&header, &data, prefabs, 0, true).map_err(|e| e.to_string())
    };
    load("char_212_ansel#1", &prefabs).unwrap();
    for id in ["missing", "char_284_spot#1"] {
        let error = load(id, &prefabs).err().unwrap();
        assert!(
            error.contains("skin_table.json") && error.contains(id),
            "{error}"
        );
    }
    let error = load(
        "char_212_ansel@summer#1",
        &prefabs.without(arknights_sim::stage::AssetKind::Skin),
    )
    .err()
    .unwrap();
    assert!(
        error.contains("char_212_ansel_char_212_ansel_summer#1"),
        "{error}"
    );
}

#[test]
fn member_lines_carry_a_skill_level_that_matches_the_skill() {
    let text =
        |member: &str| FULL.replacen("F 0", &format!("member 7 ant 1 55 0 0 {member}\nF 0"), 1);
    for (member, skill, level) in [("-1 0", -1, 0), ("0 1", 0, 1), ("2 10", 2, 10)] {
        let mut trace = Trace::parse(&text(member)).unwrap();
        assert_eq!(trace.to_string(), text(member));
        let m = &mut trace.header.input.squad[0];
        assert_eq!((m.skill, m.skill_level), (skill, level));
        m.skill_level = if skill == -1 { 1 } else { 0 };
        let mut out = String::new();
        assert!(std::fmt::write(&mut out, format_args!("{trace}")).is_err());
    }
    for member in [
        "-1",
        "0",
        "-1 1",
        "0 0",
        "0 -1",
        "-2 0",
        "-2 1",
        "0 01",
        "0 1 1",
        "0 1 boots",
        "0 1 boots 01",
        "0 1 boots 3 1",
    ] {
        assert_rejected(&text(member), 4, "member skill_level");
    }
    let trace = Trace::parse(&text("-1 0 boots 3")).unwrap();
    assert_eq!(trace.to_string(), text("-1 0 boots 3"));
    let module = trace.header.input.squad[0].module.as_ref().unwrap();
    assert_eq!((&*module.id, module.level), ("boots", 3));
}

#[test]
fn parse_requires_increasing_decimal_frames_before_records() {
    reject_edits(&[
        ("F 0\n", "", 4, "frame"),
        ("F 4", "F 04", 8, "frame"),
        ("F 4", "F 4294967296", 8, "frame u32"),
        ("F 5", "F 4", 21, "frame increasing"),
        ("F 5", "F 3", 21, "frame increasing"),
    ]);
}

#[test]
fn parse_reports_an_empty_frame_on_its_own_line() {
    reject_edits(&[("F 4", "F 2\nF 4", 8, "record after F:")]);
    assert_rejected(
        &format!("{FULL}F 7\n"),
        FULL.lines().count() + 1,
        "record after F:",
    );
}

#[test]
fn parse_reports_the_invalid_record_field_and_allowed_form() {
    reject_edits(&[
        ("7 allocate", "0 allocate", 10, "phase: - 1 9"),
        ("7 allocate", "10 allocate", 10, "phase: - 1 9"),
        ("7 allocate", "07 allocate", 10, "phase: - 1 9"),
        ("action 0 3 1", "action 0 3 -1", 9, "action_type: decimal"),
        ("41 80000000", "41 xyz", 11, "offset.x: hex"),
        ("recycle 41", "recycle -1", 22, "uid: decimal"),
        (
            "7 allocate",
            "7 jump",
            10,
            "kind: wave action allocate foot spawn unit_end log recycle snap",
        ),
        (
            "allocate 40 PreviewCursor",
            "allocate 40 Enemy 41",
            10,
            "allocate uid extra",
        ),
        (
            "allocate 40 PreviewCursor",
            "allocate 40 Enemy ",
            10,
            "allocate uid extra",
        ),
        ("allocate 40", "allocate  40", 10, "uid: decimal"),
        ("allocate 40", "allocate +40", 10, "uid: decimal"),
        ("allocate 40", "allocate 040", 10, "uid: decimal"),
        ("allocate 40", "allocate 4294967296", 10, "uid: decimal u32"),
        (
            "wave 0 0",
            "wave 18446744073709551616 0",
            7,
            "completed: decimal i32",
        ),
        ("wave 0 0", "wave 0 start", 7, "state: decimal u8"),
        ("0 -1 3f800001", "0 -01 3f800001", 29, "state: decimal i32"),
        (
            "0 -1 3f800001",
            "0 2147483648 3f800001",
            29,
            "state: decimal i32",
        ),
        (
            "00000000 4 beaaaaab",
            "00000000 -0 beaaaaab",
            24,
            "cursor: decimal",
        ),
        ("snap - 1", "snap - 2147483648", 26, "life: decimal i32"),
        ("41 ant 0", "41  0", 12, "key: token"),
        (" 3eaaaaab", "", 11, "offset.y: 8"),
        ("3eaaaaab", "3eaaaaaB", 11, "offset.y: lower-case hex"),
        ("3eaaaaab", "3eaaaaa", 11, "offset.y: 8"),
        ("3eaaaaab", "03eaaaaab", 11, "offset.y: 8"),
        ("1,1,0,1,1,0,0,0", "1,1,0,1,1,0,0", 13, "counts: eight"),
        ("1,1,0,1,1,0,0,0", "1,1,0,1,1,0,0,0,0", 13, "counts: eight"),
        (
            "1,1,0,1,1,0,0,0",
            "1,1,0,4294967296,1,0,0,0",
            13,
            "counts: eight",
        ),
    ]);
    for row in [
        "node 0 0 1 Dice 2 -",
        "node 0 0 1 Dice 1",
        "dice 00000000 2",
        "draw 1 abcdef",
        "snap - 1 1 1 1 1 1,2",
        "aura_end 1 A 0 2:1,1:1",
        "aura_end 1 A 0 2:1,2:2",
        "aura_end 1 A 0 2:0",
        "aura_end 1 A 0 2",
        "block_end 1 2 ",
    ] {
        reject_row(row, "");
    }
    reject_edits(&[("1,2,3,4,5", "1,2,3,4", 24, "ep: five")]);
}

fn against_full(expected: &str) -> Option<Difference> {
    compare(
        &Trace::parse(expected).unwrap().records,
        &Trace::parse(FULL).unwrap().records,
    )
}

#[test]
fn compare_finds_no_difference_between_equal_records() {
    assert_eq!(against_full(FULL), None);
    assert_eq!(
        against_full(&FULL.replace("snap -", "snap 4294967295")),
        None
    );
}

#[test]
fn a_node_differs_as_a_whole_row_but_not_by_its_class() {
    let rows = |rows: &str| Trace::parse(&format!("{HEAD}{rows}\n")).unwrap().records;
    let native = rows("3 node 1 0 2 Dice 0 -cur=bf800000,+cur=3f800000");
    let same = rows("3 node 1 0 2 Roll 0 -cur=bf800000,+cur=3f800000");
    assert_eq!(compare(&native, &same), None);
    for other in [
        "3 node 1 0 2 Roll 1 -cur=bf800000,+cur=3f800000",
        "3 node 1 0 2 Roll 0 -",
        "3 buff_on 1 2",
    ] {
        let difference = compare(&native, &rows(other)).unwrap();
        assert_eq!(difference.field, "record");
        assert_eq!(
            (&*difference.expected, &*difference.actual),
            ("3 node 1 0 2 Dice 0 -cur=bf800000,+cur=3f800000", other)
        );
    }
}

#[test]
fn compare_locates_a_changed_raw_bit() {
    let difference = against_full(&FULL.replace("3f800000", "3f800001")).unwrap();
    assert_eq!(
        difference.to_string(),
        "record 18 F5 phase - unit_end uid 42: position.x expected 3f800001, actual 3f800000"
    );
}

#[test]
fn compare_reports_missing_and_extra_records_as_absent() {
    for (text, ordinal, expected, actual) in [
        (format!("{FULL}{LAST}\n"), 24, LAST, "absent"),
        (
            FULL.strip_suffix(&format!("{LAST}\n")).unwrap().to_owned(),
            23,
            "absent",
            LAST,
        ),
    ] {
        assert_eq!(
            against_full(&text),
            Some(Difference {
                ordinal,
                frame: 6,
                phase: None,
                kind: Kind::Snap,
                uid: None,
                field: "record",
                expected: expected.into(),
                actual: actual.into()
            })
        );
    }
}

#[test]
fn compare_reports_a_reordered_same_phase_record_at_its_first_position() {
    let mut trace = Trace::parse(FULL).unwrap();
    trace.records.swap(17, 18);
    let d = against_full(&trace.to_string()).unwrap();
    assert_eq!(
        (
            d.ordinal,
            d.uid,
            d.field,
            d.expected.as_str(),
            d.actual.as_str()
        ),
        (18, Some(43), "uid", "43", "42")
    );
}

#[test]
fn compare_reports_a_wrong_phase() {
    assert_eq!(
        against_full(&FULL.replace("7 allocate", "3 allocate")),
        Some(Difference {
            ordinal: 5,
            frame: 4,
            phase: Some(Phase::ObjectFixedUpdate),
            kind: Kind::Allocate,
            uid: Some(40),
            field: "phase",
            expected: "3".into(),
            actual: "7".into()
        })
    );
}

#[test]
fn compare_names_the_changed_event_field() {
    for (from, to, field) in [
        ("3eaaaaab", "3eaaaaaa", "offset.y"),
        ("beaaaaab", "beaaaaaa", "velocity.x"),
        ("41 ant", "41 bee", "key"),
        (
            "0,2,0,3,1,1,0,1",
            "0,2,0,4,1,1,0,1",
            "counts.spawned_enemies_cnt",
        ),
        ("snap - 1", "snap - 2", "life"),
        ("4 beaaaaab", "5 beaaaaab", "cursor"),
        ("42 ant 1 5", "42 ant 1 6", "route"),
        ("wave 0 0", "wave 0 3", "state"),
    ] {
        assert_eq!(against_full(&FULL.replace(from, to)).unwrap().field, field);
    }
}

#[test]
fn compare_reports_the_differing_pair_ordinal_and_wire_values() {
    for (from, to, ordinal, field, expected, actual) in [
        ("F 6", "F 7", 21, "frame", "7", "6"),
        (
            "beaaaaab 80000000",
            "beaaaaab 80000001",
            18,
            "velocity.y",
            "80000001",
            "80000000",
        ),
        ("5 2 1 3f800000", "5 2 3 3f800000", 18, "state", "3", "1"),
        ("00000000 2 -", "00000000 1 -", 21, "extra", "1", "2"),
        (
            "7 allocate 40 PreviewCursor",
            "7 recycle 40",
            5,
            "kind",
            "recycle",
            "allocate",
        ),
        (
            "00000000 00000000 2 -",
            "00000001 00000000 2 -",
            21,
            "delta",
            "00000001",
            "00000000",
        ),
    ] {
        let d = against_full(&FULL.replace(from, to)).unwrap();
        assert_eq!(
            (d.ordinal, d.field, d.expected.as_str(), d.actual.as_str()),
            (ordinal, field, expected, actual),
            "{from} -> {to}"
        );
    }
}

#[test]
fn compare_distinguishes_signed_zero_and_nan_payloads_by_bits() {
    for (from, to, field, expected, actual) in [
        (
            "3f800000 00000000",
            "3f800000 80000000",
            "position.y",
            "80000000",
            "00000000",
        ),
        ("7fc00001", "7fc00002", "velocity.x", "7fc00002", "7fc00001"),
    ] {
        let d = against_full(&FULL.replace(from, to)).unwrap();
        assert_eq!(
            (d.field, d.expected.as_str(), d.actual.as_str()),
            (field, expected, actual)
        );
    }
}

#[test]
fn compare_reports_the_first_difference_in_record_order() {
    let expected = FULL
        .replace("4 beaaaaab", "5 beaaaaab")
        .replace("snap - 1", "snap - 2");
    let d = against_full(&expected).unwrap();
    assert_eq!((d.ordinal, d.field), (18, "cursor"));
}

#[test]
fn every_log_is_validated_before_the_unjudged_types_are_dropped() {
    for ty in 0..=22 {
        let text = format!("{HEAD}3 log {ty} 0 - 0 0 0 0 - 0 0 0 00000000 00000000 1 -\n");
        let parsed = Trace::parse(&text);
        match ty {
            1 | 3 | 9..=13 | 17 | 18 | 20 | 21 => assert_eq!(parsed.unwrap().to_string(), text),
            0 | 2 | 4..=8 | 14 | 16 | 19 => {
                assert!(parsed.unwrap().records.is_empty());
                assert!(Trace::parse(&text.replace("00000000", "0")).is_err());
                assert!(Trace::parse(&format!("{text}F 1\n- recycle 1\n")).is_err());
            }
            _ => assert!(parsed.is_err()),
        }
    }
}

/// The keys themselves have the blank: only a row writes it in another way.
#[test]
fn keys_with_a_blank_or_a_percent_sign_stay_one_field() {
    let text = format!(
        "{HEAD}- buff_new 1 2 3 crow_trait[heal%0020fake]\n- launch 1 2 3 a%0025b\n- buff_new 1 2 3 \n"
    );
    let trace = Trace::parse(&text).unwrap();
    let keys = trace.records.iter().map(|record| match &record.event {
        Event::BuffNew { key, .. } | Event::Launch { key, .. } => key.as_str(),
        event => panic!("{event:?}"),
    });
    assert_eq!(
        keys.collect::<Vec<_>>(),
        ["crow_trait[heal fake]", "a%b", ""]
    );
    assert_eq!(trace.to_string(), text);
    for bad in ["a%", "a%20b", "a%002Cb", "a b"] {
        assert!(
            Trace::parse(&format!("{HEAD}- buff_new 1 2 3 {bad}\n")).is_err(),
            "{bad}"
        );
    }
    let text = FULL.replacen(
        "F 0",
        "member 7 ant 1 55 0 0 0 1 equip%0020 3 skin=a%0020b\nF 0",
        1,
    );
    let trace = Trace::parse(&text).unwrap();
    let member = &trace.header.input.squad.last().unwrap();
    assert_eq!(member.module.as_ref().unwrap().id, "equip ");
    assert_eq!(member.skin.as_deref(), Some("a b"));
    assert_eq!(trace.to_string(), text);
}

#[test]
fn log_keys_and_extras_keep_utf16_units_and_distinguish_empty_dash_and_null() {
    for (input, word) in [
        (None, "-"),
        (Some(""), "%"),
        (Some("-"), "%002D"),
        (Some("a-% ⛄🚀\n"), "a-%0025%0020%26C4%D83D%DE80%000A"),
    ] {
        assert_eq!(log_string(input), word);
        let text =
            format!("{HEAD}- log 9 1 {word} 1 0 -1 0 - 0 0 0 00000000 00000001 {word} %D800\n");
        assert_eq!(Trace::parse(&text).unwrap().to_string(), text);
    }
    for bad in ["%0", "%0a00", "%0041", "a%002D", "a%", "雪"] {
        reject_row(
            &format!("log 16 0 - 0 0 0 0 - 0 0 0 00000000 00000000 {bad} -"),
            "extra:",
        );
    }
}

#[test]
fn relative_rebases_every_object_and_buff_but_not_cards_tiles_or_buff_refs() {
    let text = format!(
        "{HEAD}- card 2 0 1 2 3
- state 0 1 40 100
- state 1 2 44 101
- deploy 41 2 a 00000000 00000000 1
- buff_new 41 101 42 k
- buff_on 42 0
- unblock_all 41 42,43
- touch 44 P 2 0
- aura_end 41 A 3 42:2,43:1
- log 3 2 k 41 0 1 0 - 0 0 0 00000000 00000000 1 -
- log 10 3 tile 41 0 0 1 k 43 0 1 00000000 00000000 - -
- log 13 4 buff 0 0 0 0 - 0 0 0 00000000 00000000 - -
"
    );
    let mut trace = Trace::parse(&text).unwrap();
    relative(&mut trace.records);
    assert_eq!(
        trace.to_string(),
        format!(
            "{HEAD}- card 2 0 1 2 3
- state 0 1 0 0
- state 1 2 4 1
- deploy 1 2 a 00000000 00000000 1
- buff_new 1 1 2 k
- buff_on 2 0
- unblock_all 1 2,3
- touch 4 P 2 0
- aura_end 1 A 3 2:2,3:1
- log 3 2 k 1 0 1 0 - 0 0 0 00000000 00000000 1 -
- log 10 3 tile 41 0 0 1 k 3 0 1 00000000 00000000 - -
- log 13 4 buff 0 0 0 0 - 0 0 0 00000000 00000000 - -
"
        )
    );
    for row in ["allocate 40 Enemy", "buff_off 41 99"] {
        let mut bad = Trace::parse(&format!("{HEAD}- state 0 1 40 100\n- {row}\n")).unwrap();
        assert!(std::panic::catch_unwind(move || relative(&mut bad.records)).is_err());
    }
}

/// The least that a file can hold.
const WHOLE: &str = "trace 4 test
stage s
run seed=0
F 0
- state 0 1 0 0
- log 0 0 - 0 0 0 0 - 0 0 0 00000000 00000000 - -
- start 10 99 0 8 2
F 1
- snap - 3 10 8 0 0 0,0,0,0,0,0
F 2
3 log 1 0 - 0 0 0 0 - 0 0 0 00000000 00000000 1 -
3 state 2 3 0 0
- snap - 3 10 8 0 0 0,0,0,0,0,0
";

fn compress(text: &str) -> Vec<u8> {
    let mut encoder = zstd::Encoder::new(Vec::new(), 0).unwrap();
    encoder.include_checksum(true).unwrap();
    encoder.write_all(text.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn a_file_holds_a_whole_battle() {
    let file = std::env::temp_dir().join(format!("trace-{}.trace.zst", std::process::id()));
    let open = |text: &str| {
        fs::write(&file, compress(text)).unwrap();
        Trace::open(&file).map_err(|e| e.to_string())
    };
    // The dropped row is no reason, wherever a frame can have it.
    assert_eq!(open(WHOLE), Ok(Trace::parse(WHOLE).unwrap()));
    let rows: Vec<_> = WHOLE.split_inclusive('\n').collect();
    let (dropped, snap) = (rows[5], rows[8]);
    let without = |n: usize| [&rows[..n], &rows[n + 1..]].concat().concat();
    let after = |n: usize, row: &str| [&rows[..n], &[row], &rows[n..]].concat().concat();
    let cases = [
        (rows[..3].concat(), 4),
        (rows[..9].concat(), 8),
        (WHOLE.replacen(snap, dropped, 1), 8),
        (without(4), 4),
        (without(6), 4),
        (without(10), 10),
        (without(11), 10),
        (without(12), 10),
        (WHOLE.replace("F 1\n", "F 3\n").replace("F 2\n", "F 4\n"), 8),
        (after(7, snap), 4),
        (after(8, rows[6]), 8),
        (after(8, rows[10]), 8),
        (after(9, dropped), 8),
        (after(9, snap), 8),
        (after(13, dropped), 10),
        (after(13, &format!("F 3\n{dropped}")), 10),
    ];
    for (text, line) in cases {
        assert!(Trace::parse(&text).is_ok(), "{text}");
        let error = open(&text).unwrap_err();
        assert!(
            error.starts_with(&format!("line {line}: ")),
            "{error}\n{text}"
        );
    }
    fs::remove_file(&file).unwrap();
}

#[test]
fn compressed_header_and_complete_trace_have_independent_validation() {
    let dir = std::env::temp_dir().join(format!("trace-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let batch = dir.join("batch-0001");
    fs::create_dir(&batch).unwrap();
    let file = batch.join("a.trace.zst");
    let bytes = compress(WHOLE);
    let mut checksum = bytes.clone();
    checksum[bytes.len() - 1] ^= 1;
    for damaged in [
        &bytes[..bytes.len() - 1],
        &checksum,
        &[bytes.as_slice(), b"junk"].concat(),
        WHOLE.as_bytes(),
        &[],
    ] {
        fs::write(&file, damaged).unwrap();
        assert!(Trace::open(&file).is_err());
    }
    let (first, second) = WHOLE.split_at(20);
    fs::write(&file, [compress(first), compress(second)].concat()).unwrap();
    assert_eq!(Trace::open(&file).unwrap(), Trace::parse(WHOLE).unwrap());
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let header = Header::open(&file).unwrap();
    assert!(simulate(&header, &data, &prefabs, 100, true).is_err());
    let head = WHOLE.split_once("F 0").unwrap().0;
    for tail in ["", "F 0\n- broken", "F 0\n- state 0 1 0 0\n"] {
        fs::write(&file, compress(&format!("{head}{tail}"))).unwrap();
        assert_eq!(Header::open(&file).unwrap(), header);
        assert!(Trace::open(&file).is_err());
    }
    let mut reference = Trace::parse("trace 4 other\nstage main_00-01\nrun seed=1\n").unwrap();
    let stage = Run::load(&data, "main_00-01", &prefabs, &reference.header.input).unwrap();
    let mut battle = BattleController::with_global_counter(1, 200);
    battle.record_trace();
    battle.start_replay(Arc::new(stage), true);
    while battle.game().unwrap().checked_result().unwrap().is_none() {
        assert!(battle.fixed_frame_cnt() < 10000);
        battle.on_tick(|_, _| {});
    }
    reference.records = battle.trace().unwrap().to_vec();
    relative(&mut reference.records);
    fs::write(&file, compress(&reference.to_string())).unwrap();
    let run = simulate(&Header::open(&file).unwrap(), &data, &prefabs, 10000, true).unwrap();
    let actual = run.trace.unwrap();
    assert_eq!(Trace::open(&file).unwrap().records, actual.records);
    let mut changed = reference
        .records
        .iter_mut()
        .filter_map(|r| match &mut r.event {
            Event::Foot { offset, .. } => Some(offset),
            _ => None,
        });
    changed.next().unwrap().1 ^= 1;
    changed.next().unwrap().0 ^= 1;
    let changes = differences(&reference.records, &actual.records);
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[1].field, "offset.y");
    assert_eq!(changes[2].field, "offset.x");
    fs::remove_dir_all(&dir).unwrap();
}
