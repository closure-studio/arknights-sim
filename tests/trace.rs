use arknights_sim::engine::{GameResult, Phase, SchedulerCounts};
use arknights_sim::trace::*;

const FULL: &str = r"stage test_01
run seed=-17 counter=23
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
            .map(|(i, phase)| ((i + 1).to_string(), Some(phase))),
    ) {
        let text = format!("stage s\nrun seed=0 counter=0\nF 1\n{token} allocate 2\n");
        let trace = Trace::parse(&text).unwrap_or_else(|e| panic!("{token}: {e}"));
        assert_eq!(trace.records[0].phase, phase, "{token}");
        assert_eq!(trace.to_string(), text, "{token}");
    }
}

#[test]
fn parse_decodes_the_header() {
    assert_eq!(
        Trace::parse(FULL).unwrap().header,
        Header {
            stage_id: "test_01".into(),
            seed: -17,
            counter: 23,
            input: Default::default(),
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
            state: 1,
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

#[test]
fn a_cancel_row_round_trips_and_names_its_fields() {
    let text = "stage s\nrun seed=0 counter=0\nF 1\n3 damage 7 0 9 5 0 9\n3 cancel 7 0 1\n";
    let trace = Trace::parse(text).unwrap();
    let event = Event::Cancel {
        uid: 7,
        source: 0,
        reason: 1,
    };
    assert_eq!(trace.records[1].event, event);
    assert_eq!(trace.to_string(), text);
    for (row, expected) in [
        ("cancel 7 0", "reason: decimal i32"),
        ("cancel 7 0 1 2", "cancel uid source reason extra"),
    ] {
        assert_rejected(row, &text.replace("cancel 7 0 1", row), 5, expected);
    }
}

#[test]
fn a_recovery_row_round_trips_and_names_its_fields() {
    let text = "stage s\nrun seed=0 counter=0\nF 1\n3 recover 7 4294967296 12884901888\n";
    let trace = Trace::parse(text).unwrap();
    let event = Event::Recover {
        uid: 7,
        before: 1 << 32,
        after: 3 << 32,
    };
    assert_eq!(trace.records[0].event, event);
    assert_eq!(trace.to_string(), text);
    for (row, tokens) in [
        ("recover 7 1", "after: decimal i64"),
        ("recover 7 1 2 3", "recover uid before after extra"),
    ] {
        let text = text.replace("recover 7 4294967296 12884901888", row);
        assert_rejected(row, &text, 4, tokens);
    }
}

#[test]
fn buff_and_skill_rows_round_trip_and_name_their_fields() {
    let head = "stage s\nrun seed=0 counter=0\nF 1\n";
    let text = format!("{head}- buff_on 7 1 0 stun\n3 buff_off 7 1\n5 skill 7 171798691840\n");
    let trace = Trace::parse(&text).unwrap();
    let on = Event::BuffOn {
        uid: 7,
        buff: 1,
        source: 0,
        key: "stun".into(),
    };
    let off = Event::BuffOff { uid: 7, buff: 1 };
    let skill = Event::Skill {
        uid: 7,
        sp: 40 << 32,
    };
    assert_eq!(trace.records[0].event, on);
    assert_eq!(trace.records[1].event, off);
    assert_eq!(trace.records[2].event, skill);
    assert_eq!(trace.to_string(), text);
    for (row, tokens) in [
        ("3 buff_on 7 1 0", "key: one non-empty token"),
        ("3 buff_off 7 1 2", "buff_off uid buff extra"),
        ("5 skill 7", "sp: decimal i64"),
        ("5 skill 7 1 2", "skill uid sp extra"),
    ] {
        assert_rejected(row, &format!("{head}{row}\n"), 4, tokens);
    }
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
fn parse_requires_lf_terminated_lines() {
    assert_rejected("empty file", "", 1, "stage");
    assert_rejected("CRLF", &FULL.replace('\n', "\r\n"), 1, "stage");
    assert_rejected(
        "missing final newline",
        FULL.strip_suffix('\n').unwrap(),
        24,
        "followed LF",
    );
    reject_edits(&[("7 allocate", "\n7 allocate", 7, "phase: - 1 9")]);
}

#[test]
fn parse_requires_one_stage_token_then_the_run_line() {
    reject_edits(&[
        ("stage test_01\n", "", 1, "stage"),
        ("stage test_01", "stage ", 1, "stage"),
        ("stage test_01", "stage test 01", 1, "stage"),
        ("stage test_01", "stage test_01\nstage test_01", 2, "seed"),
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
        let expected = assert_rejected(body, &text, 2, field);
        assert!(
            !expected.contains(other),
            "{body}: {expected} should name only {field}"
        );
    }
}

#[test]
fn member_lines_carry_a_skill_level_that_matches_the_skill() {
    let text = |member: &str| {
        let line = format!("counter=23\nmember 7 ant 1 55 0 0 {member}\n");
        FULL.replacen("counter=23\n", &line, 1)
    };
    for (member, skill, level) in [("-1 0", -1, 0), ("0 1", 0, 1), ("2 10", 2, 10)] {
        let mut trace = Trace::parse(&text(member)).unwrap();
        assert_eq!(trace.to_string(), text(member));
        let m = &mut trace.header.input.squad[0];
        assert_eq!((m.skill, m.skill_level), (skill, level));
        m.skill_level = if skill == -1 { 1 } else { 0 };
        let mut out = String::new();
        assert!(std::fmt::write(&mut out, format_args!("{trace}")).is_err());
    }
    // The seven-column header, extra or malformed columns, and levels without a match.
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
        assert_rejected(member, &text(member), 3, "member skill_level");
    }
    let trace = Trace::parse(&text("-1 0 boots 3")).unwrap();
    assert_eq!(trace.to_string(), text("-1 0 boots 3"));
    let module = trace.header.input.squad[0].module.as_ref().unwrap();
    assert_eq!((&*module.id, module.level), ("boots", 3));
}

#[test]
fn parse_requires_increasing_decimal_frames_before_records() {
    reject_edits(&[
        ("F 0\n", "", 3, "frame"),
        ("F 4", "F 04", 5, "frame"),
        ("F 4", "F 4294967296", 5, "frame u32"),
        ("F 5", "F 4", 15, "frame increasing"),
        ("F 5", "F 3", 15, "frame increasing"),
    ]);
}

#[test]
fn parse_reports_an_empty_frame_on_its_own_line() {
    reject_edits(&[("F 4", "F 2\nF 4", 5, "record after F:")]);
    assert_rejected(
        "trailing frame",
        &format!("{FULL}F 7\n"),
        25,
        "record after F:",
    );
}

#[test]
fn parse_reports_the_invalid_record_field_and_allowed_form() {
    reject_edits(&[
        ("7 allocate", "0 allocate", 7, "phase: - 1 9"),
        ("7 allocate", "10 allocate", 7, "phase: - 1 9"),
        ("7 allocate", "07 allocate", 7, "phase: - 1 9"),
        (
            "action 0 2 3 1",
            "action 0 2 3 -1",
            6,
            "action_type: decimal",
        ),
        ("finish 41 3f000001", "finish 41 xyz", 16, "position.x: hex"),
        ("recycle 41", "recycle -1", 20, "uid: decimal"),
        (
            "7 allocate",
            "7 jump",
            7,
            "kind: wave action allocate foot spawn tick finish recycle finish_game",
        ),
        ("allocate 40", "allocate 40 41", 7, "allocate uid extra"),
        ("allocate 40", "allocate 40 ", 7, "allocate uid extra"),
        ("allocate 40", "allocate  40", 7, "uid: decimal"),
        ("allocate 40", "allocate +40", 7, "uid: decimal"),
        ("allocate 40", "allocate 040", 7, "uid: decimal"),
        ("allocate 40", "allocate 4294967296", 7, "uid: decimal u32"),
        (
            "wave 0 start",
            "wave 18446744073709551616 start",
            4,
            "index: decimal usize",
        ),
        ("wave 0 start", "wave 0 START", 4, "start: start release"),
        ("tick 41 -1", "tick 41 -01", 17, "state: decimal i32"),
        ("tick 41 -1", "tick 41 2147483648", 17, "state: decimal i32"),
        ("tick 41 -1 3", "tick 41 -1 -0", 17, "cursor_index: decimal"),
        (
            "finish_game lose",
            "finish_game WIN",
            22,
            "result: win lose",
        ),
        ("lose 0", "lose 2147483648", 22, "life: decimal i32"),
        ("41 ant 2", "41  2", 9, "prefab_key: token"),
        (" 3eaaaaab", "", 8, "offset.y: 8"),
        ("3eaaaaab", "3eaaaaaB", 8, "offset.y: lower-case hex"),
        ("3eaaaaab", "3eaaaaa", 8, "offset.y: 8"),
        ("3eaaaaab", "03eaaaaab", 8, "offset.y: 8"),
        ("1,1,1,1,0", "1,1,1,1", 9, "counts: five"),
        ("1,1,1,1,0", "1,1,1,1,0,0", 9, "counts: five"),
        ("1,1,1,1,0", "1,1,4294967296,1,0", 9, "counts: unsigned"),
    ]);
}

fn against_full(expected: &str) -> Option<Difference> {
    let expected = Trace::parse(expected).unwrap_or_else(|e| panic!("{e}\n{expected}"));
    compare(&expected.records, &Trace::parse(FULL).unwrap().records)
}

fn tick(
    ordinal: usize,
    frame: u32,
    uid: u32,
    field: &'static str,
) -> impl Fn(&str, &str) -> Difference {
    move |expected, actual| Difference {
        ordinal,
        frame,
        phase: Some(Phase::ObjectFixedUpdate),
        kind: Kind::Tick,
        uid: Some(uid),
        field,
        expected: expected.into(),
        actual: actual.into(),
    }
}

#[test]
fn compare_finds_no_difference_between_equal_records() {
    assert_eq!(against_full(FULL), None);
}

#[test]
fn compare_locates_a_changed_raw_bit() {
    let difference = against_full(&FULL.replace("3f800000", "3f800001")).unwrap();
    assert_eq!(
        difference,
        tick(13, 5, 42, "position.x")("3f800001", "3f800000")
    );
    assert_eq!(
        difference.to_string(),
        "record 13 F5 phase 3 tick uid 42: position.x expected 3f800001, actual 3f800000"
    );
}

const LAST: &str = "3 tick 42 -1 5 3f800001 00000000 00000000 00000000";

#[test]
fn compare_reports_a_missing_record_as_absent() {
    let extra = format!("{FULL}{LAST}\n");
    assert_eq!(
        against_full(&extra),
        Some(tick(19, 6, 42, "record")(LAST, "absent"))
    );
}

#[test]
fn compare_reports_an_extra_record_as_absent() {
    let short = FULL.strip_suffix(&format!("{LAST}\n")).unwrap();
    assert_eq!(
        against_full(short),
        Some(tick(18, 6, 42, "record")("absent", LAST))
    );
}

#[test]
fn compare_reports_a_reordered_same_phase_record_at_its_first_position() {
    let first = "3 tick 42 1 4 3f800000 00000000 beaaaaab 80000000\n";
    let second = "3 tick 43 1 7 40400000 3f000000 7fc00001 3dcccccd\n";
    let swapped = FULL.replace(&format!("{first}{second}"), &format!("{second}{first}"));
    assert_eq!(
        against_full(&swapped),
        Some(tick(13, 5, 43, "uid")("43", "42"))
    );
}

#[test]
fn compare_reports_a_wrong_phase() {
    assert_eq!(
        against_full(&FULL.replace("7 allocate", "3 allocate")),
        Some(Difference {
            ordinal: 3,
            frame: 4,
            phase: Some(Phase::ObjectFixedUpdate),
            kind: Kind::Allocate,
            uid: Some(40),
            field: "phase",
            expected: "3".into(),
            actual: "7".into(),
        })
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
        let difference = against_full(&FULL.replace(from, to));
        assert_eq!(difference.map(|d| d.field), Some(field), "{from} -> {to}");
    }
}

#[test]
fn compare_reports_the_differing_pair_ordinal_and_wire_values() {
    for (from, to, ordinal, field, expected, actual) in [
        ("F 6", "F 7", 16, "frame", "7", "6"),
        (
            "beaaaaab 80000000",
            "beaaaaab 80000001",
            13,
            "velocity.y",
            "80000001",
            "80000000",
        ),
        ("tick 42 1 4", "tick 42 3 4", 13, "state", "3", "1"),
        (
            "finish_game lose",
            "finish_game win",
            16,
            "result",
            "win",
            "lose",
        ),
        (
            "7 allocate 40",
            "7 recycle 40 0,0,0,0,0",
            3,
            "kind",
            "recycle",
            "allocate",
        ),
    ] {
        let d = against_full(&FULL.replace(from, to))
            .unwrap_or_else(|| panic!("{field}: no difference"));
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
        let d = against_full(&FULL.replace(from, to))
            .unwrap_or_else(|| panic!("{field}: no difference"));
        assert_eq!(
            (d.field, d.expected.as_str(), d.actual.as_str()),
            (field, expected, actual),
            "{field}"
        );
    }
}

#[test]
fn compare_reports_the_first_difference_in_record_order() {
    let expected = FULL
        .replace("tick 42 1 4", "tick 42 1 5")
        .replace("0,3,3,1,1 1", "0,3,3,1,1 2");
    let d = against_full(&expected).unwrap();
    assert_eq!((d.ordinal, d.field), (11, "life"));
}
