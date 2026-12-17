use arknights_sim::engine::Fp;

const ONE: i64 = 4_294_967_296;
const MAX_FINITE: i64 = 9_223_372_036_854_775_806;
const RAW_PATTERNS: [i64; 5] = [i64::MIN, -1, 0, 1, i64::MAX];

#[test]
fn raw_bits_round_trip_and_compare_equal_to_themselves() {
    for raw in RAW_PATTERNS {
        let value = Fp::from_raw(raw);
        assert_eq!(value.raw_value(), raw, "0x99EDAF8 / 0x99F0CC0");
        assert_eq!(value, Fp::from_raw(raw), "0x99EEC70");
    }
}

#[test]
fn ordering_uses_signed_raw_values() {
    for pair in RAW_PATTERNS.windows(2) {
        assert!(Fp::from_raw(pair[0]) < Fp::from_raw(pair[1]), "0x99EEC94");
    }
}

#[test]
fn integer_conversion_shifts_left_by_32_bits() {
    // RVA 0x99EF0A4
    assert_eq!(Fp::from(-2).raw_value(), -8_589_934_592);
    assert_eq!(Fp::from(i32::MIN).raw_value(), i64::MIN);
}

#[test]
fn float_conversion_truncates_toward_zero() {
    // RVA 0x99EFD88
    assert_eq!(Fp::from_float(0.1).raw_value(), 429_496_736);
    assert_eq!(Fp::from_float(f32::from_bits(0xAFC0_0000)).raw_value(), -1);
    assert_eq!(Fp::from_float(-1.25).raw_value(), -5_368_709_120);
}

#[test]
fn float_conversion_distinguishes_finite_overflow_from_infinity() {
    // RVAs 0x99EDD40–0x99EDD60 and 0x99EFD88
    for (input, expected) in [
        (f32::NAN, 0),
        (2_147_483_648.0, i64::MAX),
        (f32::MAX, i64::MIN),
        (f32::INFINITY, i64::MIN),
        (f32::NEG_INFINITY, i64::MIN),
    ] {
        assert_eq!(Fp::from_float(input).raw_value(), expected, "{input:?}");
    }
}

#[test]
fn as_int_floors_negative_fractions() {
    // RVA 0x99EDC88
    assert_eq!(Fp::from_float(-1.25).as_int(), -2);
    assert_eq!(Fp::from_raw(-1).as_int(), -1);
}

#[test]
fn as_float_rounds_to_nearest_even() {
    // RVAs 0x99EDBB4–0x99EDBC4
    for (raw, bits) in [
        (1, 0x2F80_0000),
        (ONE + 256, 0x3F80_0000),
        (ONE + 257, 0x3F80_0001),
        (ONE + 768, 0x3F80_0002),
    ] {
        assert_eq!(Fp::from_raw(raw).as_float().to_bits(), bits, "raw={raw}");
    }
}

#[test]
fn addition_and_subtraction_wrap_at_raw_limits() {
    let unit = Fp::from_raw(1);
    assert_eq!(
        (Fp::from_raw(i64::MAX) + unit).raw_value(),
        i64::MIN,
        "0x99EDE6C"
    );
    assert_eq!(
        (Fp::from_raw(i64::MIN) - unit).raw_value(),
        i64::MAX,
        "0x99EDF04"
    );
}

#[test]
fn multiplication_floors_negative_products_and_wraps_overflow() {
    // RVAs 0x99EDFB8–0x99EDFDC
    let half = Fp::from_raw(ONE / 2);
    let two = Fp::from_raw(2 * ONE);
    assert_eq!((Fp::from_raw(-1) * half).raw_value(), -1);
    assert_eq!((Fp::from_raw(i64::MAX) * two).raw_value(), -2);
}

#[test]
fn negation_flips_sign_except_at_raw_minimum() {
    // RVA 0x99EEC00–0x99EEC70
    assert_eq!((-Fp::from_raw(1)).raw_value(), -1);
    assert_eq!((-Fp::from_raw(-1)).raw_value(), 1);
    assert_eq!((-Fp::from_raw(0)).raw_value(), 0);
    assert_eq!((-Fp::from_raw(i64::MIN)).raw_value(), MAX_FINITE);
}

#[test]
fn division_rounds_to_nearest_with_ties_away_from_zero() {
    // RVAs 0x99EE1A0–0x99EE1B0
    let three = Fp::from_raw(3 * ONE);
    let two = Fp::from_raw(2 * ONE);
    assert_eq!((Fp::from_raw(ONE) / three).raw_value(), 1_431_655_765);
    assert_eq!((two / three).raw_value(), 2_863_311_531);
    assert_eq!((Fp::from_raw(1) / two).raw_value(), 1);
    assert_eq!((Fp::from_raw(-1) / two).raw_value(), -1);

    // Both signs contribute at RVAs 0x99EE1A8–0x99EE1B0.
    let negative_two = Fp::from_raw(-2 * ONE);
    assert_eq!((Fp::from_raw(1) / negative_two).raw_value(), -1);
    assert_eq!((Fp::from_raw(-1) / negative_two).raw_value(), 1);
}

#[test]
fn division_by_zero_returns_negative_one() {
    // RVA 0x99EE1C8
    for raw in [0, ONE, -ONE] {
        let result = Fp::from_raw(raw) / Fp::from_raw(0);
        assert_eq!(result.raw_value(), -ONE, "raw={raw}");
    }
}

#[test]
fn division_clamps_digit_overflow_but_preserves_raw_maximum_over_one() {
    // RVAs 0x99EE174–0x99EE17C and 0x99EE1EC–0x99EE1F8
    let unit = Fp::from_raw(1);
    assert_eq!((Fp::from_raw(ONE) / unit).raw_value(), MAX_FINITE);
    assert_eq!((Fp::from_raw(-ONE) / unit).raw_value(), -MAX_FINITE);

    // RVAs 0x99EE1A0–0x99EE1B0
    let result = Fp::from_raw(i64::MAX) / Fp::from_raw(ONE);
    assert_eq!(result.raw_value(), i64::MAX);
}
