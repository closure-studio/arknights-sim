//! Deck, placement and operation witnesses. The native countdown uses raw fixed time.
use super::deploy::Direct;
use super::node_tests::{run as perform, shipped_act};
use super::side_tests::{advance_until, load, start};
use super::*;
use crate::engine::TickEvent;
use crate::entity::{Attribute, BattleSide, card::CardState};
use crate::stage::GridPosition;
use PlayerSide::Default as LOCAL;
use serde_json::json;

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

#[test]
fn boss_rush_limits_building_not_a_tile_selectors_extra_checks() {
    let (data, prefabs) = &*super::side_tests::DATA;
    let stage = crate::stage::Stage::load(data, "act2bossrush_02", prefabs).unwrap();
    let mut r = two();
    r.stage.map = stage.map;
    r.stage.schedule = crate::stage::schedule::definitions(5).unwrap();
    r.stage.waves[0].advanced_wave_tag = stage.waves[0].advanced_wave_tag.clone();
    // The first brctrl preset opens columns 0..=10.
    r.stage.rules.boards[2].put(
        "tile_col_end_2",
        crate::engine::BlackboardValue::Number(10.),
    );
    let b = start(r);
    let c = b.find_card(LOCAL, 2).unwrap();
    for col in [10, 11] {
        let at = GridPosition { row: 3, col };
        assert_eq!(b.can_deploy(c, at, Spawn::default()), col == 10);
        assert!(b.extra_buildable(at, None));
    }
}

// D62: the old player.rs kept input order. 27850A0, 2785638, 2D91A88, 2D94920.
#[test]
fn real_previews_then_price_order_without_renumbering() {
    let b = start(two());
    // 2A2DCA0 allocates both temporary enemy bodies after the two deck passes.
    assert_eq!(b.global_counter(), 4 + 2);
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
    b.card_mut(c).finishes = 2;
    b.card_mut(c).cap_offset = Fp::from_float(-0.25);
    assert_eq!(b.card_cost(c), 12); // player.rs:290-293 formerly returned 14.
    b.card_mut(c).cap_offset = Fp::default();
    b.card_mut(c).finishes = 1;
    b.card_mut(c).scale = Fp::from_float(0.7);
    assert_eq!(b.card_cost(c), 6);
    b.card_mut(c).delta = 2;
    assert_eq!(b.card_cost(c), 8);
    b.card_mut(c).scale = Fp::from(1);
    b.card_mut(c).delta = 0;
    assert!(b.override_prices(LOCAL, "first".into(), &[(2, 12)], 0));
    assert!(!b.override_prices(LOCAL, "second".into(), &[(2, 22)], 0));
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
    // 26D2C48: live and replay are explicit, even with no operations.
    let mut run = two();
    run.stage.rules.replay = false;
    let mut b = start(run);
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
        checker: None,
        key: key.into(),
        board: values
            .iter()
            .map(|&(key, v)| (key.to_string(), BlackboardValue::Number(v)))
            .collect(),
        ratio,
        owner: ObjectPtr::NULL,
        stack_key: String::new(),
        advance: 0,
        uid: None,
        source: None,
        life: Lifetime::Permanent,
    }
}

#[test]
fn a_card_edge_reports_the_running_respawn_period_until_refresh() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let running = b.card(c).period;
    assert_eq!(b.card(c).timer_period, running);
    b.add_card_buff(c, buff("ratio", &[("respawn_time", 0.5)], true));
    let next = b.card(c).period;
    assert_ne!(running, next);
    let from = b.trace().unwrap().len();
    b.transition(c, CardState::Using);
    b.refresh_respawn(c);
    b.transition(c, CardState::Respawning);
    let periods: Vec<_> = b.trace().unwrap()[from..]
        .iter()
        .filter_map(|row| match row.event {
            crate::trace::Event::Card {
                card: 1, period, ..
            } => Some(period),
            _ => None,
        })
        .collect();
    assert_eq!(periods, [running.raw_value(), next.raw_value()]);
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
    b.card_mut(c).buffs.clear();
    b.recompute_card(c);
    b.update_deck(LOCAL, D);
    assert_eq!(b.card(c).state, CardState::Ready);
    // 3E6EF08: the period is invalid with it, not the one that ran before.
    let Some(crate::trace::Event::Card { from, period, .. }) =
        b.trace().unwrap().last().map(|r| &r.event)
    else {
        panic!()
    };
    assert_eq!((*from, *period), (3, Fp::from(-1).raw_value()));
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
    b.running_game().players.deploy_delta = -4;
    b.running_game().players.deploy_min = 3;
    b.set_side_cost(SideB, 5);
    assert_eq!(b.post_delta(other, None, 0, true), -2);
    assert_eq!(b.game().unwrap().player(SideB).cost, 3);
    assert_eq!(b.post_delta(other, None, 0, true), -4);
    assert_eq!(b.post_delta(other, None, 0, true), 0);
    assert_eq!(b.game().unwrap().cost(), 99);
}

// 279D080/279D628. Isolate card policy on two combat graphs with complete animations.
pub(super) fn linked(policy: crate::entity::card::Policy) -> Run {
    use crate::entity::card::TokenData;
    let mut r = two();
    r.squad[0].linked = 2;
    let d = &mut r.squad[1];
    d.linked = 1;
    d.token = Some(TokenData {
        no_tile_buff: false,
        policy,
        side: BattleSide::Ally,
        infinite: false,
        recharge_once: false,
        hidden: false,
        ignore_excluded: false,
        initial: 8,
        rally: false,
        category: 1,
        rewrite: false,
        rewrite_all: false,
        height_only: false,
        height_by_self: false,
        allow_block: false,
        sync_sp: false,
        resource: false,
        trap: false,
        offset: GridPosition { row: 0, col: 0 },
        filter_tags: vec![],
    });
    d.panel.set(Attribute::MaxDeckStackCnt, Fp::from(9));
    d.panel.set(Attribute::MaxDeployCount, Fp::from(10));
    d.panel.set(Attribute::RespawnTime, Fp::from(5));
    r
}
fn deploy(b: &mut BattleController, uid: u32, at: GridPosition) -> InstanceId {
    let c = b.find_card(LOCAL, uid).unwrap();
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(
        c,
        at,
        1,
        Spawn {
            strict: true,
            ..Default::default()
        },
    ) else {
        panic!("failed to deploy {uid}")
    };
    id
}

/// 2786C50 walks the token map in insertion order, even if the first match cannot recharge.
#[test]
fn gain_token_stops_at_the_first_match_in_each_deck() {
    use PlayerSide::{SideA, SideB};
    #[derive(Default)]
    struct Notices(std::sync::Mutex<Vec<PlayerSide>>);
    impl GameMode for Notices {
        fn on_card_list_changed(&self, _: &mut BattleController, side: PlayerSide) {
            self.0.lock().unwrap().push(side);
        }
    }
    let mut run = linked(crate::entity::card::Policy::Default);
    run.current = SideA;
    let mut token = run.squad.pop().unwrap();
    run.squad.clear();
    token.linked = 0;
    let key = token.member.character.clone();
    for side in [SideA, SideB] {
        token.side = side;
        for card in [2, 1] {
            token.member.card = card;
            let data = token.token.as_mut().unwrap();
            data.initial = 10;
            data.recharge_once = card == 2;
            run.squad.push(token.clone());
        }
    }
    let mut b = start(run);
    let notices = Arc::new(Notices::default());
    b.mode = notices.clone();
    for _ in 0..2 {
        b.gain_token(LOCAL, &key, 3, false);
        for side in [SideA, SideB] {
            for (uid, expected) in [(2, 13), (1, 10)] {
                let c = b.card(b.find_card(side, uid).unwrap());
                assert_eq!(
                    (c.stock, c.max_stack, c.max_deploy),
                    (expected, expected, expected)
                );
            }
        }
        assert_eq!(
            std::mem::take(&mut *notices.0.lock().unwrap()),
            [SideA, SideB]
        );
    }
}

#[test]
fn table_position_is_not_the_live_build_mask() {
    use crate::stage::prefab::shipped::character_filter;
    let mut b = start(two());
    let spot = deploy(&mut b, 1, ROAD);
    let rang = deploy(&mut b, 2, WALL);
    assert_eq!(
        (
            b.character_data(rang).position,
            b.character_data(spot).rarity
        ),
        (2, 2)
    );
    b.character_mut(rang).build_condition.buildable = 3;
    for (mask, ok) in [(1, false), (3, true)] {
        let v = character_filter(&[
            ("_checkDeployPosition", json!(1)),
            ("_deployPositionFromData", json!(mask)),
        ]);
        assert_eq!(
            v.class
                .check(&mut b, &mut Default::default(), Some(spot), rang),
            ok
        );
    }
    let grant = shipped_act(
        "rogue_5_modify_cost[trap]",
        "CreateCardBuffFilterByRarityAndProfession",
    )
    .but("_profession", json!(["TANK", "SNIPER"]))
    .but("_rarity", json!("TIER_3"));
    let uid = b.put(spot, None, super::buff_service_tests::alone("by_rank"));
    assert!(perform(&mut b, spot, uid, &[grant]));
    for (id, ok) in [(spot, true), (rang, false)] {
        assert_eq!(
            b.card(b.card_of(id).unwrap())
                .buffs
                .iter()
                .any(|v| v.key == "by_rank"),
            ok
        );
    }
}

#[test]
fn idle_retry_waits_for_the_last_reason() {
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let off = shipped_act("makoto_default_mode", "SetDisableFaceToIdleDirection");
    let on = off.clone().but("_disabled", json!(true));
    assert!(perform(
        &mut b,
        id,
        0,
        &[on.clone(), on.but("_reason", json!("other"))]
    ));
    b.face_to(id, (-1., 0.), true, false);
    let mut fork = b.clone();
    assert!(perform(&mut fork, id, 0, &[off.clone()]));
    assert_eq!(fork.unit(id).face_to, (-1., 0.));
    assert!(perform(
        &mut fork,
        id,
        0,
        &[off.but("_reason", json!("other"))]
    ));
    assert_eq!(fork.unit(id).face_to, b.character(id).deployment());
    assert_eq!(b.character(id).idle_locks.len(), 2);
}

#[test]
fn supplemental_build_bits_belong_to_the_character() {
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let set = shipped_act("monstr_s_3[reborned_passive]", "SetAdditonalBuildCondition");
    let bits = |b: &BattleController| {
        let q = &b.character(id).build_condition;
        (q.buildable, q.advanced)
    };
    let base = bits(&b);
    assert!(perform(
        &mut b,
        id,
        0,
        &[set
            .clone()
            .but("_buildableType", json!(1))
            .but("_advancedBuildableMask", json!(4))]
    ));
    let mut fork = b.clone();
    assert!(perform(
        &mut fork,
        id,
        0,
        &[set.but("_advancedBuildableMask", json!(8))]
    ));
    assert_eq!(bits(&b), (base.0 | 1, base.1 | 4));
    assert_eq!(bits(&fork), (base.0 | 2, base.1 | 8));
    assert_eq!(
        fork.card(fork.card_of(id).unwrap()).condition.buildable,
        base.0
    );
}

#[test]
fn external_refund_permission_is_checked_on_withdrawal() {
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    b.modify_cost(None, -20);
    b.unit_mut(id).overwrite(Attribute::Cost, Fp::from(10));
    b.character_mut(id).refund = 0.5;
    let off = shipped_act("enemy_eltrsm_check_stun", "SetExternWithdrawGainCostFlag")
        .but("_value", json!(false));
    assert!(perform(&mut b, id, 0, &[off.clone()]));
    let mut fork = b.clone();
    assert!(perform(&mut fork, id, 0, &[off.but("_value", json!(true))]));
    for (b, gain) in [(&mut b, 0), (&mut fork, 5)] {
        let cost = b.game().unwrap().cost();
        assert!(b.withdraw(id, false, true, false));
        assert_eq!(b.game().unwrap().cost(), cost + gain);
    }
}

#[test]
fn manual_respawn_only_emits_one_card_edge() {
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let c = b.find_card(LOCAL, 2).unwrap();
    let reset = shipped_act("fish_on_finish", "ResetCardRespawnTime").says("fshcave_card_uid", "2");
    let edges = |b: &BattleController| {
        super::side_tests::events(b)
            .filter(|e| matches!(e, crate::trace::Event::Card { card: 2, .. }))
            .count()
    };
    let before = edges(&b);
    assert!(perform(&mut b, id, 0, &[reset.clone()]));
    let mut fork = b.clone();
    assert!(perform(
        &mut fork,
        id,
        0,
        &[reset.but("_waitFirstPeriod", json!(false))]
    ));
    assert_eq!(edges(&fork), before + 1);
    assert_eq!(b.card(c).state, CardState::Respawning);
    assert_eq!(b.card(c).remaining, Some(b.card(c).timer_period));
    assert_eq!(fork.card(c).remaining, Some(Fp::default()));
}

#[test]
fn assignments_and_shared_state_follow_the_card_not_the_allocation() {
    use super::ability_component_tests::{assignment, spec};
    use crate::engine::ObjectPtr;
    use crate::entity::{
        ComponentKey,
        card::{CardAssignment, DynamicAbility},
    };
    let mut run = two();
    let dynamic = DynamicAbility {
        tree: Arc::default(),
        name: "new-slot".into(),
        graph: vec![spec(crate::parts::ability::passive::Passive)].into(),
        root: ComponentKey(0),
        data: assignment(),
        at_root: true,
    };
    run.squad[0].assignment = Some(Arc::new(CardAssignment {
        talents: None,
        dynamics: vec![dynamic],
    }));
    let mut b = start(run);
    let c = b.find_card(LOCAL, 1).unwrap();
    let id = deploy(&mut b, 1, ROAD);
    let old = b.unit(id).dynamics[0].ability.clone();
    assert!(b.ability(&old).attached);
    b.count_skill(id);
    b.shared_data(id)
        .put("across", crate::engine::BlackboardValue::Number(12.));
    let rows = vec![None; b.unit(id).talents.len()];
    b.card_mut(c).assignment = Some(Arc::new(CardAssignment {
        talents: Some(rows),
        dynamics: Vec::new(),
    }));
    b.assign_card_data(id, c);
    assert!(b.unit(id).dynamics.is_empty() && !b.ability(&old).attached);
    assert!(b.unit(id).talents.iter().all(|t| !t.valid));
    assert!(b.attack_ranges().iter().any(|r| r.id == id));
    let ptr = ObjectPtr::new(&b, id);
    b.finish_me(id, Reason::Withdraw);
    assert!(b.attack_ranges().iter().all(|r| r.id != id));
    b.card_mut(c).remaining = Some(D);
    b.update_deck(LOCAL, D);
    let next = deploy(&mut b, 1, ROAD);
    assert_ne!(ObjectPtr::new(&b, next), ptr);
    assert_eq!(
        (b.skill_count(next), b.shared(next).board.int("across")),
        (1, Some(12))
    );
    assert_eq!(
        b.card_board(b.find_card(LOCAL, 2).unwrap()).int("across"),
        None
    );
}

#[test]
fn raw_copy_samples_the_live_panel_or_the_card_before_overwriting() {
    use super::node_tests::{act, run_as};
    use crate::engine::{action::BUFF, context::Snapshot};
    use serde_json::json;
    let mut b = start(two());
    let source = deploy(&mut b, 1, ROAD);
    let target = deploy(&mut b, 2, WALL);
    let c = b.card_of(source).unwrap();
    let atk = b.card(c).snapshot.get(Attribute::Atk);
    b.overwrite_raw(source, Attribute::Atk, Fp::from(12), true);
    for (card, want) in [(true, atk), (false, Fp::from(12))] {
        let copy=act("ModifyAttributeRawDataByEntity",json!({"_targetType":"TARGET","_sourceType":"SOURCE","_useCardSnapshot":card,"_useRatio":true,"_typesNeedtoUseRatio":["ATK"],"_typesNeedtoModify":["ATK","DEF"]})).with("scale",0.5);
        let mut s = Snapshot {
            source: Some(source),
            target: Some(target),
            ..b.snapshot()
        };
        assert!(run_as(&mut b, &[copy], BUFF, &mut s));
        assert_eq!(
            b.unit(target).attributes.raw.get(Attribute::Atk),
            want * Fp::from_float(0.5)
        );
        assert_eq!(
            b.unit(source).attributes.raw.get(Attribute::Atk),
            Fp::from(12)
        );
    }
}

#[test]
fn direct_checks_share_the_footprint_but_not_the_draw() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let checked = Direct {
        check_build: true,
        ..Default::default()
    };
    assert!(
        b.create_runtime_instance(0, WALL, 1, LOCAL, checked)
            .is_none()
    );
    let id = b
        .create_runtime_instance(0, ROAD, 1, LOCAL, checked)
        .unwrap();
    assert_eq!(b.bottom(ROAD), Some(id));
    assert_eq!(b.card(c).state, CardState::Ready);
    assert_eq!(b.character(id).deploy_cost, 0);
    assert!(
        b.create_runtime_instance(0, ROAD, 1, LOCAL, Direct::default())
            .is_none()
    );
    assert_eq!(b.bottom(ROAD), Some(id));
    assert!(
        b.create_runtime_instance(0, WALL, 1, LOCAL, Direct::default())
            .is_some()
    );
    assert!(
        b.create_runtime_instance(
            0,
            ROAD,
            1,
            LOCAL,
            Direct {
                force: true,
                ..checked
            }
        )
        .is_some()
    );
    assert_eq!(b.units_on(ROAD), [id]);
    assert_eq!(b.game().unwrap().slots[&(ROAD.row, ROAD.col)].len(), 2);
}

#[test]
fn the_post_debit_is_marked_once_even_when_the_guard_would_suppress_it() {
    use super::node_tests::{act, run_as};
    use crate::engine::{action::BUFF, context::Snapshot};
    let mut b = start(two());
    let source = deploy(&mut b, 1, ROAD);
    b.running_game().players.deploy_delta = -3;
    let node = act(
        "ApplyDeployCostPostDelta",
        serde_json::json!({"_costSourceType":"SOURCE","_willNotDecreaseIfCurrentLe0":true,"_preCalcCardCost":true}),
    );
    let mut s = Snapshot {
        source: Some(source),
        ..b.snapshot()
    };
    for amount in [1, 50] {
        b.set_side_cost(LOCAL, amount);
        assert!(run_as(&mut b, std::slice::from_ref(&node), BUFF, &mut s));
        assert_eq!(b.game().unwrap().cost(), amount);
    }
}

pub(super) fn card_talent(name: &str, fields: serde_json::Value) -> crate::entity::TalentSpec {
    use crate::{
        engine::{Blackboard, BlackboardValue::Number},
        entity::TalentSpec,
        parts::{TALENTS, find},
        read::{Field, Log},
    };
    let class = Log::load(|log| {
        let mut raw = Field::root(log, std::path::Path::new(name), &fields).object()?;
        let class = find(TALENTS, name).unwrap()(&mut raw, &mut Vec::new())?;
        raw.close();
        Ok(class)
    })
    .unwrap();
    let mut data = super::ability_component_tests::assignment();
    let mut board = Blackboard::default();
    for (k, v) in [
        ("start", 1.),
        ("gain", 2.),
        ("max", 4.),
        ("scale", 1.25),
        ("not_valid_to_build", 1.),
    ] {
        board.put(k, Number(v));
    }
    data.board = Arc::new(board);
    TalentSpec {
        key: name.into(),
        path: 0.into(),
        class,
        ability: None,
        trigger: None,
        grants: Vec::new(),
        mode: None,
        dummy: true,
        raw: data.board.clone(),
        data,
    }
}

#[test]
fn a_card_keeps_the_modifier_after_its_dummy_is_recycled() {
    use crate::entity::card::Policy;
    use serde_json::json;
    let talent = card_talent;
    let mut run = linked(Policy::Unique);
    run.squad[0].talents.push(talent("PeriodModifySharedDataBbTalent",json!({"_cardEffectPluginName":"","_period":1.,"_initKey":"start","_addKey":"gain","_maxKey":"max","_valueKey":"charge"})));
    run.squad[0]
        .talents
        .push(talent("DeckTalentToModifyRespawnMaxMultiplier", json!({})));
    run.squad[1].talents.push(talent(
        "TokenCardBuffConditionAvailableTalent",
        json!({"_cardBuffKey":"deny","_hostAllowMark":"allow"}),
    ));
    let mut b = start(run);
    let host = b.find_card(LOCAL, 1).unwrap();
    let token = b.find_card(LOCAL, 2).unwrap();
    assert_eq!(b.card_board(host).int("charge"), Some(1));
    assert_eq!(
        b.game().unwrap().player(LOCAL).deck.cap,
        Fp::from_float(1.25)
    );
    b.update_deck(LOCAL, Fp::from(1));
    assert_eq!(b.card_board(host).int("charge"), Some(3));
    assert!(b.card(token).buffs.iter().any(|g| g.key == "deny"));
    b.add_card_buff(host, buff("allow", &[], false));
    b.draw(host, false);
    b.update_deck(LOCAL, Fp::from(2));
    assert!(b.card(token).buffs.iter().all(|g| g.key != "deny"));
    assert_eq!(b.card_board(host).int("charge"), Some(3));
    b.recycle_card(host);
    b.update_deck(LOCAL, Fp::from(1));
    assert_eq!(b.card_board(host).int("charge"), Some(4));
    let mut short = buff("one", &[], false);
    short.life = crate::entity::card::Lifetime::Limited(D);
    let mut long = buff("forever", &[], false);
    long.life = crate::entity::card::Lifetime::Limited(-D);
    b.add_card_buff(host, short);
    b.add_card_buff(host, long);
    b.update_deck(LOCAL, D);
    assert!(!b.card(host).buffs.iter().any(|g| g.key == "one"));
    assert!(b.card(host).buffs.iter().any(|g| g.key == "forever"));
}

#[test]
fn linked_stock_is_neither_occupancy_nor_cooldown() {
    use crate::entity::card::Policy;
    let mut b = start(linked(Policy::Default));
    let h = b.find_card(LOCAL, 1).unwrap();
    let t = b.find_card(LOCAL, 2).unwrap();
    assert!(!b.in_hand(t));
    deploy(&mut b, 1, ROAD);
    assert!(b.available_card(t));
    for key in ["scene", "skill", "scene"] {
        b.card_mut(t).reasons.insert(key.into());
    }
    b.card_mut(t).reasons.remove("scene");
    assert!(!b.in_hand(t));
    b.card_mut(t).reasons.remove("skill");
    assert!(b.available_card(t));
    assert_eq!((b.card(t).max_deploy, b.card(t).max_stack), (10, 10));
    b.draw(t, false);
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
    b.draw(c, false);
    assert_eq!(b.card(c).state, CardState::Queuing);
    b.draw(c, false);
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

// 2788E54 removes just the requested reason on the first alias, not a second card.
#[test]
fn the_scheduler_reveals_by_alias_without_removing_other_reasons() {
    let mut run = two();
    run.squad[1].alias = "reserve".into();
    let mut b = start(run);
    let reserve = b.find_card(LOCAL, 2).unwrap();
    b.card_mut(reserve).reasons.insert("other".into());
    b.card_mut(reserve)
        .reasons
        .insert("deck_default_hidden".into());
    assert_eq!(b.card(reserve).reasons.len(), 2);
    assert!(!b.activate_predefined("char_503_rang", "deck_default_hidden"));
    assert!(b.activate_predefined("reserve", "deck_default_hidden"));
    assert_eq!(b.card(reserve).reasons.len(), 1);
    assert!(b.activate_predefined("reserve", "other"));
    assert!(b.card(reserve).reasons.is_empty());
    assert!(!b.activate_predefined("reserve", "other"));
}

#[test]
fn a_visible_preset_recovers_sp_before_the_first_deployment() {
    let run = super::ability_tests::load("act21side_05", &[("char_149_scave", 30, (2, 10), 3)]);
    let mut b = start(run);
    let id = b.bottom(GridPosition { row: 0, col: 0 }).unwrap();
    assert_eq!(b.character_data(id).member.character, "trap_092_vgctrl");
    let mut first = Vec::new();
    b.on_tick(|_, event| {
        if let TickEvent::Tick(unit) = event {
            first.push(unit);
        }
    });
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 9);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    b.on_tick(|_, _| {});
    assert_eq!(b.unit(id).sp.value(), Fp::from(1));
    assert_eq!(first, [id]);
    // The preset's passive and the first enemy buff belong to the same live sequence.
    let last_preset = b
        .trace()
        .unwrap()
        .iter()
        .rev()
        .find_map(|r| match r.event {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } if r.frame == 0 => Some(buff),
            _ => None,
        })
        .unwrap();
    let buffs = super::side_tests::buffs(&b);
    let first_buff = b.trace().unwrap().iter().find_map(|r| match r.event {
        Event::BuffOn {
            buff: buff @ 1.., ..
        } if r.frame > 0 => Some((buff, buffs[&buff].1)),
        _ => None,
    });
    assert_eq!(first_buff, Some((last_preset + 1, "speople_t")));
}

#[test]
fn wiring_visible_preset_numbers_are_live_after_none() {
    struct Preprocess;
    impl GameMode for Preprocess {
        fn need_preprocess_predefined(&self) -> bool {
            true
        }
        fn preprocess_character_card(&self, b: &mut BattleController, id: InstanceId) {
            assert_eq!(
                b.unit(id).attributes.raw.int(Attribute::Cost),
                b.character_data(id).panel.int(Attribute::Cost)
            );
            // Deck probes run in NONE, the placement probe after 26D1C48.
            assert_eq!(
                b.units().any(|(unit, _)| unit == id),
                b.character(id).predefined
            );
        }
    }
    let mut r = two();
    r.squad[0].preset = true;
    r.squad[0].member.card = 0;
    r.squad[0].placed = Some(crate::stage::squad::Placed {
        alias: "spot".into(),
        tile: ROAD,
        direction: 1,
        hidden: false,
    });
    let r = Arc::new(r);
    let mut b = BattleController::with_game_mode(Arc::new(Preprocess), 0, 0);
    b.start_game(r.clone());
    let id = b.bottom(ROAD).unwrap();
    let n = b.global_counter();
    assert_eq!(b.character(id).card_uid, 1);
    assert_eq!(n, 6);
    assert!(b.units().map(|(unit, _)| unit).eq([id]));
    let around = super::search_tests::Finder::circle(0.1, json!({"_targetSide": "ALLY"}));
    let mut copy = b.clone();
    assert!(copy.predefined(Some("spot"), false));
    assert!(copy.active_unit_bodies().next().is_none());
    assert_eq!(around.found(&b, id), [id]);
    assert!(copy.predefined(Some("spot"), true));
    assert_eq!(copy.bottom(ROAD), Some(id));
    assert_ne!(copy.instance_uid(id), b.instance_uid(id));
    assert_eq!(copy.active_unit_bodies().collect::<Vec<_>>(), [id]);
    assert_eq!(around.found(&copy, id), [id]);
    let mut c = BattleController::with_game_mode(Arc::new(Preprocess), 0, 0);
    c.record_trace();
    c.start_replay(r, true);
    assert_eq!(c.global_counter(), n);
    let mut rows = c.take_trace().unwrap();
    crate::trace::relative(&mut rows);
    assert!(
        rows.iter()
            .any(|r| matches!(r.event, Event::Allocate { uid: 1, .. }))
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.event == Event::CharRecycle { uid: 1 })
            .count(),
        1
    );
    assert_eq!(c.instance_uid(c.bottom(ROAD).unwrap()), b.instance_uid(id));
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
    // 2B70E58: activated while playing, before even the first tick.
    assert_eq!(b.fixed_frame_cnt(), 0);
    assert_eq!(b.character(old).state(), crate::entity::Character::BORN);
    assert!(b.character(old).predefined);
    assert_eq!(b.character(old).deploy_cost, 0);
    let mut ticks = 0;
    b.clone()
        .on_tick(|_, event| ticks += usize::from(event == TickEvent::Tick(old)));
    assert_eq!(ticks, 1);
    assert!(b.predefined(Some("guard"), false));
    assert!(b.bottom(ROAD).is_none());
    let replacement = b
        .create_runtime_instance(0, ROAD, 1, LOCAL, Direct::default())
        .unwrap();
    assert!(b.predefined(Some("guard"), false));
    assert_eq!(b.bottom(ROAD), Some(replacement));
    assert_eq!(b.game().unwrap().cost(), 99);
    struct Exclude;
    impl GameMode for Exclude {
        fn exclude_predefined(&self, _: &mut BattleController, index: usize) -> bool {
            index == 0
        }
    }
    b.mode = Arc::new(Exclude);
    assert!(b.predefined(Some("guard"), true));
    assert_eq!(b.bottom(ROAD), Some(replacement));
    b.mode = Arc::new(DefaultGameMode);
    let previous = crate::engine::ObjectPtr::new(&b, replacement);
    assert!(b.predefined(Some("guard"), true));
    // The old allocation is gone even if its slot has already been reused (7F99558).
    assert_eq!(previous.lock(&b), None);
    assert!(b.character(b.bottom(ROAD).unwrap()).predefined);
}

mod assembled;
mod host;
mod placement;
mod stock;
