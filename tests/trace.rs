use arknights_sim::engine::{GameResult, Phase, SchedulerCounts};
use arknights_sim::trace::*;

const FULL: &str = r"arknights-sim-trace 1
stage test_01
input row 0123456789abcdef
input level fedcba9876543210
input enemy ant 000000000000000a
input enemy bee 1234567890abcdef
input prefab ant 8000000000000001
input prefab bee ffffffffffffffff
run seed=-17 counter=23
conditions driver=manual deterministic=1 autoReplay=1 recycleFinish=1 delayTile=1 mode=DefaultGameMode
kinds wave action allocate foot spawn tick finish recycle finish_game
F 0
- wave 0 start
F 4
7 action 0 2 3 1
7 allocate 40
7 foot 41 80000000 3eaaaaab
7 spawn 41 ant 2 3f000000 bf800000 1,1,1,1,0
7 foot 42 3e800000 00000000
7 spawn 42 ant 5 40000000 3fc00000 2,2,2,1,0
7 foot 43 be800000 3dcccccd
7 spawn 43 bee 1 40400000 3f000000 3,3,3,1,0
7 wave 0 release
F 5
3 finish 41 3f000001 bf800000 0,3,3,1,1 1
3 tick 41 -1 3 3f000001 bf800000 00000000 00000000
3 tick 42 1 4 3f800000 00000000 beaaaaab 80000000
3 tick 43 1 7 40400000 3f000000 7fc00001 3dcccccd
3 recycle 41 0,2,3,1,1
F 6
3 finish_game lose 0 0,2,3,1,2
3 finish 42 3f800001 00000000 0,2,3,1,2 0
3 tick 42 -1 5 3f800001 00000000 00000000 00000000
";

// Finish occurs before Tick in FULL, opposite to their order in the kind table.
fn subset() -> String {
    FULL.replace("spawn tick finish recycle", "spawn recycle")
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("3 tick ") && !line.starts_with("3 finish "))
        .collect()
}

#[test]
fn display_reproduces_full_and_subset_traces_byte_for_byte() {
    for (name, text) in [("full", FULL), ("subset", &subset())] {
        let trace = Trace::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(trace.to_string(), text, "{name}");
    }
}

#[test]
#[should_panic(expected = "caller bug: empty trace kinds")]
fn display_panics_on_empty_kinds() {
    let mut trace = Trace::parse(FULL).unwrap();
    trace.header.kinds.clear();
    let _ = trace.to_string();
}

#[test]
#[should_panic(expected = "caller bug: trace record emitted in a phase other than None, 3 or 7")]
fn display_panics_on_a_phase_without_a_wire_token() {
    let mut trace = Trace::parse(FULL).unwrap();
    trace.records[0].phase = Some(Phase::Clock);
    let _ = trace.to_string();
}

#[test]
fn parse_decodes_the_header_in_file_order() {
    assert_eq!(
        Trace::parse(FULL).unwrap().header,
        Header {
            stage_id: "test_01".into(),
            inputs: vec![
                ("row".into(), 0x0123456789abcdef),
                ("level".into(), 0xfedcba9876543210),
                ("enemy ant".into(), 0xa),
                ("enemy bee".into(), 0x1234567890abcdef),
                ("prefab ant".into(), 0x8000000000000001),
                ("prefab bee".into(), 0xffffffffffffffff),
            ],
            seed: -17,
            counter: 23,
            conditions: "driver=manual deterministic=1 autoReplay=1 recycleFinish=1 delayTile=1 mode=DefaultGameMode".into(),
            kinds: vec![Kind::Wave, Kind::Action, Kind::Allocate, Kind::Foot, Kind::Spawn, Kind::Tick, Kind::Finish, Kind::Recycle, Kind::FinishGame],
        }
    );
}

#[test]
fn parse_decodes_frame_phase_and_fields_of_every_event_kind() {
    let records = Trace::parse(FULL).unwrap().records;
    let p3 = Some(Phase::ObjectFixedUpdate);
    let p7 = Some(Phase::CoroutineSimulateTick);
    let counts = |wave_enemies,
                  final_enemies,
                  spawned_enemies_cnt,
                  spawned_waves_cnt,
                  finished_enemies_cnt| SchedulerCounts {
        wave_enemies,
        final_enemies,
        spawned_enemies_cnt,
        spawned_waves_cnt,
        finished_enemies_cnt,
    };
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
        Event::Wave {
            index: 0,
            start: true,
        },
    );
    check(
        2,
        4,
        p7,
        Event::Action {
            wave: 0,
            fragment: 2,
            queue_index: 3,
            action_type: 1,
        },
    );
    check(3, 4, p7, Event::Allocate { uid: 40 });
    check(
        4,
        4,
        p7,
        Event::Foot {
            uid: 41,
            offset: (0x80000000, 0x3eaaaaab),
        },
    );
    check(
        7,
        4,
        p7,
        Event::Spawn {
            uid: 42,
            prefab_key: "ant".into(),
            route_index: 5,
            position: (0x40000000, 0x3fc00000),
            counts: counts(2, 2, 2, 1, 0),
        },
    );
    check(
        11,
        5,
        p3,
        Event::Finish {
            uid: 41,
            position: (0x3f000001, 0xbf800000),
            counts: counts(0, 3, 3, 1, 1),
            life: 1,
        },
    );
    check(
        13,
        5,
        p3,
        Event::Tick {
            uid: 42,
            state: true,
            cursor_index: 4,
            position: (0x3f800000, 0),
            velocity: (0xbeaaaaab, 0x80000000),
        },
    );
    check(
        15,
        5,
        p3,
        Event::Recycle {
            uid: 41,
            counts: counts(0, 2, 3, 1, 1),
        },
    );
    check(
        16,
        6,
        p3,
        Event::FinishGame {
            result: GameResult::Lose,
            life: 0,
            counts: counts(0, 2, 3, 1, 2),
        },
    );
}

fn assert_rejected(case: &str, text: &str, line: usize, tokens: &str) -> &'static str {
    let Err(error) = Trace::parse(text) else {
        panic!("accepted {case}")
    };
    assert_eq!(error.line, line, "{case}: {error}");
    for token in tokens.split_whitespace() {
        assert!(
            error
                .expected
                .split([' ', '<', '>', '|', ',', '='])
                .any(|word| word == token),
            "{case}: {error} should mention {token}"
        );
    }
    error.expected
}

fn reject_edits(cases: &[(&str, &str, usize, &str)]) {
    for &(from, to, line, tokens) in cases {
        assert_rejected(
            &format!("{from:?} -> {to:?}"),
            &FULL.replacen(from, to, 1),
            line,
            tokens,
        );
    }
}

#[test]
fn parse_requires_the_version_and_lf_terminated_lines() {
    assert_rejected("empty file", "", 1, "arknights-sim-trace 1");
    assert_rejected(
        "CRLF",
        &FULL.replace('\n', "\r\n"),
        1,
        "arknights-sim-trace 1",
    );
    assert_rejected(
        "missing final newline",
        FULL.strip_suffix('\n').unwrap(),
        33,
        "followed LF",
    );
    reject_edits(&[
        ("trace 1", "trace 2", 1, "arknights-sim-trace 1"),
        ("7 allocate", "\n7 allocate", 16, "phase: 3 7"),
    ]);
}

#[test]
fn parse_requires_stage_and_ordered_inputs_with_unique_keys() {
    let keyed = "input enemy prefab ascending";
    reject_edits(&[
        ("stage test_01\n", "", 2, "stage"),
        (
            "stage test_01",
            "stage test_01\nstage test_01",
            3,
            "input row",
        ),
        (
            "row 0123456789abcdef\ninput level fedcba9876543210",
            "level fedcba9876543210\ninput row 0123456789abcdef",
            3,
            "input row",
        ),
        (
            "0123456789abcdef",
            "10000000000000000",
            3,
            "input row 16 hex",
        ),
        (
            "fedcba9876543210",
            "Fedcba9876543210",
            4,
            "input level lower-case hex",
        ),
        ("enemy bee", "enemy aardvark", 6, keyed),
        ("enemy bee", "enemy ant", 6, keyed),
        ("prefab bee", "prefab aardvark", 8, keyed),
        ("prefab bee", "prefab ant", 8, keyed),
        ("prefab bee", "enemy wasp", 8, keyed),
        ("enemy ant", "other ant", 5, keyed),
        ("enemy ant", "enemy ", 5, keyed),
        ("prefab ant", "prefab ", 7, keyed),
    ]);
}

#[test]
fn parse_names_the_invalid_run_field() {
    for (body, field, other) in [
        ("seed=+17 counter=23", "seed", "counter"),
        ("seed=-0 counter=23", "seed", "counter"),
        ("seed=-017 counter=23", "seed", "counter"),
        ("seed=2147483648 counter=23", "seed", "counter"),
        ("counter=23 seed=-17", "seed", "counter"),
        ("seed=-17 counter=+23", "counter", "seed"),
        ("seed=-17 counter=-0", "counter", "seed"),
        ("seed=-17 counter=023", "counter", "seed"),
        ("seed=-17 counter=4294967296", "counter", "seed"),
    ] {
        let text = FULL.replace("seed=-17 counter=23", body);
        let expected = assert_rejected(body, &text, 9, field);
        assert!(
            !expected.contains(other),
            "{body}: {expected} should name only {field}"
        );
    }
}

#[test]
fn parse_requires_the_exact_conditions_body() {
    reject_edits(&[
        (
            "driver=manual",
            "driver=auto",
            10,
            "conditions driver manual",
        ),
        (
            "mode=DefaultGameMode",
            "mode=DefaultGameMode ",
            10,
            "conditions mode DefaultGameMode",
        ),
    ]);
}

#[test]
fn parse_requires_one_nonempty_ordered_kinds_line() {
    let kinds = "kinds wave action allocate foot spawn tick finish recycle finish_game\n";
    reject_edits(&[
        (kinds, "", 11, "kinds order:"),
        (kinds, "kinds\n", 11, "kinds order:"),
        (kinds, "kinds \n", 11, "kinds order:"),
        ("kinds wave", "kinds  wave", 11, "kinds order:"),
        ("F 0", "kinds wave\nF 0", 12, "frame"),
        ("spawn tick", "spawn jump", 11, "kinds order: tick"),
        ("spawn tick", "tick spawn", 11, "kinds order: spawn tick"),
        ("spawn tick", "spawn tick tick", 11, "kinds order: tick"),
    ]);
}

#[test]
fn parse_requires_increasing_decimal_frames_before_records() {
    reject_edits(&[
        ("F 0\n", "", 12, "frame"),
        ("F 4", "F 04", 14, "frame"),
        ("F 4", "F 4294967296", 14, "frame u32"),
        ("F 5", "F 4", 24, "frame increasing"),
        ("F 5", "F 3", 24, "frame increasing"),
    ]);
}

#[test]
fn parse_reports_an_empty_frame_on_its_own_line() {
    reject_edits(&[("F 4", "F 2\nF 4", 14, "record after F:")]);
    assert_rejected(
        "trailing frame",
        &format!("{FULL}F 7\n"),
        34,
        "record after F:",
    );
}

#[test]
fn parse_reports_the_invalid_record_field_and_allowed_form() {
    reject_edits(&[
        ("7 allocate", "6 allocate", 16, "phase: - 3 7"),
        (
            "action 0 2 3 1",
            "action 0 2 3 -1",
            15,
            "action_type: decimal",
        ),
        ("finish 41 3f000001", "finish 41 xyz", 25, "position.x: hex"),
        ("recycle 41", "recycle -1", 29, "uid: decimal"),
        (
            "7 allocate",
            "7 jump",
            16,
            "kind: wave action allocate foot spawn tick finish recycle finish_game",
        ),
        ("allocate 40", "allocate 40 41", 16, "allocate uid extra"),
        ("allocate 40", "allocate 40 ", 16, "allocate uid extra"),
        ("allocate 40", "allocate  40", 16, "uid: decimal"),
        ("allocate 40", "allocate +40", 16, "uid: decimal"),
        ("allocate 40", "allocate 040", 16, "uid: decimal"),
        ("allocate 40", "allocate 4294967296", 16, "uid: decimal u32"),
        (
            "wave 0 start",
            "wave 18446744073709551616 start",
            13,
            "index: decimal usize",
        ),
        ("wave 0 start", "wave 0 START", 13, "start: start release"),
        ("tick 41 -1", "tick 41 6", 26, "state: 1 -1"),
        ("tick 41 -1 3", "tick 41 -1 -0", 26, "cursor_index: decimal"),
        (
            "finish_game lose",
            "finish_game WIN",
            31,
            "result: win lose",
        ),
        ("lose 0", "lose 2147483648", 31, "life: decimal i32"),
        ("41 ant 2", "41  2", 18, "prefab_key: token"),
        (" 3eaaaaab", "", 17, "offset.y: 8"),
        ("3eaaaaab", "3eaaaaaB", 17, "offset.y: lower-case hex"),
        ("3eaaaaab", "3eaaaaa", 17, "offset.y: 8"),
        ("3eaaaaab", "03eaaaaab", 17, "offset.y: 8"),
        ("1,1,1,1,0", "1,1,1,1", 18, "counts: five"),
        ("1,1,1,1,0", "1,1,1,1,0,0", 18, "counts: five"),
        ("1,1,1,1,0", "1,1,4294967296,1,0", 18, "counts: unsigned"),
    ]);
}

fn against_full(reference: &str) -> Result<Comparison, HeaderMismatch> {
    let reference = Trace::parse(reference).unwrap_or_else(|e| panic!("{e}\n{reference}"));
    compare(&reference, &Trace::parse(FULL).unwrap())
}

#[test]
fn compare_counts_every_record_of_equal_traces() {
    assert_eq!(
        against_full(FULL).unwrap(),
        Comparison {
            compared: 18,
            difference: None,
            unverified: vec![]
        }
    );
}

#[test]
fn compare_locates_a_single_flipped_tick_position_bit() {
    let reference = FULL.replace("3f800000", "3f800001");
    assert_eq!(
        against_full(&reference).unwrap().difference,
        Some(Difference {
            ordinal: 13,
            frame: 5,
            phase: Some(Phase::ObjectFixedUpdate),
            kind: Kind::Tick,
            uid: Some(42),
            field: "position.x",
            reference: "3f800001".into(),
            simulated: "3f800000".into(),
        })
    );
}

#[test]
fn compare_names_changed_or_absent_header_lines_and_both_values() {
    for (from, to, field, reference, simulated) in [
        ("test_01", "test_02", "stage", "test_02", "test_01"),
        (
            "seed=-17",
            "seed=-18",
            "run",
            "seed=-18 counter=23",
            "seed=-17 counter=23",
        ),
        (
            "counter=23",
            "counter=24",
            "run",
            "seed=-17 counter=24",
            "seed=-17 counter=23",
        ),
        (
            "fedcba9876543210",
            "fedcba9876543211",
            "input level",
            "fedcba9876543211",
            "fedcba9876543210",
        ),
        (
            "input enemy ant 000000000000000a\n",
            "",
            "input enemy ant",
            "absent",
            "000000000000000a",
        ),
    ] {
        assert_eq!(
            against_full(&FULL.replace(from, to)),
            Err(HeaderMismatch {
                field: field.into(),
                reference: reference.into(),
                simulated: simulated.into(),
            }),
            "{from} -> {to}"
        );
    }
}

#[test]
fn compare_reports_both_conditions_bodies() {
    let simulated = Trace::parse(FULL).unwrap();
    let mut reference = simulated.clone();
    reference.header.conditions = "driver=auto".into();
    assert_eq!(
        compare(&reference, &simulated),
        Err(HeaderMismatch {
            field: "conditions".into(),
            reference: "driver=auto".into(),
            simulated: "driver=manual deterministic=1 autoReplay=1 recycleFinish=1 delayTile=1 mode=DefaultGameMode".into(),
        })
    );
}

#[test]
fn compare_sets_ticks_aside_when_only_the_kinds_line_drops_tick() {
    let reference = FULL.replace("spawn tick finish", "spawn finish");
    assert_eq!(
        against_full(&reference).unwrap(),
        Comparison {
            compared: 14,
            difference: None,
            unverified: vec![(Kind::Tick, 4)]
        }
    );
}

#[test]
fn compare_counts_unverified_ticks_after_the_first_difference() {
    let reference = FULL
        .replace("spawn tick finish", "spawn finish")
        .replace("7 allocate 40", "7 allocate 39");
    let result = against_full(&reference).unwrap();
    let d = result.difference.unwrap();
    assert_eq!(
        (
            d.ordinal,
            d.field,
            d.reference.as_str(),
            d.simulated.as_str()
        ),
        (3, "uid", "39", "40")
    );
    assert_eq!(result.unverified, vec![(Kind::Tick, 4)]);
}

#[test]
fn compare_counts_omitted_kinds_in_table_order_not_encounter_order() {
    assert_eq!(
        against_full(&subset()).unwrap(),
        Comparison {
            compared: 12,
            difference: None,
            unverified: vec![(Kind::Tick, 4), (Kind::Finish, 2)]
        }
    );
}

#[test]
fn compare_names_the_changed_event_field() {
    for (from, to, field) in [
        ("3eaaaaab", "3eaaaaaa", "offset.y"),
        ("beaaaaab", "beaaaaaa", "velocity.x"),
        ("41 ant", "41 bee", "prefab_key"),
        ("0,2,3,1,1", "0,2,4,1,1", "counts.spawned_enemies_cnt"),
        ("lose 0", "lose 1", "life"),
        ("tick 42 1 4", "tick 42 1 5", "cursor_index"),
        ("42 ant 5", "42 ant 6", "route_index"),
        ("wave 0 start", "wave 0 release", "start"),
    ] {
        let result =
            against_full(&FULL.replace(from, to)).unwrap_or_else(|e| panic!("{field}: {e}"));
        assert_eq!(
            result.difference.map(|d| d.field),
            Some(field),
            "{from} -> {to}"
        );
    }
}

#[test]
fn compare_reports_the_differing_pair_ordinal_and_wire_values() {
    for (from, to, ordinal, field, reference, simulated) in [
        ("F 6", "F 7", 16, "frame", "7", "6"),
        ("7 allocate", "3 allocate", 3, "phase", "3", "7"),
        (
            "beaaaaab 80000000",
            "beaaaaab 80000001",
            13,
            "velocity.y",
            "80000001",
            "80000000",
        ),
        ("tick 42 1 4", "tick 42 -1 4", 13, "state", "-1", "1"),
        (
            "finish_game lose",
            "finish_game win",
            16,
            "result",
            "win",
            "lose",
        ),
    ] {
        let result =
            against_full(&FULL.replace(from, to)).unwrap_or_else(|e| panic!("{field}: {e}"));
        assert_eq!(result.compared, ordinal, "{field}");
        let d = result
            .difference
            .unwrap_or_else(|| panic!("{field}: no difference"));
        assert_eq!(
            (
                d.ordinal,
                d.field,
                d.reference.as_str(),
                d.simulated.as_str()
            ),
            (ordinal, field, reference, simulated),
            "{from} -> {to}"
        );
    }
}

#[test]
fn compare_distinguishes_signed_zero_and_nan_payloads_by_bits() {
    for (from, to, field, reference, simulated) in [
        (
            "3f800000 00000000",
            "3f800000 80000000",
            "position.y",
            "80000000",
            "00000000",
        ),
        ("7fc00001", "7fc00002", "velocity.x", "7fc00002", "7fc00001"),
    ] {
        let result =
            against_full(&FULL.replace(from, to)).unwrap_or_else(|e| panic!("{field}: {e}"));
        let d = result
            .difference
            .as_ref()
            .unwrap_or_else(|| panic!("{field}: no difference"));
        assert_eq!(
            (d.field, d.reference.as_str(), d.simulated.as_str()),
            (field, reference, simulated),
            "{field}"
        );
    }
}

#[test]
fn compare_reports_the_first_difference_in_record_order() {
    let reference = FULL
        .replace("tick 42 1 4", "tick 42 1 5")
        .replace("0,3,3,1,1 1", "0,3,3,1,1 2");
    let d = against_full(&reference).unwrap().difference.unwrap();
    assert_eq!((d.ordinal, d.field), (11, "life"));
}

#[test]
fn compare_checks_headers_before_records() {
    let reference = FULL
        .replace("counter=23", "counter=24")
        .replace("wave 0 start", "wave 0 release");
    assert_eq!(against_full(&reference).unwrap_err().field, "run");
}

#[test]
fn compare_reports_the_first_header_mismatch_in_file_order() {
    let reference = FULL
        .replace("fedcba9876543210", "fedcba9876543211")
        .replace("0123456789abcdef", "0123456789abcdee");
    assert_eq!(against_full(&reference).unwrap_err().field, "input row");
}

#[test]
fn compare_reports_the_first_unpaired_record_in_either_direction() {
    let last = "3 tick 42 -1 5 3f800001 00000000 00000000 00000000";
    let line = format!("{last}\n");
    for (text, compared, ordinal, reference, simulated) in [
        (
            FULL.strip_suffix(&line).unwrap().to_owned(),
            17,
            18,
            "absent",
            last,
        ),
        (format!("{FULL}{line}"), 18, 19, last, "absent"),
    ] {
        let result = against_full(&text).unwrap_or_else(|e| panic!("record {ordinal}: {e}"));
        assert_eq!(result.compared, compared, "record {ordinal}");
        assert_eq!(
            result.difference,
            Some(Difference {
                ordinal,
                frame: 6,
                phase: Some(Phase::ObjectFixedUpdate),
                kind: Kind::Tick,
                uid: Some(42),
                field: "record",
                reference: reference.into(),
                simulated: simulated.into(),
            }),
            "record {ordinal}"
        );
    }
}
