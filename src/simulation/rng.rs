// SplitMix64. Draw once per hit with nonzero crit probability.
pub(crate) fn roll(rng: &mut u64) -> u16 {
    *rng = rng.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *rng;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    (((z ^ (z >> 31)) as u128 * 10000) >> 64) as u16
}
