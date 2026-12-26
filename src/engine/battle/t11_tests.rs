//! Deck, placement and operation witnesses. The native countdown uses raw fixed time.
use super::side_tests::{advance_until, load, start};
use super::*;
use crate::entity::{Attribute, BattleSide, card::CardState};
use crate::stage::GridPosition;
use PlayerSide::Default as LOCAL;

const ROAD: GridPosition = GridPosition { row: 3, col: 5 };
const WALL: GridPosition = GridPosition { row: 4, col: 5 };
const D: Fp = Fp::from_raw(143165440);
fn two() -> Run {
    load(
        &[("char_284_spot", ROAD), ("char_503_rang", WALL)],
        &[],
        BattleSide::Enemy,
    )
}

// D62: the old player.rs kept input order. 27850A0, 2785638, 2D91A88, 2D94920.
#[test]
fn real_previews_then_price_order_without_renumbering() {
    let b = start(two());
    assert_eq!(b.global_counter(), 4);
    assert_eq!(b.operators().count(), 0);
    assert_eq!(
        b.hand(LOCAL)
            .map(|c| b.card_data(c).member.card)
            .collect::<Vec<_>>(),
        [2, 1]
    );
    assert_eq!(b.find_card(LOCAL, 1).unwrap().slot, 0);
}

// D61: fixed twice the base on later deployments before T11; 278CB78 floors twice.
#[test]
fn price_uses_raw_override_before_both_floors() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 2).unwrap();
    assert_eq!(b.card_cost(c), 7);
    b.card_mut(c).finishes = 1;
    b.card_mut(c).scale = Fp::from_float(0.7);
    assert_eq!(b.card_cost(c), 6);
    b.card_mut(c).delta = 2;
    assert_eq!(b.card_cost(c), 8);
    b.card_mut(c).scale = Fp::from(1);
    b.card_mut(c).delta = 0;
    b.running_game()
        .player_mut(LOCAL)
        .deck
        .overrides
        .insert(2, (12, 0));
    assert_eq!(b.card_cost(c), 18);
    assert_eq!(b.card(c).snapshot.int(Attribute::Cost), 7);
    b.card_mut(c).delta = 83;
    assert_eq!(b.card_cost(c), 99);
    b.card_mut(c).delta = -19;
    assert_eq!(b.card_cost(c), 0);
}

// 27897A0, 2789840. A near-zero time is not zero, nor does it mean ready.
#[test]
fn countdown_keeps_the_last_raw_remainder() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    for (period, ticks, left) in [(Fp::from(1), 30, 4096), (Fp::from(66), 1980, 270336)] {
        let card = b.card_mut(c);
        card.remaining = Some(period);
        card.state = CardState::Respawning;
        assert!(b.in_hand(c));
        assert!(!b.available_card(c));
        for _ in 0..ticks {
            b.update_deck(LOCAL, D);
        }
        assert_eq!(b.card(c).remaining, Some(Fp::from_raw(left)));
        assert_eq!(b.card(c).state, CardState::Respawning);
        b.update_deck(LOCAL, D);
        assert_eq!(b.card(c).state, CardState::Ready);
    }
}

// 270BCC8, 2B608AC: a live request retains an instance pointer rather than a slot.
#[test]
fn live_spawn_and_withdraw_are_consumed_once() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 2).unwrap();
    assert!(b.player_op_spawn(2, WALL, 2));
    assert!(b.operators().next().is_none());
    advance_until(&mut b, |b| b.operators().next().is_some());
    let id = b.operators().next().unwrap().0;
    assert_eq!(b.card(c).state, CardState::Using);
    assert!(b.player_op_withdraw(id));
    advance_until(&mut b, |b| b.operators().next().is_none());
    assert_eq!(b.card(c).state, CardState::Respawning);
    assert_eq!(b.card(c).finishes, 1);
    let left = b.card(c).remaining;
    b.recycle_card(c);
    assert_eq!((b.card(c).finishes, b.card(c).remaining), (1, left));
    assert_eq!(b.card_cost(c), 10);
}

fn buff(key: &str, values: &[(&str, f32)], ratio: bool) -> crate::entity::card::CardBuff {
    use crate::{
        engine::{BlackboardValue, ObjectPtr},
        entity::card::{CardBuff, Lifetime},
    };
    CardBuff {
        key: key.into(),
        board: values
            .iter()
            .map(|&(key, v)| (key.to_string(), BlackboardValue::Number(v)))
            .collect(),
        ratio,
        owner: ObjectPtr::NULL,
        uid: None,
        source: None,
        life: Lifetime::Permanent,
    }
}

// 2799528–976C: the late absolute override precedes the ratio and the final bound.
#[test]
fn period_and_remaining_use_distinct_passes() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let card = b.card_mut(c);
    card.remaining = Some(Fp::from(20));
    card.timer_period = Fp::from(70);
    card.buffs = vec![
        buff(
            "ratio",
            &[
                ("respawn_time", 0.5),
                ("remaining_respawn_time", 0.5),
                ("max_respawn_time", 12.),
            ],
            true,
        ),
        buff(
            "override",
            &[
                ("respawn_time", 30.),
                ("is_override_respawn_time", 1.),
                ("remaining_respawn_time", 4.),
            ],
            false,
        ),
        buff(
            "add",
            &[("respawn_time", 2.), ("respawn_time_max_mult", 0.25)],
            false,
        ),
    ];
    b.recompute_card(c);
    assert_eq!(
        (b.card(c).period, b.card(c).remaining),
        (Fp::from(12), Some(Fp::from(5)))
    );
    b.card_mut(c).buffs.clear();
    b.add_card_buff(
        c,
        buff(
            "epsilon",
            &[("remaining_respawn_time", Fp::from_raw(1).as_float())],
            false,
        ),
    );
    assert_eq!(b.card(c).remaining, Some(Fp::from(5)));
    b.card_mut(c).state = CardState::Respawning;
    b.add_card_buff(c, buff("stop", &[("respawn_stopped", 0.)], false));
    b.update_deck(LOCAL, D);
    assert_eq!(b.card(c).remaining, Some(Fp::from(5)));
    b.add_card_buff(c, buff("disable", &[("respawn_disabled", 0.)], false));
    b.update_deck(LOCAL, D);
    assert_eq!(b.card(c).remaining, None);
    assert!(!b.available_card(c));
}

// 2788720: the deck-wide key must not clear the other player's copy.
#[test]
fn all_next_lifetime_and_post_cost_belong_to_one_side() {
    use PlayerSide::{SideA, SideB};
    let mut r = two();
    r.current = SideA;
    let mut mirror = r.squad[1].clone();
    mirror.side = SideB;
    r.squad.push(mirror);
    let mut b = start(r);
    let a = b.find_card(SideA, 1).unwrap();
    let a2 = b.find_card(LOCAL, 2).unwrap();
    let other = b.find_card(SideB, 2).unwrap();
    assert_eq!(b.active_sides().collect::<Vec<_>>(), [SideA, SideB]);
    for c in [a, a2, other] {
        let mut g = buff("fang2", &[("value", 1.)], false);
        g.life = crate::entity::card::Lifetime::AllNext;
        b.add_card_buff(c, g);
    }
    b.consume_card_buffs(other);
    assert_eq!((b.card_cost(a2), b.card_cost(other)), (8, 7));
    b.consume_card_buffs(a);
    assert_eq!(b.card_cost(a2), 7);
    b.card_mut(other).post_delta = -4;
    b.card_mut(other).post_min = 3;
    b.set_side_cost(SideB, 5);
    assert_eq!(b.post_delta(other, None, 0, true), -2);
    assert_eq!(b.game().unwrap().player(SideB).cost, 3);
    assert_eq!(b.post_delta(other, None, 0, true), -4);
    assert_eq!(b.post_delta(other, None, 0, true), 0);
    assert_eq!(b.game().unwrap().cost(), 99);
}

// 279D080/279D628. No exported token root: use the card service on the two ordinary combat graphs.
fn linked(policy: crate::entity::card::Policy) -> Run {
    use crate::entity::card::TokenData;
    let mut r = two();
    r.squad[0].linked = 2;
    let d = &mut r.squad[1];
    d.linked = 1;
    d.token = Some(TokenData {
        policy,
        side: BattleSide::Ally,
        infinite: false,
        recharge_once: false,
        hidden: false,
        ignore_excluded: false,
        initial: 8,
        rally: false,
        hide_tile: false,
        category: 1,
        rewrite: false,
        sync_sp: false,
        resource: false,
        trap: false,
        static_block: false,
    });
    d.panel.set(Attribute::MaxDeckStackCnt, Fp::from(9));
    d.panel.set(Attribute::MaxDeployCount, Fp::from(10));
    d.panel.set(Attribute::RespawnTime, Fp::from(5));
    r
}
#[test]
fn linked_stock_is_neither_occupancy_nor_cooldown() {
    use crate::entity::card::Policy;
    let mut b = start(linked(Policy::Default));
    let h = b.find_card(LOCAL, 1).unwrap();
    let t = b.find_card(LOCAL, 2).unwrap();
    assert!(!b.in_hand(t));
    b.draw(h, false, false, true);
    assert!(b.available_card(t));
    assert_eq!((b.card(t).max_deploy, b.card(t).max_stack), (10, 10));
    b.draw(t, false, false, true);
    assert_eq!(
        (b.card(t).stock, b.card(t).state, b.card(t).remaining),
        (7, CardState::Respawning, Some(Fp::from(5)))
    );
    assert!(b.recharge(t, 5, false, false, None));
    assert_eq!(b.card(t).stock, 10);
    b.card_mut(t).deployed = 10;
    assert!(b.max_deployed(t));
    b.add_card_buff(
        t,
        buff("free", &[("dont_occupy_max_deploy_cnt", 1.)], false),
    );
    assert!(!b.max_deployed(t));
    b.recycle_card(t);
    assert_eq!(b.card(t).deployed, 10);
    b.recycle_card(h);
    assert!(!b.in_hand(t));
}
#[test]
fn queued_draw_keeps_the_running_timer_and_consumes_one_at_a_time() {
    let mut b = start(linked(crate::entity::card::Policy::Queued));
    let c = b.find_card(LOCAL, 2).unwrap();
    let card = b.card_mut(c);
    card.stock = 3;
    card.queued = 1;
    card.state = CardState::Queuing;
    card.remaining = Some(Fp::from(2));
    b.draw(c, false, false, true);
    assert_eq!(b.card(c).state, CardState::Queuing);
    b.draw(c, false, false, true);
    assert_eq!(b.card(c).state, CardState::Respawning);
    assert_eq!(b.card(c).remaining, Some(Fp::from(2)));
    b.recharge(c, 2, true, false, None);
    for (n, state) in [
        (2, CardState::Queuing),
        (1, CardState::Queuing),
        (0, CardState::Ready),
    ] {
        b.update_deck(LOCAL, b.card(c).remaining.unwrap());
        assert_eq!((b.card(c).queued, b.card(c).state), (n, state));
    }
}

#[test]
fn hidden_preset_alias_does_not_draw_or_withdraw_a_replacement() {
    let mut r = two();
    r.squad[0].preset = true;
    r.squad[0].placed = Some(crate::stage::squad::Placed {
        alias: "guard".into(),
        tile: ROAD,
        direction: 1,
        hidden: true,
    });
    let mut b = start(r);
    assert!(b.bottom(ROAD).is_none());
    assert!(b.find_card(LOCAL, 1).is_none());
    assert!(!b.predefined(Some("char_284_spot"), true));
    assert!(b.predefined(Some("guard"), true));
    let old = b.bottom(ROAD).unwrap();
    assert!(b.character(old).predefined);
    assert_eq!(b.character(old).deploy_cost, 0);
    assert!(b.predefined(Some("guard"), false));
    assert!(b.bottom(ROAD).is_none());
    let replacement = b
        .create_runtime_instance(0, ROAD, 1, LOCAL, false, false)
        .unwrap();
    assert!(b.predefined(Some("guard"), false));
    assert_eq!(b.bottom(ROAD), Some(replacement));
    assert_eq!(b.game().unwrap().cost(), 99);
}
