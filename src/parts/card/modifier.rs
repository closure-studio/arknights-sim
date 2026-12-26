//! Deck.CardBuffModifier: the factory (26EA2A8) creates each slot from the keys on one board.
use crate::engine::Fp;
use crate::entity::card::{Card, CardBuff};

struct Times {
    period: Fp,
    remaining: Fp,
    coefficient: Fp,
}

type Pass = fn(&CardBuff, &mut Card, &mut Times);
// Slot order is cost, period, remaining time, misc. An empty step does not visit the board.
const CARD_MODIFIERS: &[(&str, [Option<Pass>; 3])] = &[
    ("RuntimeCostModifier", [Some(cost), None, None]),
    (
        "RuntimeRespawnTimeModifier",
        [Some(period), Some(scale_period), Some(bound_period)],
    ),
    (
        "RemainingRespawnTimeModifier",
        [Some(remaining), Some(scale_remaining), None],
    ),
    ("MiscSettingModifier", [Some(settings), None, None]),
];

fn cost(item: &CardBuff, card: &mut Card, _: &mut Times) {
    let b = &item.board;
    card.delta += b.int("value").unwrap_or(0);
    card.scale = card.scale * Fp::from_float(b.number("cost_scale").unwrap_or(1.));
    card.cap_offset =
        card.cap_offset + Fp::from_float(b.number("multiplier_max_offset").unwrap_or(0.));
}
fn period(item: &CardBuff, card: &mut Card, t: &mut Times) {
    let b = &item.board;
    card.add_count &= !b.has("not_add_respawn_cost_cnt");
    card.disabled |= b.has("respawn_disabled");
    card.stopped |= b.has("respawn_stopped");
    let Some(value) = b.number("respawn_time").map(Fp::from_float) else {
        return;
    };
    if b.truth("is_override_respawn_time") == Some(true) {
        t.period = value;
    } else if !item.ratio {
        t.period = t.period + value;
    }
}
fn scale_period(item: &CardBuff, _: &mut Card, t: &mut Times) {
    if !item.ratio {
        return;
    }
    if let Some(value) = item.board.number("respawn_time").map(Fp::from_float) {
        t.period = t.period
            * if value < Fp::default() {
                Fp::from(1) + value
            } else {
                value
            };
    }
}
fn bound_period(item: &CardBuff, _: &mut Card, t: &mut Times) {
    let b = &item.board;
    if let Some(max) = b.number("max_respawn_time").filter(|&n| n >= 0.) {
        let min = b.number("min_respawn_time").unwrap_or(0.);
        t.period = Fp::from_float(t.period.as_float().max(min).min(max));
    }
}
fn remaining(item: &CardBuff, _: &mut Card, t: &mut Times) {
    let b = &item.board;
    if !item.ratio {
        t.remaining =
            t.remaining - Fp::from_float(b.number("remaining_respawn_time").unwrap_or(0.));
    }
    t.coefficient = t.coefficient + Fp::from_float(b.number("respawn_time_max_mult").unwrap_or(0.));
}
fn scale_remaining(item: &CardBuff, _: &mut Card, t: &mut Times) {
    if !item.ratio {
        return;
    }
    if let Some(value) = item.board.number("remaining_respawn_time") {
        t.remaining = t.remaining * Fp::from_float(value);
    }
}
fn settings(item: &CardBuff, card: &mut Card, _: &mut Times) {
    let on = |key| item.board.truth(key) == Some(true);
    let bits = |key| item.board.int(key).unwrap_or(0);
    card.ignore_limit |= on("dont_occupy_max_deploy_cnt");
    card.ignore_respawning |= on("ignore_respawning_state");
    card.invalid |= on("not_valid_to_build");
    let condition = &mut card.condition;
    if on("dont_occupy_deploy_cnt") {
        condition.occupy = 0;
    }
    condition.buildable |= bits("buildable_type");
    condition.advanced |= bits("advanced_buildable_mask");
    condition.ignore_types |= bits("ignore_buildable_type_tile_types");
    condition.dynamic_mask |= bits("dynamic_build_condition_mask");
    condition.needs_target |= on("exclude_no_target_tile");
    condition.forbid_walk |= on("exclude_occupied_by_walk_enemy");
    condition.allow_walk_in_host |= on("allow_walk_enemy_in_host_range");
    if on("check_manually_buildable_type") {
        *condition.manual_type.get_or_insert(0) |= bits("manually_buildable_type");
    }
}

/// 278F594–F850. A late override must still precede the very first ratio.
pub(crate) fn apply(card: &mut Card, buffs: &[CardBuff]) {
    let zero = Fp::default();
    let mut t = Times {
        period: Fp::from(
            card.snapshot
                .int(crate::entity::Attribute::RespawnTime)
                .max(0),
        ),
        remaining: card.remaining.unwrap_or_default(),
        coefficient: zero,
    };
    card.advance = buffs.iter().fold(0, |mask, buff| mask | buff.advance);
    card.delta = 0;
    card.scale = Fp::from(1);
    card.cap_offset = zero;
    card.condition.clone_from(&card.base);
    card.add_count = true;
    card.stopped = false;
    card.disabled = false;
    card.ignore_respawning = false;
    card.invalid = false;
    card.ignore_limit = false;
    for i in 0..3 {
        for buff in buffs {
            for (_, steps) in CARD_MODIFIERS {
                if let Some(step) = steps[i] {
                    step(buff, card, &mut t);
                }
            }
        }
    }
    card.period = t.period.max(zero);
    if card
        .remaining
        .is_some_and(|old| !old.near(t.remaining) || t.coefficient != zero)
    {
        card.remaining =
            Some((t.remaining - card.period * t.coefficient).clamp(zero, card.timer_period));
    }
}
