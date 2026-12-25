use arknights_sim::engine::{Fp, LegacyRandom, PrdCounter, PrdKey};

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

/// How many numbers `call` takes from the stream.
fn draws<R>(call: impl FnOnce(&mut LegacyRandom) -> R) -> (R, usize) {
    let mut rng = LegacyRandom::new(0);
    let mut plain = LegacyRandom::new(0);
    let result = call(&mut rng);
    let next = rng.next();
    let taken = (0..32).position(|_| plain.next() == next);
    (result, taken.expect("no call here takes 32 draws"))
}

/// Dice 3B38E30. The first value of seed 0 is 0.9204..., `FIRST` of 2^31 - 1.
#[test]
fn a_dice_draws_for_every_chance_above_the_tolerance() {
    let (value, _) = draws(|rng| rng.value());
    for (chance, hit, taken) in [
        (-1., false, 0),
        (0., false, 0),
        (1e-5, false, 0),
        (2e-5, false, 1),
        (value - 2e-5, false, 1),
        (value - 0.5e-5, true, 1),
        (1., true, 1),
        (2., true, 1),
    ] {
        let (dice, count) = draws(|rng| rng.dice(chance));
        assert_eq!((dice.hit, count), (hit, taken), "{chance}");
        assert_eq!(dice.drawn, (taken == 1).then_some(value), "{chance}");
    }
}

/// DicePRD 3B38FA8.
#[test]
fn a_pseudo_random_dice_counts_the_failures_in_a_row_of_each_key() {
    let key = |p1| PrdKey {
        category: 1,
        p1,
        p2: 0,
    };
    let mut counter = PrdCounter::default();
    let mut rng = LegacyRandom::new(0);
    let mut roll = |p1, base, most| {
        let dice = rng.dice_prd(&mut counter, key(p1), base, most);
        (dice.hit, dice.drawn.is_some())
    };
    // Without any chance the third try hits all the same, and draws nothing. Then it starts again.
    for _ in 0..2 {
        assert_eq!(
            [(); 3].map(|()| roll(1, 0., 3)),
            [(false, false), (false, false), (true, false)]
        );
    }
    // The draws are 0.920, 0.257 and 0.999: a chance of 0.13 fails, and hits at twice that. The other
    // key and the lost count do not add to it.
    assert_eq!(roll(2, 0.13, -1), (false, true));
    assert_eq!(roll(2, 0.13, -1), (true, true));
    assert_eq!(roll(2, 0.13, -1), (false, true));
}

/// The table of draws: 3B38B38, 68E4C20, 68E6788, 68E4118, 68E4528.
#[test]
fn every_way_to_choose_takes_its_own_number_of_draws() {
    let (first, second) = (0.920_463_9, 0.256_651_5);
    let ((x, y), count) = draws(|rng| rng.vector2((1., 2.)));
    assert_eq!(count, 2);
    assert!((x - (2. * first - 1.)).abs() < 1e-5 && (y - (4. * second - 2.)).abs() < 1e-5);
    assert_eq!(draws(|rng| rng.vector2((0., 0.))), ((0., 0.), 2));

    assert_eq!(draws(|rng| rng.uniform::<u8>(&[]).copied()), (None, 0));
    assert_eq!(draws(|rng| rng.uniform(&[7]).copied()), (Some(7), 0));
    assert_eq!(draws(|rng| rng.uniform(&[7, 8]).copied()), (Some(8), 1));

    let weighted = |weights: &[f32]| draws(|rng| rng.uniform_with_weight(weights));
    assert_eq!(weighted(&[]), (None, 0));
    assert_eq!(weighted(&[3.]), (Some(0), 1));
    // 0.92 of the whole weight.
    assert_eq!(weighted(&[93., 7.]), (Some(0), 1));
    assert_eq!(weighted(&[92., 8.]), (Some(1), 1));

    for (count, taken) in [(0, 0), (1, 1), (2, 2), (3, 2), (9, 2)] {
        let mut items = [0, 1, 2];
        assert_eq!(
            draws(|rng| rng.shuffle(&mut items, count)).1,
            taken,
            "{count}"
        );
        items.sort_unstable();
        assert_eq!(items, [0, 1, 2]);
    }
    let mut items = ['a', 'b', 'c'];
    LegacyRandom::new(0).shuffle(&mut items, 2);
    assert_eq!(items, ['c', 'b', 'a']);

    // 0.92, 0.51 and 1.00; equal ones stay as they are.
    let sorted = |weights: &[f32]| draws(|rng| rng.sort_by_weight(weights));
    assert_eq!(sorted(&[1., 2., 1.]), (vec![2, 0, 1], 3));
    assert_eq!(sorted(&[0., 0., 0.]), (vec![0, 1, 2], 3));
}
