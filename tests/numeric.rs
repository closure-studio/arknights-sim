use arknights_sim::{engine::round4, stage::GridPosition};

#[test]
fn round4_matches_binary32_examples() {
    for (input, expected) in [
        (0x404fb8bb, 0x404fb98c),
        (0x3ab0f27c, 0x3ab78034),
        (0x40ffff97, 0x40ffff2e),
        (0xb851b717, 0x80000000),
        (0x414587e7, 0x414587fd),
        (0x3d000000, 0x3cff9724),
        (0x3dc00000, 0x3dc01a37),
        (0x80000000, 0x00000000),
    ] {
        assert_eq!(
            round4(f32::from_bits(input)).to_bits(),
            expected,
            "{input:08x}"
        );
    }
}

#[test]
fn round4_preserves_large_and_nonfinite_bits() {
    for x in [
        1e16_f32,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::from_bits(0xffc01234),
    ] {
        assert_eq!(round4(x).to_bits(), x.to_bits(), "{x:?}");
    }
}

#[test]
fn grid_rounds_y_to_row_and_x_to_column_with_even_ties() {
    for ((x, y), (row, col)) in [
        ((0.5, 1.5), (2, 0)),
        ((2.5, 6.5), (6, 2)),
        ((-0.5, -1.5), (-2, 0)),
        ((7.9956, 2.4999), (2, 8)),
        ((f32::INFINITY, f32::NAN), (0, i32::MIN)),
    ] {
        assert_eq!(
            GridPosition::from_vector_position(x, y),
            GridPosition { row, col },
            "({x}, {y})"
        );
    }
}
