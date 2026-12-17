use arknights_sim::engine::{Fp, LegacyRandom};

const FIRST: i32 = 1_976_681_210;
const SECOND: i32 = 551_155_468;
const ONE: i64 = 1 << 32;

#[test]
fn next_matches_native_sequences_for_signed_seeds() {
    // Constructor 0x9816508, Sample 0x9816734, Next 0x98167C4.
    let zero = [FIRST, SECOND, 2145952487, 324791282, 261666074, 1334032169];
    let unit = [
        787814235, 446536433, 2047446447, 542114668, 1948695961, 780511039,
    ];
    let mut minimum = unit;
    minimum[2] = 2047446431;
    for (seed, expected) in [(0, zero), (1, unit), (-1, unit), (i32::MIN, minimum)] {
        let mut rng = LegacyRandom::new(seed);
        assert_eq!(std::array::from_fn(|_| rng.next()), expected, "seed {seed}");
    }
}

#[test]
fn next_preserves_the_sequence_across_both_index_wraps() {
    // Sample 0x9816734, initial indices 0xA14D0E8.
    let mut rng = LegacyRandom::new(0);
    for draw in 1..=56 {
        let value = rng.next();
        match draw {
            32 => assert_eq!(value, 126_354_886),
            56 => assert_eq!(value, 1_850_326_324),
            _ => {}
        }
    }
}

fn assert_rejected_without_draw(call: impl FnOnce(&mut LegacyRandom) -> i32, expected: &str) {
    let mut rng = LegacyRandom::new(0);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(&mut rng)))
        .expect_err("invalid bounds must panic");
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .expect("expected a panic message");
    assert!(
        message.contains(expected),
        "expected {expected:?} in {message:?}"
    );
    assert_eq!(rng.next(), FIRST);
}

#[test]
fn next_max_rejects_negative_bounds() {
    // RVAs 0x9816828, 0x98168B8
    assert_rejected_without_draw(|rng| rng.next_max(-1), "max_value must be >= 0");
}

#[test]
fn next_max_consumes_one_draw_even_for_zero_and_one() {
    // RVA 0x9816820
    for (max, expected) in [(0, 0), (1, 0), (10, 9)] {
        let mut rng = LegacyRandom::new(0);
        assert_eq!(rng.next_max(max), expected, "max {max}");
        assert_eq!(rng.next(), SECOND, "max {max}");
    }
}

#[test]
fn range_int_rejects_reversed_bounds() {
    // RVAs 0x98168DC–0x98168EC, 0x9816978
    assert_rejected_without_draw(|rng| rng.range_int(5, 4), "max must be >= min");
}

#[test]
fn range_int_skips_draws_only_for_unsigned_widths_below_two() {
    // RVA 0x98168DC–0x9816938
    for (min, max, expected, following) in [
        (5, 5, 5, FIRST),
        (5, 6, 5, FIRST),
        (5, 7, 6, SECOND),
        (-5, 5, 4, SECOND),
        (i32::MIN, i32::MAX, 1_805_878_772, SECOND),
    ] {
        let mut rng = LegacyRandom::new(0);
        assert_eq!(rng.range_int(min, max), expected, "{min}..{max}");
        assert_eq!(rng.next(), following, "{min}..{max}");
    }
}

#[test]
fn value_rounds_one_sample_to_f32() {
    let mut rng = LegacyRandom::new(0);
    assert_eq!(rng.value().to_bits(), 0x3F6B_A386, "0x3B3890C");
    assert_eq!(rng.next(), SECOND);
}

#[test]
fn range_float_rounds_before_addition_and_draws_for_equal_bounds() {
    // RVA 0x3B389F8–0x3B38A0C
    for (min, max, bits) in [
        (-3.0, 0.0, 0xBE74_55C0),
        (0.0, -3.0, 0xC030_BAA4),
        (5.0, 5.0, 5.0_f32.to_bits()),
    ] {
        let mut rng = LegacyRandom::new(0);
        assert_eq!(rng.range_float(min, max).to_bits(), bits, "{min}..{max}");
        assert_eq!(rng.next(), SECOND);
    }
}

#[test]
fn range_fp_interpolates_in_fp_using_one_f32_draw() {
    // RVA 0x3B38AE4–0x3B38B34
    for (min, max, raw) in [
        (0, ONE, 3_953_362_432),
        (ONE, 0, 341_604_864),
        (1, ONE + 2, 3_953_362_433),
        (7, 7, 7),
    ] {
        let mut rng = LegacyRandom::new(0);
        let result = rng.range_fp(Fp::from_raw(min), Fp::from_raw(max));
        assert_eq!(result.raw_value(), raw, "{min}..{max}");
        assert_eq!(rng.next(), SECOND);
    }
}

#[test]
fn clone_preserves_the_partially_consumed_stream_across_mixed_draws() {
    let mut rng = LegacyRandom::new(0);
    assert_eq!(rng.next(), FIRST);
    let mut copy = rng.clone();
    let mixed = |r: &mut LegacyRandom| {
        (
            r.next(),
            r.next_max(10),
            r.range_int(-5, 5),
            r.value().to_bits(),
            r.range_float(-3.0, 0.0).to_bits(),
            r.range_fp(Fp::from_raw(1), Fp::from_raw(ONE + 2))
                .raw_value(),
        )
    };
    for round in 1..=10 {
        assert_eq!(mixed(&mut rng), mixed(&mut copy), "round {round}");
    }
}
