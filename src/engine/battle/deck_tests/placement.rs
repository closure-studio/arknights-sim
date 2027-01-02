//! Boundary cases with supplied mode hooks, independent of stage selection.
use super::*;
use crate::entity::card::{Policy, TileEdit};
use serde_json::json;

fn device(name: &str, changes: serde_json::Value) -> Run {
    let mut fields = json!({"_sideType":1,"_cardPolicy":0,"_isInfinity":false,"_rechargeOnlyOnce":false,
        "_filterTag":[],"_tokenCanBeOverlapDontAddTileBuff":false,"_locateRangeOffset":{"x":0.,"y":0.},
        "_notShowInDeck":false,"_ignoreExcludeFromBattle":false,"_category":1,"_hideTileOptions":false,
        "_rewriteTileOptions":false,"_rewriteTileHeightTypeOnMode":false,"_rewriteTileHeightTypeOnModeBySelf":false,
        "_ignoreBlockAnyRoutes":false,"_disableRotateWhenDead":false,"_syncSpViaTiles":false,
        "_customInitHpRatio":false,"_customRecycleDelay":false,"_withdrawable":true,"_ignoreParentWithdrawable":false,
        "_initHpRatio":1.,"_overrideRecycleDelay":1.,"_hitRangeId":"","_blockRadiusSquare":0.125,"_alwaysBlockFreeOptimize":false});
    fields
        .as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    let read = crate::parts::unit::UNITS
        .iter()
        .find(|r| r.0.rsplit('.').next() == Some(name))
        .unwrap()
        .2;
    let class = super::super::search_tests::part(&fields, read);
    let mut run = linked(Policy::Default);
    run.squad[1].token = class.token_data().cloned();
    run.squad[1].class = class;
    run
}

#[test]
fn a_trap_can_set_swap_and_restore_its_live_cast_cost() {
    use crate::stage::prefab::registered_tests::skill_part;
    let (mut b, id) = super::super::skill_component_tests::charged();
    let set = shipped_act("trap_vtarsn_s_cost", "SetCastSkillCost");
    let trap = device("Trap", json!({})).squad[1].class.clone();
    let operator = std::mem::replace(&mut b.unit_mut(id).class, trap.clone());
    assert!(!perform(&mut b, id, 0, std::slice::from_ref(&set)));
    b.unit_mut(id).class = operator;
    b.skill_mut(id).class = skill_part("skchr_catap2_1", &[]).class;
    b.skill(id).class.clone().init(&mut b, id);
    assert!(!perform(&mut b, id, 0, std::slice::from_ref(&set)));
    b.unit_mut(id).class = trap;
    let before = b.game().unwrap().cost();
    let high = set.clone().but("_value", json!(before + 1));
    assert!(perform(&mut b, id, 0, &[high]));
    assert!(!b.skill_available(id));
    let swap = set.clone().but("_assignOldValueKey", json!("value"));
    let mut other = b.clone();
    assert!(perform(
        &mut other,
        id,
        0,
        &[swap.clone().with("value", 2.9), set]
    ));
    assert!(!other.skill_available(id));
    assert!(perform(&mut b, id, 0, &[swap.with("value", 2.9)]));
    assert!(b.skill_available(id));
    assert!(b.cast_skill(id, false));
    assert_eq!(b.game().unwrap().cost(), before - 2);
}

#[test]
fn wiring_rogue_token_positions_use_one_important_permutation() {
    use super::super::side_tests::DATA;
    use crate::{
        read::Log,
        stage::{BattleInput, Input, StoryState, squad::Placed},
    };
    let file =
        std::path::Path::new("data/gamedata/levels/obt/roguelike/ro5/dlc1/level_rogue5_1-1_dlc1.json");
    let level = Log::load(|log| log.json(file)).unwrap();
    let rule = level["runes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["key"] == "level_predefine_tokens_random_spawn_on_tile")
        .unwrap();
    let mut r = device("Trap", json!({}));
    let player = Input::default();
    let state = StoryState::cleared("main_00-01");
    let mut input = BattleInput::replay(&player, &state);
    input.runes = std::slice::from_ref(rule);
    let loaded = Run::load_with(&DATA.0, "main_00-01", &DATA.1, input).unwrap();
    r.stage.rules = loaded.stage.rules;
    let mut b = start(r);
    let mut tiles = [ROAD, WALL];
    tiles.sort_by_key(|g| (g.row, g.col));
    for (g, w) in tiles.into_iter().zip([1., 1000.]) {
        let t = b.tile_mut(g);
        t.key = "tile_dygmny_1".into();
        t.board
            .put("value", crate::engine::BlackboardValue::Number(w));
    }
    let mut expected = b.random_imp().clone();
    let order = expected.sort_by_weight(&[1., 1000.]);
    let r = Arc::make_mut(&mut b.running_game().run);
    let mut token = r.squad[1].clone();
    token.member.character = "trap_225_dysbox".into();
    token.placed = Some(Placed {
        tile: ROAD,
        direction: 1,
        hidden: true,
        alias: String::new(),
    });
    r.squad[1] = token.clone();
    token.member.character = "trap_223_dynbox".into();
    token.placed.as_mut().unwrap().tile = tiles[order[0]];
    r.squad.push(token);
    let rules = b.stage().rules.clone();
    rules.randomize_tokens(&mut b);
    assert_eq!(
        b.game().unwrap().run.squad[1].placed.as_ref().unwrap().tile,
        tiles[order[1]]
    );
    assert_eq!(b.random_imp().next(), expected.next());
}
#[test]
fn tile_entry_replaces_the_old_grant_before_overlap_and_birth() {
    use super::super::{
        ability_component_tests::grant, buff_tests::keys, modifier_tests::does,
        options_tests::asks, side_tests::events,
    };
    use crate::{engine::BuffEvent, stage::effects::Terrain, trace::Event};
    let mut run = two();
    for unit in &mut run.squad {
        unit.deployment.try_overlap = true;
    }
    run.stage.map.tile_mut(ROAD).terrain = Some(Arc::new(Terrain {
        options: asks(1, (true, true)),
        side: Some(BattleSide::Ally),
        clear: true,
        mode: 0,
        groups: vec![vec![grant("road", 5)]],
        enemy_switch: false,
    }));
    let mut b = start(run);
    let old = deploy(&mut b, 1, ROAD);
    assert!(keys(&b, old).contains(&"road"));
    does(&mut b, old, BuffEvent::OwnerOverlapped, move |b, s| {
        let new = s.target.unwrap();
        assert!(!keys(b, old).contains(&"road"));
        assert!(keys(b, new).contains(&"road"));
        assert!(!b.borned(new));
        assert!(!b.occupants(ROAD).any(|id| id == new));
        b.overwrite_raw(new, Attribute::Atk, Fp::from(77), true);
    });
    let new = b
        .create_runtime_instance(
            1,
            ROAD,
            1,
            LOCAL,
            Direct {
                force: true,
                ..Default::default()
            },
        )
        .unwrap();
    let own = b.instance_uid(new);
    assert!(events(&b).any(|e| matches!(e, Event::Panel { uid, slots, .. } if *uid == own && slots.int(Attribute::Atk) == 77)));
}

#[test]
fn opening_tile_buff_suppression_is_per_token() {
    use super::super::{
        buff_tests::{buff, keys},
        options_tests::asks,
    };
    use crate::{entity::BuffData, stage::effects::Terrain};
    for suppress in [false, true] {
        let mut run = device(
            "Trap",
            json!({"_tokenCanBeOverlapDontAddTileBuff":suppress}),
        );
        let grant = Arc::new(BuffData::from(buff("road", &[])));
        run.stage.map.tile_mut(ROAD).terrain = Some(Arc::new(Terrain {
            options: asks(7, (true, true)),
            side: Some(BattleSide::Ally),
            clear: true,
            mode: 0,
            groups: vec![vec![grant]],
            enemy_switch: false,
        }));
        let mut b = start(run);
        let id = b
            .create_runtime_instance(
                1,
                ROAD,
                1,
                LOCAL,
                Direct {
                    force: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(keys(&b, id).contains(&"road"), !suppress);
        struct Check;
        impl crate::parts::tile::TileHandler for Check {
            fn allows(
                &self,
                b: &BattleController,
                _: GridPosition,
                source: Option<(crate::engine::PlayerSide, usize)>,
            ) -> bool {
                assert_eq!(source, Some((LOCAL, 1)));
                assert_eq!(b.game().unwrap().run.squad[1].member.card, 0);
                false
            }
        }
        let mut no_card = b.clone();
        Arc::make_mut(&mut no_card.running_game().run).squad[1]
            .member
            .card = 0;
        let checker: crate::parts::tile::Handler = Arc::new(Check);
        no_card.build_checker(ROAD, &checker, true);
        assert!(!no_card.located_buildable(ROAD, id));
        b.leave_character_tiles(id);
        assert!(!keys(&b, id).contains(&"road"));
    }
}

// 2BBAC0C, 2BC2434: shared list, separate caps and separate alive checks.
#[test]
fn bound_traps_share_writes_not_sp_or_hit_tiles() {
    struct Bound;
    impl GameMode for Bound {
        fn bound_tiles(&self, _: &BattleController, _: GridPosition) -> Vec<GridPosition> {
            vec![ROAD, WALL]
        }
    }
    let mut b = start(device(
        "Trap",
        json!({"_syncSpViaTiles":true,"_hitRangeId":"x-5"}),
    ));
    b.mode = Arc::new(Bound);
    let spawn = |b: &mut BattleController, at| {
        b.create_runtime_instance(
            1,
            at,
            1,
            LOCAL,
            Direct {
                force: true,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let a = spawn(&mut b, ROAD);
    let other = spawn(&mut b, WALL);
    assert_eq!(
        b.bound_characters(b.character(a).sp_group.unwrap()),
        [a, other]
    );
    b.unit_mut(a).sp.max = 10;
    b.unit_mut(other).sp.max = 3;
    b.set_sp(a, Fp::from(5));
    assert_eq!(
        (b.unit(a).sp.value(), b.unit(other).sp.value()),
        (Fp::from(5), Fp::from(3))
    );
    b.unit_mut(other).hp = Fp::default();
    b.set_sp(a, Fp::from(2));
    assert_eq!(
        (b.unit(a).sp.value(), b.unit(other).sp.value()),
        (Fp::from(2), Fp::from(3))
    );
    let beside = GridPosition {
        col: ROAD.col + 1,
        ..ROAD
    };
    assert!(b.in_hit_range(a, None, beside));
    assert!(!b.in_hit_range(
        a,
        None,
        GridPosition {
            row: ROAD.row + 1,
            ..beside
        }
    ));
    b.set_direction(a, 2);
    assert_eq!(b.character(a).hit_tiles, b.footprint("x-5", ROAD, 2));
}

#[test]
fn a_resource_trap_refills_until_its_last_drop() {
    struct Stock;
    impl GameMode for Stock {
        fn resource_stock(&self, _: &BattleController, _: &str) -> Option<i32> {
            Some(2)
        }
        fn drop_item(&self, b: &mut BattleController, _: InstanceId) {
            b.running_game().players.deploy_delta += 1;
        }
    }
    let mut run = device("SandboxResTrap", json!({}));
    super::super::node_tests::learn(&mut run);
    let mut b = BattleController::with_game_mode(Arc::new(Stock), 0, 0);
    b.start_game(Arc::new(run));
    deploy(&mut b, 1, ROAD);
    let id = deploy(&mut b, 2, WALL);
    for left in [1, 0] {
        b.set_hp(id, Fp::default(), crate::engine::HpSwitches::default());
        assert_eq!(b.character(id).stock, left);
        assert_eq!(b.game().unwrap().players.deploy_delta, 2 - left);
        assert_eq!(b.alive(id), left > 0);
    }
}

// 2B65104: rejection at the new location does not revive the source.
#[test]
fn a_failed_move_returns_the_card_after_the_old_instance_left() {
    let mut b = start(two());
    let c = b.find_card(LOCAL, 1).unwrap();
    let id = deploy(&mut b, 1, ROAD);
    assert_eq!(
        b.move_like_respawn(id, WALL, 1, false, false),
        SpawnResult::Rejected
    );
    assert!(b.bottom(ROAD).is_none() && b.bottom(WALL).is_none());
    assert_eq!(b.card(c).state, CardState::Respawning);
    assert_eq!(b.card(c).finishes, 1);
}

// 2BBBC30: both missing roots still go through their registered write slot.
#[test]
fn prop_and_v3_damage_is_one_hit_not_the_requested_loss() {
    use crate::{
        engine::{Modifier, ObjectPtr, context::AttackInfo},
        entity::DamageType,
    };
    for name in ["PropLikeTrap", "SandboxV3ResTrap"] {
        let mut b = start(device(name, json!({})));
        deploy(&mut b, 1, ROAD);
        let id = deploy(&mut b, 2, WALL);
        assert_eq!(b.block_radius_square(id), 0.125);
        let hp = b.unit(id).hp;
        let info = AttackInfo::new(Fp::from(20), DamageType::Pure, Fp::from(1));
        let mut m = Modifier::damage(Fp::from(20), &info, None, ObjectPtr::new(&b, id));
        assert!(b.apply_modifier(id, &mut m, false));
        assert_eq!(m.real_delta, Fp::from(-1));
        assert_eq!(b.unit(id).hp, hp - Fp::from(1));
    }
}

// 299A078, 2998888, 2787858: a route rejection happens after the operation has succeeded. Every way from (2, 8) to
// (3, 0) goes through the tile, whose cost alone changes.
#[test]
fn a_cost_only_obstacle_rolls_back_to_the_original_but_keeps_post_cost() {
    const PASS: GridPosition = GridPosition { row: 2, col: 2 };
    for allowed in [false, true] {
        let mut run = device(
            "Trap",
            json!({"_rewriteTileOptions":true,"_ignoreBlockAnyRoutes":allowed}),
        );
        run.squad[1].combat.modes[0].tile = Some(TileEdit {
            obstacle: true,
            ..Default::default()
        });
        run.squad[1].deployment.buildable = 3;
        let mut b = start(run);
        let open = |b: &BattleController| b.stage().routes.all_reachable(b.map(), true, false);
        assert!(open(&b));
        deploy(&mut b, 1, ROAD);
        let before = b.game().unwrap().cost();
        let original = b.tile(PASS).buildable;
        b.running_game().stage.map.tile_mut(PASS).buildable = 3;
        b.running_game().players.deploy_delta = -4;
        let c = b.find_card(LOCAL, 2).unwrap();
        let from = b.trace().unwrap().len();
        let result = b.spawn_card(c, PASS, 1, Spawn::default());
        let rows = &b.trace().unwrap()[from..];
        let Event::Allocate { uid, .. } = rows[0].event else {
            panic!("expected a new allocation");
        };
        let recycled = rows
            .iter()
            .filter(|r| r.event == Event::CharRecycle { uid });
        assert_eq!(recycled.count(), usize::from(!allowed));
        assert_eq!((b.bottom(PASS).is_some(), open(&b)), (allowed, !allowed));
        assert_eq!(b.tile(PASS).cost, if allowed { 1000 } else { 1 });
        if !allowed {
            assert_eq!(result, SpawnResult::Succeeded(None));
            assert_eq!(b.tile(PASS).buildable, original);
            assert_eq!(b.game().unwrap().cost(), before - 4);
            assert_eq!(b.card(c).state, CardState::Ready);
        } else {
            let id = b.bottom(PASS).unwrap();
            let mut restored = b.clone();
            let tile = restored.tile_mut(PASS);
            tile.cost = 1;
            tile.buildable = original;
            restored.restore_tile(PASS);
            assert_eq!(restored.tile(PASS).cost, 1);
            // TopToken checks the live class, not the card's cached deployment data.
            restored.unit_mut(id).class = b.unit(b.bottom(ROAD).unwrap()).class.clone();
            restored.tile_mut(PASS).cost = 2;
            restored.restore_tile(PASS);
            assert_eq!(restored.tile(PASS).cost, 1);
            b.finish_me(id, Reason::Other);
            assert!(open(&b) && b.tile(PASS).cost == 1);
        }
    }
}

#[test]
fn a_block_free_trap_only_searches_when_forced() {
    let mut b = start(device("Trap", json!({"_alwaysBlockFreeOptimize":true})));
    let id = b
        .create_runtime_instance(1, ROAD, 1, LOCAL, Direct::default())
        .unwrap();
    let own = b.instance_uid(id);
    let from = b.trace().unwrap().len();
    for _ in 0..4 {
        b.tick_unit(id, D);
    }
    b.search_blockee_at_once(id);
    let searches: Vec<_> = b.trace().unwrap()[from..]
        .iter()
        .filter_map(|row| match row.event {
            Event::Search { uid, force } if uid == own => Some(force),
            _ => None,
        })
        .collect();
    assert_eq!(searches, [1]);
}

#[test]
fn a_failed_runtime_summon_recycles_its_allocation_once() {
    let mut run = device("Trap", json!({"_rewriteTileOptions":true}));
    run.squad[1].combat.modes[0].tile = Some(TileEdit {
        obstacle: true,
        ..Default::default()
    });
    let mut b = start(run);
    deploy(&mut b, 1, ROAD);
    // Occupied before BuildAsRuntimeInst, then a route blocked during LocateCharacter.
    let pass = GridPosition { row: 2, col: 2 };
    for (tile, built) in [(ROAD, false), (pass, true)] {
        let from = b.trace().unwrap().len();
        let result = b.create_runtime_instance(1, tile, 1, LOCAL, Direct::default());
        assert!(result.is_none());
        let rows = &b.trace().unwrap()[from..];
        let Event::Allocate { uid, .. } = rows[0].event else {
            panic!("expected a new allocation");
        };
        let deployed = rows.iter().any(|r| matches!(r.event, Event::Deploy { .. }));
        assert_eq!(deployed, built);
        let recycled: Vec<_> = rows
            .iter()
            .filter_map(|r| match r.event {
                Event::CharRecycle { uid } => Some(uid),
                _ => None,
            })
            .collect();
        assert_eq!(recycled, [uid]);
    }
}

#[test]
fn occupied_height_is_sampled_at_build_then_after_the_live_unit_tick() {
    for locked in [false, true] {
        let tags = if locked {
            vec!["is_height_unchangeable_trap"]
        } else {
            vec![]
        };
        let mut r = device(
            "Trap",
            json!({"_rewriteTileOptions":true,"_filterTag":tags}),
        );
        r.squad[1].combat.modes[0].tile = Some(TileEdit {
            highland: Some(true),
            rewrite_height: true,
            height: Some(0.5),
            ..Default::default()
        });
        let mut b = start(r);
        let place = |b: &mut BattleController, index| {
            let options = Direct {
                force: true,
                ..Default::default()
            };
            b.create_runtime_instance(index, ROAD, 1, LOCAL, options)
                .unwrap()
        };
        b.tile_mut(ROAD).height = 0.25;
        let trap = place(&mut b, 1);
        let top = place(&mut b, 0);
        let z = |b: &BattleController| [trap, top].map(|id| b.root_position(id)[2]);
        assert_eq!(z(&b), [-0.25, -0.75]);
        b.tile_mut(ROAD).rise = 0.125;
        assert_eq!(z(&b), [-0.25, -0.75]);
        for id in [trap, top] {
            b.tick_unit(id, D);
        }
        assert_eq!(z(&b), [-0.375, -0.875]);
        b.tile_mut(ROAD).overlap_height = Some(0.75);
        for id in [trap, top] {
            b.tick_unit(id, D);
        }
        assert_eq!(z(&b), [if locked { -0.375 } else { -0.625 }, -1.125]);
    }
}

#[test]
fn options_only_reapplies_trap_placement_not_a_mode_switch() {
    for (class, rewrite, mask, expected) in [
        ("Trap", false, 256, (256, 2)),
        ("Trap", true, 16, (8, 2)),
        ("Token", true, 1, (1, 0)),
    ] {
        let mut r = device(class, json!({"_rewriteTileOptions":true}));
        r.squad[1].combat.modes[0].tile = Some(TileEdit {
            buildable: Some(2),
            advanced: 8,
            rewrite_advanced: rewrite,
            ..Default::default()
        });
        let mut b = start(r);
        b.create_runtime_instance(1, ROAD, 1, LOCAL, Direct::default())
            .unwrap();
        b.tile_mut(ROAD).buildable = 0;
        b.refresh_options_only(ROAD, mask, b.bottom_trap(ROAD));
        let tile = b.tile(ROAD);
        assert_eq!((tile.conditions, tile.buildable), expected);
    }
}

#[test]
fn a_height_mode_switch_reapplies_the_selected_tokens_whole_placement() {
    for by_self in [true, false] {
        let mut r = device(
            "Token",
            json!({"_rewriteTileOptions":true,"_rewriteTileHeightTypeOnMode":true,
                "_rewriteTileHeightTypeOnModeBySelf":by_self,"_ignoreBlockAnyRoutes":true}),
        );
        r.squad[0].class = r.squad[1].class.clone();
        r.squad[0].token = r.squad[1].token.clone();
        r.squad[0].combat.modes[0].tile = Some(TileEdit {
            buildable: Some(3),
            passable: Some(1),
            ..Default::default()
        });
        let modes = &mut r.squad[1].combat.modes;
        modes[0].tile = Some(TileEdit::default());
        let mut next = modes[0].empty(1);
        next.tile = Some(TileEdit {
            buildable: Some(2),
            passable: Some(0),
            obstacle: true,
            advanced: 8,
            ..Default::default()
        });
        modes.push(next);
        let mut b = start(r);
        let place = Direct {
            force: true,
            ..Default::default()
        };
        let base = b.create_runtime_instance(0, ROAD, 1, LOCAL, place).unwrap();
        let top = b.create_runtime_instance(1, ROAD, 1, LOCAL, place).unwrap();
        assert_eq!(b.bottom(ROAD), Some(base));
        b.tile_mut(ROAD).buildable = 0;
        b.tile_mut(ROAD).conditions = 256;
        assert!(b.switch_ability_mode(top, 1, false, false, false));
        let tile = b.tile(ROAD);
        assert_eq!(tile.conditions, 256);
        assert_eq!(
            (tile.buildable, tile.passable, tile.cost),
            if by_self { (2, 0, 1000) } else { (3, 1, 1) }
        );
    }
}

#[test]
fn only_a_real_mode_switch_copies_the_raw_advanced_mask() {
    let run = super::super::ability_tests::load("main_09-08", &[]);
    let mut b = start(run);
    let id = b.predefined_character("trap_043_dupilr#4").unwrap();
    let at = b.grid(id);
    assert_eq!(b.tile(at).conditions, 1);
    assert!(b.switch_ability_mode(id, 0, true, false, false));
    assert_eq!(b.tile(at).conditions, 1);
    assert!(b.switch_ability_mode(id, 2, false, false, false));
    assert_eq!(b.tile(at).conditions, 0);
    b.finish_me(id, Reason::Other);
    assert_eq!(b.tile(at).conditions, 0);
}

#[test]
fn restoring_a_tile_uses_the_first_token_in_priority_order() {
    let mut r = device("Trap", json!({"_rewriteTileOptions":true}));
    r.squad[0].class = r.squad[1].class.clone();
    r.squad[0].token = r.squad[1].token.clone();
    for (i, unit) in r.squad.iter_mut().enumerate() {
        unit.deployment.try_overlap = true;
        unit.deployment.overlap.any = true;
        unit.deployment.overlap.priority = i as i32;
        unit.combat.modes[0].tile = Some(TileEdit {
            buildable: Some(if i == 0 { 3 } else { 2 }),
            ..Default::default()
        });
    }
    let mut b = start(r);
    let place = |b: &mut BattleController, index| {
        b.create_runtime_instance(
            index,
            ROAD,
            1,
            LOCAL,
            Direct {
                force: true,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let high = place(&mut b, 1);
    let low = place(&mut b, 0);
    assert_eq!(b.occupants(ROAD).collect::<Vec<_>>(), [low, high]);
    b.tile_mut(ROAD).buildable = 0;
    b.restore_tile(ROAD);
    assert_eq!(b.tile(ROAD).buildable, 3);
}

// 2BB9218: changing back does not send a second death notification.
#[test]
fn rally_death_is_only_the_switch_to_category_two() {
    use crate::engine::{BattleEvent, Listener};
    let mut b = start(device(
        "RallyPoint",
        json!({"_retainedBuffsWhenDead":[],"_showFullHpOnBorn":false}),
    ));
    deploy(&mut b, 1, ROAD);
    let id = deploy(&mut b, 2, WALL);
    let heard: Listener = Arc::new(move |b, (who, _)| {
        assert_eq!(who, Some(id));
        b.running_game().players.deploy_delta += 1;
    });
    b.events.listen(BattleEvent::RallypointDead, false, &heard);
    assert_eq!(b.character(id).category, 1);
    assert!(b.withdrawable(id));
    b.switch_category(id, 2);
    assert_eq!(b.character(id).category, 2);
    assert!(!b.withdrawable(id));
    assert!(!b.withdraw(id, false, false, true));
    b.switch_category(id, 1);
    assert!(b.withdrawable(id));
    assert_eq!(b.game().unwrap().players.deploy_delta, 1);
}

#[test]
fn footprint_keeps_table_order_while_boxes_use_row_order() {
    let mut battle = start(two());
    let tile = |(row, col)| GridPosition { row, col };
    let center = tile((2, 5));
    assert_eq!(
        battle.footprint("x-5", center, 0),
        [(2, 4), (1, 5), (2, 5), (3, 5), (2, 6)].map(tile)
    );

    let run = Arc::make_mut(&mut battle.running_game().run);
    for (key, row) in &mut run.ranges {
        let mut tiles = std::mem::take(&mut row.tiles);
        tiles.sort_by_key(|tile| (tile.row, tile.col));
        let sorted = RangeRow::new(tiles);
        assert_eq!(row.boxes, sorted.boxes, "{key}");
        *row = sorted;
    }
    assert_eq!(
        battle.footprint("x-5", center, 0),
        [(1, 5), (2, 4), (2, 5), (2, 6), (3, 5)].map(tile)
    );
}

// 2BAC608 checks the whole footprint at the edge, including on the forced-advanced path.
#[test]
fn giant_registers_the_actual_footprint_and_releases_each_cell() {
    let mut run = device(
        "GiantTrap",
        json!({"_rewriteTileOptionsOnAllLocateTiles":false,"_minBlockDistToTarget":1.}),
    );
    run.squad[1].deployment.extra_range = Some("x-4".into());
    let mut b = start(run);
    deploy(&mut b, 1, ROAD);
    let c = b.find_card(LOCAL, 2).unwrap();
    let opts = Spawn {
        ignore_advanced: true,
        ..Default::default()
    };
    for dir in 0..4 {
        assert!(!b.check_facing(c, GridPosition { row: 0, col: 0 }, dir, opts, true));
    }
    let at = GridPosition { row: 3, col: 2 };
    let id = b
        .create_runtime_instance(
            1,
            at,
            2,
            LOCAL,
            Direct {
                force: true,
                ..Default::default()
            },
        )
        .unwrap();
    let cells = b.footprint("x-4", at, 2);
    assert_eq!(cells.len(), 9);
    assert_eq!(b.character(id).occupied, cells);
    assert!(cells.iter().all(|&g| b.bottom(g) == Some(id)));
    b.finish_me(id, Reason::Other);
    assert!(cells.iter().all(|&g| b.bottom(g).is_none()));
}

// 26D79A0: the inactive entry stops pass two, not the first pass or the final hook.
#[test]
fn the_first_inactive_player_stops_only_the_second_preview() {
    use PlayerSide::{SideA, SideB};
    struct End;
    impl GameMode for End {
        fn preprocess_player_deck_list(&self, b: &mut BattleController) {
            b.running_game().players.deploy_delta = 7;
        }
    }
    let mut run = two();
    run.current = SideA;
    run.squad[1].side = SideB;
    let mut b = BattleController::with_game_mode(Arc::new(End), 0, 0);
    b.mark_player_active(SideA, false);
    b.start_game(Arc::new(run));
    // 2A2DCA0 still allocates both enemy templates after the first deck pass.
    assert_eq!(b.global_counter(), 2 + 2);
    assert_eq!(b.game().unwrap().players.deploy_delta, 7);
    assert_eq!(
        b.card(b.find_card(SideB, 2).unwrap()).state,
        CardState::None
    );
}

// 2734040 and 2734274. Stopping the timer differs from rejecting positive writes.
#[test]
fn negative_cost_slows_the_timer_and_locks_are_independent() {
    let mut r = two();
    r.period = Fp::from(1);
    let mut b = start(r);
    let id = deploy(&mut b, 1, ROAD);
    b.running_game().player_mut(LOCAL).min_cost = -4;
    b.set_side_cost(LOCAL, -5);
    let one = Fp::from(1);
    b.update_cost(LOCAL, one);
    assert_eq!(b.game().unwrap().cost(), -4);
    b.lock_cost_increasement(true, CostLockReason::DialogShow);
    b.lock_cost_increasement(true, CostLockReason::VaseMode);
    b.lock_cost_increasement(false, CostLockReason::VaseMode);
    b.update_cost(LOCAL, one);
    assert_eq!(b.game().unwrap().cost(), -4);
    b.lock_cost_increasement(false, CostLockReason::DialogShow);
    b.update_cost(LOCAL, one);
    assert_eq!(b.game().unwrap().cost(), -3);
    assert!(b.modify_cost_timer(id, Some((1, 2., true))));
    b.modify_cost(Some(id), 1);
    assert_eq!(b.game().unwrap().cost(), -3);
    assert_eq!(b.game().unwrap().player(LOCAL).timer.period(), Fp::from(2));
    assert!(b.modify_cost_timer(id, None));
    b.update_cost(LOCAL, Fp::from(4));
    assert_eq!(b.game().unwrap().cost(), -1);
    b.finish_game(crate::engine::GameResult::Win, false, None);
    assert!(!b.modify_cost_timer(id, Some((1, 2., true))));
    assert!(!b.modify_cost_timer(id, None));
    assert!(!b.multiply_cost_period(id, 3.));
    assert_eq!(b.game().unwrap().player(LOCAL).timer.period(), one);
}

// 2BEF0F4, 2BEF2EC and 2791168: success in the mode only replaces occupation.
#[test]
fn occupation_cannot_bypass_the_other_gates() {
    struct Accept;
    impl GameMode for Accept {
        fn check_occupation(
            &self,
            _: &BattleController,
            _: GridPosition,
            _: u8,
            _: bool,
            _: (PlayerSide, u32),
        ) -> Option<bool> {
            Some(true)
        }
        fn dynamic_buildable(
            &self,
            _: &BattleController,
            group: i32,
            _: GridPosition,
            _: u8,
            _: bool,
        ) -> bool {
            assert_eq!(group, 1);
            true
        }
    }
    let mut b = start(two());
    b.mode = Arc::new(Accept);
    let c = b.find_card(LOCAL, 1).unwrap();
    let check = |b: &BattleController| b.check_facing(c, WALL, 1, Spawn::default(), false);
    assert!(!check(&b));
    b.card_board(c).put(
        "allow_build_type_include_none_by_ability",
        crate::engine::BlackboardValue::Number(1.),
    );
    assert!(check(&b));
    b.card_mut(c).condition.tile_key = Some("wrong".into());
    assert!(!check(&b));
    let mut skipped = buff("two", &[("dynamic_build_condition_mask", 2.)], false);
    skipped.checker = Some(|_, _, _| panic!("higher group took precedence"));
    let mut deny = buff("one", &[("dynamic_build_condition_mask", 1.)], false);
    deny.checker = Some(|_, _, _| false);
    b.add_card_buff(c, skipped);
    b.add_card_buff(c, deny);
    assert!(!check(&b));
}

// The six inline conditions that have no record in the selected export.
#[test]
fn inline_conditions_are_evaluated_on_the_current_cell() {
    let mut b = start(linked(Policy::Default));
    let c = b.find_card(LOCAL, 2).unwrap();
    b.tile_mut(ROAD)
        .board
        .put("tag", crate::engine::BlackboardValue::String("ok".into()));
    let host = deploy(&mut b, 1, ROAD);
    let test = |b: &mut BattleController, name: &str, v: serde_json::Value, manual: bool| {
        let read = crate::parts::tile::BUILD_CONDITIONS
            .iter()
            .find(|r| r.0 == name)
            .unwrap()
            .1;
        let q = &mut b.card_mut(c).condition;
        q.conditions = vec![read(&v).unwrap()];
        q.try_overlap = true;
        q.buildable = 3;
        b.check_facing(
            c,
            ROAD,
            1,
            Spawn {
                manual,
                ..Default::default()
            },
            false,
        )
    };
    assert!(test(
        &mut b,
        "FilterByTileEnemy",
        json!({"_checkNotContainsId":true,"_enemyIds":["absent"]}),
        false
    ));
    assert!(test(
        &mut b,
        "FilterByTileBlackboard",
        json!({"_blackboardKey":"tag","_value":"ok"}),
        false
    ));
    assert!(!test(
        &mut b,
        "OverlapCharacterCondition",
        json!({"_checkOverlapHost":true,"_checkExcludeBuffKey":false}),
        false
    ));
    assert!(test(
        &mut b,
        "CloseToAdvancedMaskTile",
        json!({"_rangeId":"x-4","_mask":"NONE"}),
        false
    ));
    assert!(!test(&mut b, "MlyssWtrmanCondition", json!({}), true));
    assert!(test(&mut b, "MlyssWtrmanCondition", json!({}), false));
    assert!(test(&mut b, "Kalts2TokenBuildCondition", json!({}), false));
    b.character_mut(host).card_uid = 42;
    assert!(!test(&mut b, "Kalts2TokenBuildCondition", json!({}), false));
}

// 2B6171C and 314A798: a live host wins; its card still supplies the value after withdrawal.
#[test]
fn host_lookup_and_the_attack_snapshot_have_different_lifetimes() {
    use super::super::search_tests::{Finder, selector};
    let mut b = start(linked(Policy::Default));
    let host = deploy(&mut b, 1, ROAD);
    let token = deploy(&mut b, 2, WALL);
    let by_link = Finder::new(
        selector(
            "TokenOrHostSelector",
            serde_json::json!({"_maxTargetNum":1,"_checkBuff":false}),
        ),
        vec![],
    );
    assert_eq!(by_link.found(&b, host), [token]);
    assert!(by_link.found(&b, token).is_empty());
    assert_eq!(b.fetch_host(token), Some(host));
    let original = b
        .card(b.card_of(host).unwrap())
        .snapshot
        .get(Attribute::Atk);
    b.overwrite_raw(host, Attribute::Atk, Fp::from(12), true);
    assert_eq!(b.host_attack(token), Some(Fp::from(12)));
    b.finish_me(host, Reason::Withdraw);
    assert_eq!(b.fetch_host(token), None);
    assert_eq!(b.host_attack(token), Some(original));
}

// 2B610D0 and 2787858: placement sees the previous flags and charging sees the new price.
#[test]
fn manual_flags_and_price_are_observed_at_different_steps() {
    struct Reprice;
    impl GameMode for Reprice {
        fn tile_change(
            &self,
            b: &mut BattleController,
            id: InstanceId,
            _: GridPosition,
            enter: bool,
        ) {
            if enter {
                assert!(!b.character(id).manual);
            }
        }
        fn on_card_spawned(&self, b: &mut BattleController, id: InstanceId) {
            assert!(b.character(id).manual);
            let c = b.card_of(id).unwrap();
            assert_eq!(b.character(id).deploy_cost, 30);
            b.card_mut(c).delta -= 2;
        }
    }
    let mut b = start(two());
    b.mode = Arc::new(Reprice);
    let c = b.find_card(LOCAL, 1).unwrap();
    b.card_mut(c).delta = 30 - b.card_cost(c);
    let result = b.spawn_card(
        c,
        ROAD,
        1,
        Spawn {
            manual: true,
            ..Default::default()
        },
    );
    assert!(matches!(result, SpawnResult::Succeeded(Some(_))));
    assert_eq!(b.game().unwrap().cost(), 71);
}

/// 2BB79FC, 2BB7C54, 2BB8408: once, everybody of the side of the enemies whom it can block, by their UID and
/// whatever their volume. One of them that is on the other side is not there for it.
#[test]
fn a_cage_takes_the_side_of_the_enemies_by_their_uid() {
    let mut run = device("PropLikeStaticBlockToken", json!({}));
    let level = super::super::ability_tests::load("main_00-01", &[]);
    (run.stage, run.enemies) = (level.stage, level.enemies);
    for enemy in &mut run.enemies {
        enemy.panel.set(Attribute::MoveSpeed, Fp::from_float(0.01));
    }
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().count() >= 4);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    let uids: Vec<_> = ids.iter().map(|&id| b.instance_uid(id)).collect();
    assert!(uids.is_sorted());
    // The last one of the table takes the place of the first.
    b.suicide(ids[0], false, true);
    b.switch_side(ids[1], BattleSide::Ally);
    for &id in &ids[1..] {
        b.set_position(id, (5.3, 3.));
        b.update_current_tile(id, false);
        b.enemy_mut(id).volume = 100;
    }
    let found = b.tables().of_side(BattleSide::Enemy).to_vec();
    assert!(
        !found.is_sorted_by_key(|&id| b.instance_uid(id)),
        "{found:?}"
    );
    let direct = Direct {
        force: true,
        ..Default::default()
    };
    let cage = b
        .create_runtime_instance(1, ROAD, 1, LOCAL, direct)
        .unwrap();
    let class = Arc::clone(&b.unit(cage).class);
    class.search_blockee(&mut b, cage, true);
    let taken = b.blocked_by(cage);
    assert_eq!(taken, ids[2..]);
    assert_eq!((class.block_cnt(&b, cage), b.blocker(ids[1])), (200, None));
    // Who comes later is not looked for.
    b.switch_side(ids[1], BattleSide::Enemy);
    class.search_blockee(&mut b, cage, false);
    assert_eq!(b.blocked_by(cage), taken);
}
