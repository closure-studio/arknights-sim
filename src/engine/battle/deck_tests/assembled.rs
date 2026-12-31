//! Behaviour after assembly: these tests start battles, not component readers.
use super::super::ability_component_tests::{animated, install, spec};
use super::*;
use crate::engine::{AttributeModifier, Buff, BuffData, Operation, ability::AbilityClass};
use crate::entity::{
    AbilityBuff,
    card::{Grant, Lifetime, Policy},
};
use crate::parts::tile::TileHandler;

fn grant(key: &str, template: &str, change: i32) -> Grant {
    let mut data = BuffData::from(Buff {
        key: key.into(),
        flags: vec![],
        lifetime: None,
        modifiers: vec![AttributeModifier {
            attribute: Attribute::Cost,
            operation: Operation::Addition,
            value: Fp::from(change),
        }],
    });
    data.template = Some(template.into());
    data.board.put(
        "cost",
        crate::engine::BlackboardValue::Number(change as f32),
    );
    Grant {
        given: AbilityBuff {
            data: Arc::new(data),
            board: Arc::default(),
        },
        key: key.into(),
        next: true,
        in_hand: false,
        off_hand: false,
        on_switch: true,
        ignore_special: false,
    }
}

#[test]
fn a_rally_does_not_restart_the_attack_search_clock() {
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let t = b.attack_trigger(id).unwrap();
    assert!(b.trigger_mut(&t).ticker.due(100));
    let next = b.trigger(&t).ticker.next;
    assert!(b.rally_reborn(id, false));
    assert_eq!(b.trigger(&t).ticker.next, next);
}

#[test]
fn deck_grants_have_no_source_and_reenter_with_the_original_board() {
    use super::super::{
        ability_component_tests,
        side_tests::{buffs, events},
    };
    use crate::engine::{BlackboardValue::Number, By};
    use crate::trace::Event;
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let mut g = grant("deck", "", 0);
    Arc::make_mut(&mut g.given.data).template = None;
    Arc::make_mut(&mut g.given.board).put("value", Number(7.));
    b.card_mut(c).grants.push(g);
    let id = deploy(&mut b, 1, ROAD);
    let check = |b: &BattleController| {
        let own = b.enabled_buffs(id, "deck", By::Only(None)).next().unwrap();
        assert_eq!(b.enabled_buffs(id, "deck", By::Only(Some(id))).count(), 0);
        assert!(b.buff_ability(own).is_none());
        let board = b.unit(id).buffs.board(own.uid).unwrap().clone();
        assert_eq!(b.board(Some(&board)).int("value"), Some(7));
        (own, board)
    };
    let (own, board) = check(&b);
    b.write(Some(&board), "value", Number(9.));
    assert!(b.remove_buff(own));
    assert!(perform(&mut b, id, 0, &[super::super::node_tests::rally()]));
    assert_ne!(check(&b).0, own);
    let mut passive = spec(crate::parts::ability::passive::Passive);
    Arc::make_mut(&mut passive.meta).passive =
        vec![ability_component_tests::grant("self", 1)].into();
    install(&mut b, id, passive);
    assert_eq!(b.enabled_buffs(id, "self", By::Only(Some(id))).count(), 1);
    let buffs = buffs(&b);
    let sources: Vec<_> = events(&b)
        .filter_map(|row| match row {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } if ["deck", "self"].contains(&buffs[buff].1) => Some(buffs[buff].0),
            _ => None,
        })
        .collect();
    assert_eq!(sources, [0, 0, b.instance_uid(id)]);
}

#[test]
fn a_predefined_replacement_clears_after_allocation_before_build() {
    use crate::trace::Event;
    let mut b = start(two());
    let old = deploy(&mut b, 1, ROAD);
    let old = b.instance_uid(old);
    let from = b.trace().unwrap().len();
    let options = Direct {
        force: true,
        preset: true,
        ..Default::default()
    };
    let new = b
        .create_runtime_instance(1, ROAD, 1, LOCAL, options)
        .unwrap();
    let new = b.instance_uid(new);
    let order: Vec<_> = b.trace().unwrap()[from..]
        .iter()
        .filter_map(|row| match row.event {
            Event::Allocate { uid, .. } if uid == new => Some("allocate"),
            Event::CharRecycle { uid } if uid == old => Some("clear"),
            Event::Deploy { uid, .. } if uid == new => Some("build"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["allocate", "clear", "build"]);
}

#[test]
fn overlap_events_straddle_build_and_direct_skips_64() {
    use crate::engine::{
        BuffEvent,
        action::{ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
        context::Snapshot,
    };
    #[derive(Debug)]
    struct Witness(bool);
    impl ActionNode for Witness {
        fn allowed_source(&self) -> SourceType {
            BUFF
        }
        fn execute(
            &self,
            b: &mut BattleController,
            _: NodeRef<'_>,
            board: Option<&BoardRef>,
            _: SourceType,
            s: &mut Snapshot,
        ) -> bool {
            let id = s.target.unwrap();
            let owner = s.buff.unwrap().target;
            if self.0 {
                assert_eq!(b.board(board).int("direction"), Some(3));
                assert_eq!(b.times_built(id), 0);
            } else {
                assert_eq!(b.times_built(id), 1);
            }
            b.shared_data(owner).put(
                if self.0 { "before" } else { "after" },
                crate::engine::BlackboardValue::Number(1.),
            );
            true
        }
    }
    for direct in [true, false] {
        let mut r = two();
        r.squad[0].deployment.try_overlap = true;
        r.squad[1].deployment.try_overlap = true;
        let mut b = start(r);
        let host = deploy(&mut b, 1, ROAD);
        let mut given = grant("event", "empty", 0).given;
        let lists = [
            (
                BuffEvent::EntityWillOverlap,
                ActionList::new(vec![Box::new(Witness(true))]),
            ),
            (
                BuffEvent::OwnerOverlapped,
                ActionList::new(vec![Box::new(Witness(false))]),
            ),
        ];
        Arc::make_mut(&mut given.data).template =
            super::super::node_tests::named(Arc::new(lists.into_iter().collect()));
        assert_ne!(b.put(host, Some(host), given), 0);
        if direct {
            assert!(
                b.create_runtime_instance(
                    1,
                    ROAD,
                    3,
                    LOCAL,
                    Direct {
                        force: true,
                        ..Default::default()
                    }
                )
                .is_some()
            );
        } else {
            let c = b.find_card(LOCAL, 2).unwrap();
            assert!(matches!(
                b.spawn_card(
                    c,
                    ROAD,
                    3,
                    Spawn {
                        force: true,
                        free: true,
                        ..Default::default()
                    }
                ),
                SpawnResult::Succeeded(Some(_))
            ));
        }
        assert_eq!(b.shared(host).board.int("before"), (!direct).then_some(1));
        assert_eq!(b.shared(host).board.int("after"), Some(1));
    }
}

/// 332E5E4 → 2BD1D88: the node runs before Unit.OnInit of the operator that comes. Its object still has the range
/// that its last use got.
#[test]
fn an_operator_about_to_overlap_shows_the_range_of_its_current_mode() {
    use super::super::node_tests::{act, give, new};
    let mut r = two();
    for d in &mut r.squad {
        d.deployment.try_overlap = true;
    }
    let mut b = start(r);
    let host = deploy(&mut b, 1, ROAD);
    let taken = serde_json::json!({"_target":"BUFF_OWNER","_source":"TARGET","_modes":[0],
        "_useSpecifiedModeRangeId":false,"_sourceMode":0,"_useCurrentModeRangeId":true});
    let node = act("ModifyCharacterAttackTriggerRangeId", taken);
    let taken = new(
        "taken",
        crate::engine::BuffEvent::EntityWillOverlap,
        vec![node],
    );
    assert!(perform(&mut b, host, 0, &[give("BUFF_OWNER", taken)]));
    let own = |b: &BattleController| b.mode_range_id(host, 0).cloned();
    let before = own(&b);
    let c = b.find_card(LOCAL, 2).unwrap();
    let options = Spawn {
        force: true,
        free: true,
        ..Default::default()
    };
    let SpawnResult::Succeeded(Some(guest)) = b.spawn_card(c, ROAD, 3, options) else {
        panic!("not built")
    };
    let given = b.mode_range_id(guest, 0).cloned();
    assert!(given.is_some() && given != before);
    assert_eq!(own(&b), given);
}

/// 33420A8: the direction is drawn first, then a tile if there is one.
#[test]
fn a_rebuilt_character_leaves_and_comes_back_on_a_random_tile() {
    use super::super::node_tests::shipped_act;
    let node = || {
        shipped_act("trap_smfrut_respawn", "RebuildCharacterOnRandomTile")
            .but("_target", "BUFF_OWNER".into())
            .but("_createBuff", false.into())
    };
    for buildable in [true, false] {
        let mut b = start(two());
        let id = deploy(&mut b, 1, ROAD);
        let (uid, c) = (b.instance_uid(id), b.card_of(id).unwrap());
        if !buildable {
            let card = b.card_mut(c);
            (card.condition.buildable, card.base.buildable) = (0, 0);
        }
        let mut dice = b.random_imp().clone();
        let from = b.trace().unwrap().len();
        assert_eq!(perform(&mut b, id, 0, &[node()]), buildable);
        assert!(b.trace().unwrap()[from..].iter().any(|row| {
            matches!(row.event, crate::trace::Event::CharRecycle { uid: old } if old == uid)
        }));
        let direction = dice.next_max(4) as u8;
        let built: Vec<_> = b.operators().map(|(id, _)| id).collect();
        if buildable {
            let [new] = built[..] else {
                panic!("{built:?}")
            };
            assert_ne!(b.instance_uid(new), uid);
            assert_eq!(b.unit(new).direction, direction);
            assert_eq!(b.random_imp().drawn, dice.drawn + 1);
        } else {
            assert!(built.is_empty());
            assert_eq!(b.random_imp().drawn, dice.drawn);
        }
    }
}

/// 32BDEB0 → 299AF3C: whatever their keys, but only on the tile of the target.
#[test]
fn the_effects_held_on_the_root_tile_of_a_target_finish_together() {
    use super::super::node_tests::shipped_act;
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let hold = [(ROAD, "one"), (ROAD, "two"), (WALL, "one")];
    for (at, key) in hold {
        b.hold_tile_effect(at, key.into(), "tile_end_special".into());
    }
    let node = shipped_act("dsblock_t_1", "FinishTargetRootTileHoldingEffect");
    assert!(perform(&mut b, id, 0, &[node]));
    let held = hold.map(|(at, key)| b.has_tile_effect(at, key));
    assert_eq!(held, [false, false, true]);
}

#[test]
fn live_skill_hook_consumes_input_without_queueing() {
    struct Intercept;
    impl GameMode for Intercept {
        fn hook_trig_skill(
            &self,
            b: &mut BattleController,
            id: InstanceId,
            extra: Option<&crate::engine::Blackboard>,
        ) -> bool {
            let v = extra.unwrap().int("press").unwrap();
            b.shared_data(id)
                .put("press", crate::engine::BlackboardValue::Number(v as f32));
            true
        }
    }
    let mut b = BattleController::with_game_mode(Arc::new(Intercept), 0, 0);
    let mut r = two();
    r.initial = r.cap;
    r.stage.rules.replay = false;
    b.start_game(Arc::new(r));
    let id = deploy(&mut b, 1, ROAD);
    let extra = buff("", &[("press", 7.)], false);
    assert!(b.player_op_trig_skill(id, Some(&extra.board)));
    assert_eq!(b.shared(id).board.int("press"), Some(7));
    b.execute_operations();
    assert_eq!(b.skill_count(id), 0);
}

#[test]
fn modifier_sources_overrides_and_next_spawn_share_one_preview() {
    use crate::engine::BlackboardValue::Number;
    use serde_json::json;
    let mut r = two();
    let selector = json!({"onlySelectMe":true,"categoryMask":"NONE","excludeMe":false,"filterTag":"","subprofessionTag":"","excludeNotShowInCardList":false,"excludeHiddenByCardState":false,"excludeNotInHand":false,"enableOverride":false,"mapTags":[]});
    let mut price = card_talent("DeckTalentToAddCardCost", json!({"_selector":selector}));
    Arc::make_mut(&mut price.data.board).put("cost", Number(2.));
    let mut misc = card_talent(
        "DeckMiscTalent",
        json!({"_options":{"selector":selector,"minCntToTrig":0},"_dontOccupyDeployCnt":false,"_additionBuildableType":0,"_additionMask":0,"_ignoreBuildableTypeTileTypes":0}),
    );
    let board = Arc::make_mut(&mut misc.data.board);
    for (key, n) in [
        ("dont_occupy_deploy_cnt", 1.),
        ("advanced_buildable_mask", 8.),
        ("buildable_type", 2.),
        ("ignore_buildable_type_tile_types", 4.),
    ] {
        board.put(key, Number(n));
    }
    let runtime = card_talent(
        "DecklikeRuntimeCostTalent",
        json!({"_options":{"selector":selector,"minCntToTrig":0,"trackSourceCardInCardBuff":true},"_runtimeCost":3,"_costScale":{"_serializedValue":Fp::from(1).raw_value()},"_multiplierOffset":{"_serializedValue":0},"_advancedCardBuildState":1}),
    );
    let old = r.squad[0].panel.int(Attribute::Cost);
    r.squad[0].talents.extend([
        card_talent("DeckTalentToModifyRespawnMaxMultiplier", json!({})),
        runtime,
        misc,
        price,
    ]);
    let mut b = start(r);
    let c = b.find_card(LOCAL, 1).unwrap();
    let card = b.card(c);
    assert_eq!(b.game().unwrap().player(LOCAL).deck.cap, Fp::from(2));
    assert_eq!(card.snapshot.int(Attribute::Cost), old + 2);
    assert_eq!(card.buffs[0].key, b.card_data(c).member.character);
    assert_eq!(card.advance, 1);
    assert_eq!(
        (
            card.condition.occupy,
            card.condition.advanced & 8,
            card.condition.ignore_types & 4,
            card.condition.buildable & 2
        ),
        (0, 8, 4, 2)
    );
    assert!(b.shown_in_list(c));
    let id = deploy(&mut b, 1, ROAD);
    assert!(!b.shown_in_list(c));
    assert_eq!((b.character(id).advanced_build, b.card(c).advance), (1, 0));
    assert!(b.card(c).buffs.is_empty());
}

#[test]
fn hand_panel_does_not_allocate_or_run_templates() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let uid = b.global_counter();
    let old = b.card_cost(c);
    b.card_mut(c).grants.extend([
        grant("a", "empty", 3),
        grant("b", "empty", 4),
        grant("c", "other", 20),
    ]);
    b.refresh_card_snapshot(c);
    assert_eq!(b.card_cost(c), old + 7);
    b.finish_grants(c, "a");
    assert_eq!(b.card_cost(c), old + 4);
    b.consume_card_buffs(c);
    assert_eq!((b.card_cost(c), b.global_counter()), (old, uid));
    let mut g = grant("base", "empty", 10);
    g.key = "stack".into();
    let data = Arc::make_mut(&mut g.given.data);
    data.limits.kind = crate::entity::OverrideType::Stack;
    data.board
        .put("max_stack_cnt", crate::engine::BlackboardValue::Number(2.));
    data.board
        .put("cost", crate::engine::BlackboardValue::Number(3.));
    b.card_mut(c).grants.extend([g.clone(), g.clone(), g]);
    b.refresh_card_snapshot(c);
    assert_eq!((b.card_cost(c), b.global_counter()), (old + 6, uid));
}

#[test]
fn an_inclusive_aura_checks_the_category_of_its_rally_point_on_attach() {
    use super::super::{ability_component_tests::aura_grants, talent_tests::keyed};
    use crate::parts::ability::aura::{Aura, SelfOption};
    let mut run = linked(Policy::Queued);
    let token = run.squad[1].token.as_mut().unwrap();
    (token.rally, token.category) = (true, 2);
    let mut b = start(run);
    deploy(&mut b, 1, ROAD);
    let id = deploy(&mut b, 2, WALL);
    for mask in [1, 2] {
        let mut grants = aura_grants();
        grants.own = SelfOption::Include;
        Arc::make_mut(&mut grants.check.options).category = mask;
        let mut s = spec(Aura {
            grants,
            leave: true,
            once: false,
            fake_death: false,
            real_check: false,
        });
        s.range = Some(crate::entity::RangeId(0));
        install(&mut b, id, s);
        assert_eq!(keyed(&b, id, "aura").len(), usize::from(mask == 2));
    }
}

#[test]
fn a_deployment_exemption_changes_only_what_the_next_unregister_reads() {
    use super::super::{
        buff_service_tests::alone,
        node_tests::{act, run},
    };
    use serde_json::json;
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let uid = b.put(id, None, alone("owner"));
    let flag = |target, unset| {
        act(
            "SetCharacterDontOccupyDeployCntFlag",
            json!({"_targetType":target,"_isUnset":unset}),
        )
    };
    assert!(run(&mut b, id, uid, &[flag("BUFF_OWNER", false)]));
    let mut restored = b.clone();
    assert!(run(&mut restored, id, uid, &[flag("TARGET", true)]));
    for (b, expected) in [(&mut b, 1), (&mut restored, 0)] {
        assert_eq!(b.game().unwrap().player(LOCAL).occupied, 1);
        b.unregister_unit(id);
        assert_eq!(b.game().unwrap().player(LOCAL).occupied, expected);
    }
}

#[test]
fn token_nodes_use_the_first_rally_and_increment_existing_caps() {
    use super::super::{
        buff_service_tests::alone,
        node_tests::{act, run},
    };
    use serde_json::json;
    let mut r = linked(Policy::Queued);
    r.squad[1].token.as_mut().unwrap().rally = true;
    let mut b = start(r);
    let host = deploy(&mut b, 1, ROAD);
    let t = b.token_card(host).unwrap();
    let token = deploy(&mut b, 2, WALL);
    let uid = b.put(host, Some(host), alone("owner"));
    let first = act("CheckFirstRallyPointMode", json!({}));
    assert!(!run(&mut b, host, uid, std::slice::from_ref(&first)));
    b.character_mut(token).category = 2;
    assert!(run(&mut b, host, uid, &[first]));
    let before = (b.card(t).max_deploy, b.card(t).max_stack);
    let add=act("RefreshTokenDeployAndStackCnt",json!({"_refreshTargetTokenOrHost":true,"_maxDeployCntKey":"live","_maxDeckStackCntKey":"limit","_maxDeployCnt":3,"_maxDeckStackCnt":2})).with("live",1.);
    assert!(run(&mut b, host, uid, &[add]));
    assert_eq!(
        (b.card(t).max_deploy, b.card(t).max_stack),
        (before.0 + 1, before.1 + 2)
    );
    let reset = act(
        "ResetTokenRespawnTime",
        json!({"_target":"TARGET","_waitFirstPeriod":true}),
    );
    b.card_mut(t).timer_period = Fp::from(20);
    assert!(run(&mut b, host, uid, &[reset]));
    assert_eq!(b.card(t).remaining, Some(Fp::from(5)));
}

#[test]
fn card_nodes_use_the_source_stack_and_parsed_uid() {
    use super::super::{
        buff_service_tests::alone,
        node_tests::{act, run},
    };
    use serde_json::json;
    let mut b = start(two());
    let host = deploy(&mut b, 1, ROAD);
    let c = b.card_of(host).unwrap();
    let mut source = alone("owner");
    let data = Arc::make_mut(&mut source.data);
    data.alone = false;
    data.named = Some("pile".into());
    let uid = b.put(host, Some(host), source);
    let add=act("CreateCardBuff",json!({"_target":"TARGET","_donotInheritBlackboard":false,"_useCardBuffKey":true,"_cardBuffKey":"","_lifeType":"ALL_THE_TIME","_isRatio":false,"_filterIsInHand":false,"_enableMaxStackCount":true})).with("value",2.);
    assert!(run(&mut b, host, uid, &[add.clone(), add]));
    let v = &b.card(c).buffs;
    assert_eq!(v.len(), 1);
    assert_eq!((&*v[0].key, &*v[0].stack_key), ("owner", "pile"));
    let contains = act(
        "CheckContainsCardBuff",
        json!({"_target":"TARGET","_checkSourceUid":true,"_sourceType":"TARGET","_selectTargetHostOrToken":false,"_key":"owner","_readBuffKeyFromBlackboard":false}),
    );
    assert!(!run(&mut b, host, uid, &[contains]));
    for (number, left) in [("bad", 1), ("2", 1), (" 1 ", 0)] {
        let remove=act("FinishCardBuffsByKey",json!({"_cardBuffKey":"owner","_findAllCard":true,"_useUid":true,"_ignoreOwner":false,"_onlyOwner":false})).says("card_uid",number);
        assert!(run(&mut b, host, uid, &[remove]));
        assert_eq!(b.card(c).buffs.len(), left);
    }
}

#[test]
fn token_uses_its_own_stock_and_one_recharge_gate() {
    let mut r = linked(Policy::Queued);
    r.squad[1].token.as_mut().unwrap().recharge_once = true;
    let mut b = start(r);
    let host = deploy(&mut b, 1, ROAD);
    let t = b.token_card(host).unwrap();
    let token = deploy(&mut b, 2, WALL);
    assert_eq!(b.token_card(token), Some(t));
    assert_eq!(b.card(t).stock, 7);
    assert!(b.recharge(t, 1, false, false, None));
    assert!(!b.recharge(t, 2, false, false, Some(true)));
    assert_eq!((b.card(t).stock, b.card(t).max_stack), (8, 10));
    assert!(b.recharge(t, 2, true, false, Some(true)));
    assert_eq!(
        (b.card(t).stock, b.card(t).max_stack, b.card(t).queued),
        (10, 12, 2)
    );
}

#[test]
fn non_strict_is_not_free_and_build_data_outlive_draw() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let mut next = buff(
        "one",
        &[("buildable_type", 2.), ("not_valid_to_build", 1.)],
        false,
    );
    next.life = Lifetime::Next;
    next.advance = 1;
    b.add_card_buff(c, next);
    assert!(matches!(
        b.spawn_card(
            c,
            ROAD,
            1,
            Spawn {
                force: true,
                ..Default::default()
            }
        ),
        SpawnResult::Rejected
    ));
    let mut g = grant("s", "empty", 2);
    g.ignore_special = true;
    b.card_mut(c).grants.push(g);
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(
        c,
        ROAD,
        1,
        Spawn {
            free: true,
            ..Default::default()
        },
    ) else {
        panic!()
    };
    assert_eq!(b.character(id).advanced_build, 1);
    assert_ne!(b.character(id).build_condition.buildable & 2, 0);
    assert_eq!(b.card(c).advance, 0);
    b.finish_grants(c, "s");
    assert_eq!(b.character(id).deck_grants[0].key, "s");
    assert!(b.card(c).grants.is_empty());
}

#[test]
fn overlap_sources_count_and_leave_with_the_instance() {
    let mut r = two();
    r.squad[0].deployment.overlap.any = true;
    let mut b = start(r);
    let id = deploy(&mut b, 1, ROAD);
    let c = b.find_card(LOCAL, 2).unwrap();
    let key = b.card_data(c).member.character.clone();
    let options = &mut b.character_mut(id).build_condition.overlap;
    options.source(&key, 0, false);
    options.source(&key, 0, false);
    options.source(&key, 0, true);
    assert!(options.accepts(&key, 2, 1, false));
    options.source(&key, 0, true);
    assert!(!options.accepts(&key, 2, 1, false));
    options.source("", 2, false);
    assert!(options.accepts(&key, 2, 1, false));
    assert!(!options.accepts(&key, 3, 1, false));
    options.denied.insert(key.clone());
    assert!(!options.accepts(&key, 2, 1, false));
    assert!(b.character_data(id).deployment.overlap.uids.is_empty());
}

#[test]
fn tile_observers_and_prohibit_detach_by_identity() {
    struct Record(i32);
    impl TileHandler for Record {
        fn changed(&self, b: &mut BattleController, _: GridPosition, id: InstanceId, enter: bool) {
            let board = b.shared_data(id);
            let n = board.int("visits").unwrap_or(0);
            board.put(
                "visits",
                crate::engine::BlackboardValue::Number(
                    (10 * n + if enter { self.0 } else { self.0 + 2 }) as f32,
                ),
            );
        }
    }
    let mut b = start(two());
    let one: Arc<dyn TileHandler> = Arc::new(Record(1));
    let two: Arc<dyn TileHandler> = Arc::new(Record(2));
    // 29963BC keeps duplicates; live_tests exercises repeated registration separately.
    for h in [&one, &two] {
        b.tile_handler(ROAD, h, true);
    }
    let id = deploy(&mut b, 1, ROAD);
    assert_eq!(b.shared(id).board.int("visits"), Some(12));
    let a = install(
        &mut b,
        id,
        spec(crate::parts::ability::passive::Prohibit(vec![
            GridPosition { row: 1, col: 0 },
        ])),
    );
    b.tick_ability(&a, D);
    assert!(!b.extra_buildable(WALL, None));
    b.detach_ability(&a);
    assert!(b.extra_buildable(WALL, None));
    b.tile_handler(ROAD, &one, false);
    b.leave_character_tiles(id);
    assert_eq!(b.shared(id).board.int("visits"), Some(124));
}

/// 2B5E158–2B5E1E8: a missing key locates immediately, a normalized mesh birth takes one second.
#[test]
fn a_mesh_birth_without_a_clip_length_still_waits_for_its_normalized_second() {
    use crate::stage::prefab::shipped::Shipped;
    for (key, born) in [("trap_218_fttree", true), ("enemy_1236_bouncy", false)] {
        let mut r = two();
        r.squad[0].deployment.real_born = false;
        r.squad[0].combat.clips = (*Shipped::clips_without_legacy(key)).clone();
        let mut b = start(r);
        let id = deploy(&mut b, 1, ROAD);
        assert_eq!(b.clip_time(id, "Born"), None);
        assert_eq!(b.has_clip(id, "Born"), born);
        assert_eq!(b.unit(id).located, !born);
        if born {
            assert_eq!(b.character(id).born_remaining, Fp::from(1));
            for _ in 0..30 {
                b.on_tick(|_, _| {});
            }
            assert!(!b.unit(id).located);
            b.on_tick(|_, _| {});
            assert!(b.unit(id).located);
        }
    }
}

#[test]
fn a_specific_death_uses_the_units_clip_and_clone_keeps_its_own_card_and_rng() {
    let mut r = two();
    r.squad[0].deployment.specific_die = true;
    let mut b = start(r);
    let id = deploy(&mut b, 1, ROAD);
    let c = b.card_of(id).unwrap();
    let mut fork = b.clone();
    fork.add_card_buff(c, buff("copy", &[("value", 3.)], false));
    assert_eq!(fork.card_cost(c), b.card_cost(c) + 3);
    let (seconds, _) = fork.clip_time(id, "Die").unwrap();
    fork.unit_mut(id).recycle_delay = 8.;
    fork.request_state(id, crate::entity::Character::DEAD);
    assert_eq!(fork.unit(id).recycle_delay, seconds);
    assert_ne!(b.character(id).state(), crate::entity::Character::DEAD);
    assert_eq!(b.random_imp().value(), fork.random_imp().value());
}

#[test]
fn a_by_id_cast_uses_left_and_runs_actions_only_for_an_occupant() {
    use crate::engine::{
        action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType},
        context::Snapshot,
    };
    use crate::parts::ability::tile::{Action, ById, Tiles};
    #[derive(Debug)]
    struct Mark;
    impl ActionNode for Mark {
        fn allowed_source(&self) -> SourceType {
            ALL
        }
        fn execute(
            &self,
            b: &mut BattleController,
            _: NodeRef<'_>,
            _: Option<&BoardRef>,
            _: SourceType,
            s: &mut Snapshot,
        ) -> bool {
            let id = s.target.expect("an empty tile must not run this action");
            b.shared_data(id)
                .put("occupied", crate::engine::BlackboardValue::Number(1.));
            true
        }
    }
    let mut b = start(linked(Policy::Queued));
    let owner = deploy(&mut b, 1, ROAD);
    let key = b
        .card_data(b.token_card(owner).unwrap())
        .member
        .character
        .clone();
    let class = ById {
        base: Action {
            base: animated(),
            actions: ActionList::new(vec![Box::new(Mark)]),
        },
        key,
        via_host: false,
        direction: false,
        max: false,
        force: true,
        refresh: false,
        overlay: Some(Arc::default()),
        spawned: Arc::default(),
        way: 0,
    };
    let a = install(
        &mut b,
        owner,
        spec(Tiles {
            base: class,
            face: None,
            include: false,
            root: false,
        }),
    );
    let effects = b.ability_effects(&a);
    b.cast_on_tile(&a, WALL, &effects);
    let token = b.bottom(WALL).unwrap();
    assert_eq!(b.unit(token).direction, 3);
    assert_eq!(b.shared(owner).board.int("occupied"), None);
    b.cast_on_tile(&a, WALL, &effects);
    assert_eq!(b.shared(token).board.int("occupied"), Some(1));
    assert_eq!(b.bottom(WALL), Some(token));
}

#[test]
fn unity_random_is_refused_before_any_draw() {
    use super::super::node_tests::{act, refused};
    let (field, rule) = refused(act(
        "CreateDeckBuff",
        serde_json::json!({"_randomOneDeckCard":true}),
    ));
    assert_eq!(field, "_randomOneDeckCard");
    assert!(rule.contains("UnityEngine.Random"));
}

// DealWithFaceDirection 3046970 runs the animated step even with no tile, then applies force to the first tile.
#[test]
fn a_tile_faces_after_the_base_step_and_can_force_a_fixed_owner() {
    use crate::engine::ability::Face;
    use crate::parts::ability::tile::Tiles;
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    b.unit_mut(id).fixed = true;
    for force in [false, true] {
        let mut base = animated();
        base.force_face = force;
        base.face = Face::Target;
        let a = install(
            &mut b,
            id,
            spec(Tiles {
                base,
                face: Some(force),
                include: false,
                root: false,
            }),
        );
        b.unit_mut(id).face_to = (0., -1.);
        b.ability_mut(&a).cast.point = (4., 3.);
        b.face(&a);
        assert_eq!(
            b.unit(id).face_to,
            if force { (-1., 0.) } else { (0., -1.) }
        );
        b.ability_mut(&a).cast.tiles = vec![WALL, ROAD];
        b.face(&a);
        assert_eq!(b.unit(id).face_to, if force { (0., 1.) } else { (0., -1.) });
    }
}

#[test]
fn tile_cast_stops_at_finish_and_cleans_the_list() {
    use crate::entity::{AbilityRef, Effects};
    #[derive(Debug)]
    struct Stop;
    impl AbilityClass for Stop {
        fn cast_on_tile(
            &self,
            b: &mut BattleController,
            a: &AbilityRef,
            g: GridPosition,
            _: &Effects,
        ) {
            assert_eq!(g, ROAD);
            b.ability_mut(a).cast.active = false;
        }
    }
    let mut b = start(two());
    let id = deploy(&mut b, 1, ROAD);
    let a = install(
        &mut b,
        id,
        spec(crate::parts::ability::tile::Tiles {
            base: Stop,
            face: None,
            include: false,
            root: false,
        }),
    );
    b.ability_mut(&a).cast.active = true;
    b.ability_mut(&a).cast.tiles = vec![ROAD, WALL];
    assert!(b.cast_on_targets(&a, &b.ability_effects(&a)));
    b.clean(&a);
    assert!(b.ability(&a).cast.tiles.is_empty());
    let a = install(
        &mut b,
        id,
        spec(crate::parts::ability::tile::Tiles {
            base: crate::parts::ability::tile::ById {
                base: crate::parts::ability::tile::Action {
                    base: animated(),
                    actions: Default::default(),
                },
                key: "unlinked".into(),
                via_host: false,
                direction: false,
                max: false,
                force: false,
                refresh: false,
                overlay: None,
                spawned: Arc::default(),
                way: 0,
            },
            face: Some(true),
            include: false,
            root: false,
        }),
    );
    b.cast_on_tile(&a, WALL, &b.ability_effects(&a));
    assert!(b.bottom(WALL).is_none());
}

#[test]
fn skill_preview_runs_once_and_can_change_placement() {
    use super::super::{
        buff_service_tests::alone,
        node_tests::{act, run},
    };
    use crate::entity::{SkillBehaviour, SkillEvent};
    #[derive(Debug)]
    struct Free;
    impl SkillBehaviour for Free {
        fn event(&self, b: &mut BattleController, _: InstanceId, _: usize, event: SkillEvent) {
            if let SkillEvent::Dummy(c) = event {
                b.card_mut(c)
                    .buffs
                    .push(buff("preview", &[("dont_occupy_deploy_cnt", 1.)], false));
            }
        }
    }
    let mut b = super::super::skill_tests::alone("char_209_ardign", &[], |run| {
        run.squad[0]
            .skill
            .as_mut()
            .unwrap()
            .behaviours
            .push((Arc::new(Free), Default::default()));
    });
    let c = b.find_card(LOCAL, 1).unwrap();
    assert_eq!(
        b.card(c)
            .buffs
            .iter()
            .filter(|v| v.key == "preview")
            .count(),
        1
    );
    let id = super::super::skill_tests::only(&b);
    assert_eq!(b.game().unwrap().player(LOCAL).occupied, 0);
    assert_eq!(b.character(id).volume, 1);
    assert!(!b.character(id).dont_occupy);
    // Registration and unregistration each sample the flag, not the earlier debit.
    b.unregister_unit(id);
    assert_eq!(b.game().unwrap().player(LOCAL).occupied, -1);
    b.register_unit(id);
    let uid = b.put(id, None, alone("owner"));
    let exempt = act(
        "SetCharacterDontOccupyDeployCntFlag",
        serde_json::json!({"_targetType":"BUFF_OWNER","_isUnset":false}),
    );
    assert!(run(&mut b, id, uid, &[exempt]));
    assert!(b.character(id).dont_occupy);
    b.unregister_unit(id);
    assert_eq!(b.game().unwrap().player(LOCAL).occupied, 0);
}

#[test]
fn deck_aura_locks_and_revisits_active_sources_only() {
    use crate::entity::card::{Aura, DeckAura};
    struct Hook(i32);
    impl DeckAura for Hook {
        fn group(&self) -> &str {
            "limit"
        }
        fn priority(&self) -> i32 {
            self.0
        }
        fn enable(&self, b: &mut BattleController) {
            self.dirty(b);
        }
        fn disable(&self, b: &mut BattleController) {
            let c = b.find_card(LOCAL, 1).unwrap();
            b.card_board(c).remove("active");
        }
        fn dirty(&self, b: &mut BattleController) {
            let c = b.find_card(LOCAL, 1).unwrap();
            b.card_board(c).put(
                "active",
                crate::engine::BlackboardValue::Number(self.0 as f32),
            );
        }
    }
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let first: Aura = Arc::new(Hook(1));
    let second: Aura = Arc::new(Hook(2));
    b.deck_aura(LOCAL, first.clone(), true);
    b.deck_aura(LOCAL, second, true);
    assert_eq!(b.card_board(c).int("active"), Some(1));
    b.card_board(c).remove("active");
    b.recycle_card(c);
    b.update_deck(LOCAL, D);
    assert_eq!(b.card_board(c).int("active"), Some(1));
    b.deck_aura(LOCAL, first, false);
    assert_eq!(b.card_board(c).int("active"), None);
}

#[test]
fn a_preset_host_dying_does_not_recycle_its_queued_token() {
    let mut r = linked(Policy::Queued);
    r.squad[0].preset = true;
    r.squad[0].placed = Some(crate::stage::squad::Placed {
        alias: "guard".into(),
        tile: ROAD,
        direction: 1,
        hidden: true,
    });
    let mut b = start(r);
    assert!(b.predefined(Some("guard"), true));
    let host = b.bottom(ROAD).unwrap();
    let t = b.token_card(host).unwrap();
    let token = deploy(&mut b, 2, WALL);
    assert!(b.available_card(t));
    assert_eq!((b.card(t).deployed, b.card(t).remaining), (1, None));
    b.finish_me(host, Reason::HpZero);
    // OnHostRecycled 279DBB0 only lowers the host flag, not the deployed count.
    assert!(b.alive(token));
    assert!(!b.available_card(t));
    assert_eq!(
        b.spawn_card(
            t,
            ROAD,
            1,
            Spawn {
                free: true,
                force: true,
                ..Default::default()
            }
        ),
        SpawnResult::Rejected
    );
    assert_eq!((b.card(t).deployed, b.card(t).remaining), (1, None));
    assert_eq!(b.card(t).state, CardState::Ready);
}

#[test]
fn a_cost_timer_retains_its_fraction_and_the_rate_of_a_gone_source() {
    let mut r = two();
    r.period = Fp::from(1);
    let mut b = start(r);
    let source = deploy(&mut b, 1, ROAD);
    let other = deploy(&mut b, 2, WALL);
    b.set_side_cost(LOCAL, 0);
    b.update_cost(LOCAL, Fp::from_float(0.6));
    // 2733810, 27339D4: 0.4 of 1.0 becomes 0.2 of 0.5, not a ready timer.
    for direct in [true, false] {
        let mut copy = b.clone();
        if direct {
            copy.multiply_cost_period(source, 0.5);
        } else {
            copy.modify_cost_timer(source, Some((1, 0.5, false)));
        }
        assert_eq!(
            copy.game().unwrap().player(LOCAL).timer.period(),
            Fp::from_float(0.5)
        );
        copy.update_cost(LOCAL, Fp::from_float(0.199));
        assert_eq!(copy.game().unwrap().cost(), 0);
        copy.update_cost(LOCAL, Fp::from_float(0.001));
        assert_eq!(copy.game().unwrap().cost(), 1);
    }
    let old = crate::engine::ObjectPtr::new(&b, source);
    b.modify_cost_timer(source, Some((1, 0.5, true)));
    b.modify_cost_timer(other, Some((2, 4., false)));
    b.finish_me(source, Reason::Withdraw);
    advance_until(&mut b, |b| old.lock(b).is_none());
    b.modify_cost_timer(other, None);
    assert_eq!(
        b.game().unwrap().player(LOCAL).timer.period(),
        Fp::from_float(0.5)
    );
    assert!(b.game().unwrap().players.no_increase);
    b.multiply_cost_period(other, 3.);
    b.modify_cost_timer(other, None);
    assert_eq!(
        b.game().unwrap().player(LOCAL).timer.period(),
        Fp::from_float(1.5)
    );
}

#[test]
fn runtime_order_keeps_ties_and_cost_timer_keeps_progress() {
    let mut r = two();
    r.period = Fp::from(2);
    let mut b = start(r);
    let a = b.find_card(LOCAL, 1).unwrap();
    let c = b.find_card(LOCAL, 2).unwrap();
    let n = b.card_cost(a) - b.card_cost(c);
    b.add_card_buff(c, buff("tie", &[("value", n as f32)], false));
    b.sort_runtime(LOCAL);
    assert_eq!(b.hand(LOCAL).collect::<Vec<_>>(), [c, a]);
    let id = deploy(&mut b, 1, ROAD);
    b.set_side_cost(LOCAL, 0);
    b.update_cost(LOCAL, Fp::from(1));
    b.multiply_cost_period(id, 2.);
    b.update_cost(LOCAL, Fp::from(2));
    assert_eq!(b.game().unwrap().cost(), 1);
}
