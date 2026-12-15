use crate::{Operator, simulation::rng::roll};
pub(super) fn physical(op: &Operator, defense: i32, rng: &mut u64) -> i32 {
    let atk = if op.crit_bps > 0 && roll(rng) < op.crit_bps {
        op.attack.saturating_mul(2)
    } else {
        op.attack
    };

    atk.saturating_sub(defense).max((atk / 20).max(1))
}
