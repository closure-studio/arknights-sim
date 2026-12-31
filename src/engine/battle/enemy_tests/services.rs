use super::super::buff_service_tests::alone;
use super::super::node_tests::{run, shipped_act};
use super::*;
use crate::engine::{
    By, GameMode, UnitClass,
    ability::Channel,
    scheduler::{MAIN, Options},
};
use crate::stage::prefab::shipped::{enemy_class, shipped_selector};
use crate::stage::route::RouteRef;

#[test]
fn host_and_token_selectors_follow_the_live_uid() {
    let (mut b, [owner, child]) = slimes(|_, _| {});
    b.enemy_mut(child).host_uid = b.instance_uid(owner);
    for (from, to, key, path) in [
        (owner, child, "enemy/enemy_1599_dctwch", 5672943029819523006),
        (
            child,
            owner,
            "enemy/enemy_1139_hologc",
            -6209654930211454624,
        ),
    ] {
        let mut searches = (*b.unit(from).searches).clone();
        let slot = shipped_selector(key, path, &mut searches);
        b.unit_mut(from).searches = Arc::new(searches);
        b.set_up_searches(from);
        let s = b.unit(from).selectors[slot.0].clone();
        assert_eq!(b.find_targets(&s).unwrap(), [to]);
        assert!(b.selector_holds(&s, to));
        assert!(!b.selector_holds(&s, from));
    }
}

/// Unit.FetchHost is virtual: that of an enemy 2B7FE50 asks whether it was summoned and searches both sides.
#[test]
fn nodes_find_the_host_of_a_summoned_enemy() {
    let (mut b, [host, child]) = slimes(|_, _| {});
    b.enemy_mut(child).host_uid = b.instance_uid(host);
    b.put(host, None, alone("trap_ac_controller_mark"));
    b.put(host, None, alone("dctwch_summon_counter"));
    let own = b.put(child, Some(child), alone("own"));
    let ask = shipped_act("acsgnt[bond-buff]", "CheckHostContainsBuff");
    let end = shipped_act("dctwch_summoned_lifecycle", "FinishBuffsById");
    let acts = [ask, end];
    for summoned in [false, true] {
        b.enemy_mut(child).options.summon = summoned;
        assert_eq!(run(&mut b, child, own, &acts[..1]), summoned);
        assert_eq!(run(&mut b, child, own, &acts[1..]), summoned);
        b.finish_buffs(host);
        let left = b.enabled_buffs(host, "dctwch_summon_counter", By::Anyone);
        assert_eq!(left.count(), usize::from(!summoned));
    }
}

#[test]
fn finish_detaches_the_mode_attack_restored_after_clearing_abilities() {
    use crate::engine::{BattleEvent, Listener};
    let (mut b, [id, _]) = slimes(|_, _| {});
    let attack = b.raw_channel(id, Channel::Combat).unwrap();
    let restored = attack.clone();
    let restore: Listener = Arc::new(move |b, _| {
        assert!(!b.ability(&restored).attached);
        b.attach_ability(&restored, id, false);
        assert!(b.ability(&restored).attached);
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::Finish, false, &restore);
    let check: Listener = Arc::new(move |b, (who, _)| {
        if who == Some(id) {
            assert!(!b.ability(&attack).attached);
        }
    });
    b.events.listen(BattleEvent::UnitFinish, false, &check);
    b.finish_me(id, Reason::Other);
}

#[test]
fn unbalance_replaces_the_attack_before_its_marker() {
    let (mut b, id) = hound();
    b.play_at_speed(id, "Attack", 1.).unwrap();
    b.tick_animation(id, 0.5);
    let mut walking = b.clone();
    let events = brought(&mut b, id, &[UnitEvent::Attack]);
    b.knock_back(id, RIGHT, FORCES[4], true);
    assert_eq!(state(&b, id), EnemyState::Unbalance);
    b.tick_animation(id, 0.2);
    assert!(events.lock().unwrap().is_empty());
    assert_eq!(&*b.unit(id).playback.as_ref().unwrap().face.name, "Default");
    let events = brought(&mut walking, id, &[UnitEvent::Attack]);
    walking.tick_animation(id, 0.2);
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[test]
fn a_ball_enters_unbalance_rolling_with_its_rigidbody() {
    use crate::stage::prefab::shipped::Shipped;
    for (x, clip) in [(-1., "Move2"), (0., "Move"), (1., "Move")] {
        let (mut b, id) = hound();
        b.unit_mut(id).class = enemy_class("enemy/enemy_4017_muinbl");
        b.unit_mut(id).clips = Shipped::clips("enemy_4017_muinbl");
        b.enemy_mut(id).forced.velocity = (x, 1.);
        b.request_state(id, EnemyState::Unbalance as i32);
        assert_eq!(&*b.unit(id).playback.as_ref().unwrap().face.name, clip);
    }
}

#[test]
fn physical_assignment_and_solid_policy_belong_to_one_enemy() {
    use crate::entity::{TalentInstance, TalentSpec};
    let unit = enemy_class("enemy/enemy_10111_ymgpck");
    let (mut b, [id, other]) = slimes(|r, i| r.enemies[i].class = unit);
    b.unit_mut(other).class = class("Torappu.Battle.Enemy");
    let solid = b.enemy(id).body.solid.unwrap();
    let class = crate::stage::prefab::shipped::marbles_talent();
    let mut data = super::super::ability_component_tests::assignment();
    Arc::make_mut(&mut data.board).put("restitution_factor", BlackboardValue::Number(0.5));
    Arc::make_mut(&mut data.board).put("friction_factor", BlackboardValue::Number(0.3));
    let spec = TalentSpec {
        key: Default::default(),
        path: 0.into(),
        class,
        ability: None,
        trigger: None,
        grants: vec![],
        mode: None,
        dummy: false,
        raw: data.board.clone(),
        data,
    };
    b.unit_mut(id).talents = vec![TalentInstance::new(spec)];
    let initial = b.places.part(id, 0);
    b.register_physics(id);
    let active = b.places.part(id, 0);
    b.reset_physics(id);
    b.reset_physics(other);
    assert_eq!(initial, active);
    assert_eq!(b.places.part(id, 0), active);
    assert!(b.places.part(other, 0).len() < active.len());
    let mut fork = b.clone();
    fork.assign_talents(id, false, None);
    let material = fork.enemy(id).solid().unwrap().material;
    assert_eq!((material.bounce, material.friction), (0.5, 0.3));
    fork.end_pull(id, ObjectPtr::new(&fork, other));
    assert_eq!(fork.enemy(id).solid().unwrap().material.bounce, 0.5);
    assert_eq!(
        b.enemy(id).solid().unwrap().material.bounce,
        solid.material.bounce
    );
    assert!(fork.enemy(other).solid().is_none());
    assert_eq!(
        fork.enemy(other).body.solid.unwrap().material.bounce,
        solid.material.bounce
    );
    assert!(
        !UNITS
            .iter()
            .any(|(name, ..)| name.ends_with(".RacingEnemy"))
    );
}
#[test]
fn a_solid_child_notifies_its_attached_ability_even_without_another_unit() {
    use super::super::ability_component_tests::install;
    use crate::engine::ability::AbilityClass;
    use crate::entity::{AbilityRef, ObstacleKey};
    #[derive(Debug)]
    struct Count;
    impl AbilityClass for Count {
        fn solid_contact(&self, b: &mut BattleController, a: &AbilityRef) {
            b.ability_mut(a).cast.spells += 1;
        }
    }
    let (mut b, [one, other]) = slimes(|_, _| {});
    let tree = crate::stage::prefab::colliders::enemy_tree("enemy_1236_bouncy_3");
    let [a, peer] = [one, other].map(|id| {
        Arc::make_mut(&mut b.unit_mut(id).combat).tree = tree.clone();
        let mut part = spec(Count);
        part.path = 5611112594886837140;
        install(&mut b, id, part)
    });
    let elsewhere = install(&mut b, one, spec(Count));
    b.enter_collisions(vec![
        (one, ObstacleKey::Border(0)),
        (one, ObstacleKey::Aura(1, 2, 0)),
        (one, ObstacleKey::Unit(b.instance_uid(other))),
    ]);
    b.detach_ability(&a);
    b.enter_collisions(vec![(one, ObstacleKey::Wall(0))]);
    assert_eq!(
        [a, peer, elsewhere].map(|a| b.ability(&a).cast.spells),
        [3, 1, 0]
    );
}
#[test]
fn a_dynamic_pair_enters_once_and_reports_both_sides() {
    use crate::entity::{Frame, Material, Solid};
    #[derive(Debug)]
    struct Disc;
    impl UnitClass for Disc {
        fn only_unbalanced(&self) -> bool {
            false
        }
        fn collision_enter(&self, b: &mut BattleController, id: InstanceId, other: InstanceId) {
            assert_eq!(b.enemy(id).host_uid, 0);
            b.enemy_mut(id).host_uid = b.instance_uid(other);
        }
    }
    let (mut b, ids) = slimes(|_, _| {});
    for (i, id) in ids.into_iter().enumerate() {
        b.unit_mut(id).class = Arc::new(Disc);
        let e = b.enemy_mut(id);
        e.place((i as f32, 10.));
        e.body.solid = Some(Solid::circle(
            &Frame::BODY,
            (0., 0.),
            0.5,
            Material::default(),
            30,
        ));
        e.forced.velocity = (if i == 0 { 2. } else { 0. }, 0.);
    }
    b.simulate_physics(0.125);
    b.simulate_physics(0.125);
    for (i, id) in ids.into_iter().enumerate() {
        assert_eq!(b.enemy(id).host_uid, b.instance_uid(ids[1 - i]));
        assert_eq!(b.enemy(id).forced.velocity, (1., 0.));
    }
}
#[test]
fn height_offset_writes_now_or_on_the_next_tick() {
    let (mut b, id) = hound();
    let uid = b
        .add_buff(id, None, buff("height", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let offset = shipped_act("trap_sea_drown[enemy]", "AddHeightOffsetToSpine").with("value", 1.);
    b.enemy_mut(id).height.target = 3.;
    let before = b.enemy(id).high;
    let mut fork = b.clone();
    assert!(run(
        &mut b,
        id,
        uid,
        &[offset
            .clone()
            .but("_instant", json!(true))
            .but("isSet", json!(true))]
    ));
    assert_eq!((b.enemy(id).height.target, b.enemy(id).high), (1., -1.));
    assert!(run(&mut fork, id, uid, &[offset]));
    assert_eq!(
        (fork.enemy(id).height.target, fork.enemy(id).high),
        (2., before)
    );
    fork.update_height(id);
    assert_ne!(fork.enemy(id).high, before);
    let tile = b.root_tile(id).unwrap();
    Arc::make_mut(&mut b.enemy_mut(id).prefab).height = 4.;
    b.running_game().stage.map.tile_mut(tile).height = 1.;
    let root = shipped_act("trap_dhdcr_ctrl", "AdjustEnemyHeightToRootTile");
    assert!(run(&mut b, id, uid, &[root]));
    assert_eq!((b.enemy(id).height.target, b.enemy(id).high), (-5., 5.));
}
#[test]
fn anonymous_preview_restores_the_route_after_the_notice() {
    let (mut b, id) = hound();
    let uid = b
        .add_buff(id, None, buff("preview", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let from = b.grid(id);
    let mut data = (*b.cursor(main_of(id)).data).clone();
    let start = data.end;
    assert_ne!(start, from);
    data.start = start;
    data.checkpoints.clear();
    let route = b.generate_route(data);
    b.reassign_route(id, route.clone(), 0);
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let notices = seen.clone();
    let way = route.clone();
    let listen: crate::engine::Listener = Arc::new(move |b, (p, _)| {
        let p = p.unwrap();
        assert_eq!(b.stage().routes.get(&way).data.start, from);
        assert_eq!(b.route_preview(p).position, from.center());
        notices.lock().unwrap().push(ObjectPtr::new(b, p));
    });
    b.events
        .listen(crate::engine::BattleEvent::PreviewCreated, false, &listen);
    let act = shipped_act("enemy_frgzac_trace", "CreatePreviewCursor");
    assert!(run(&mut b, id, uid, &[act]));
    assert_eq!(b.stage().routes.get(&route).data.start, start);
    let preview = seen.lock().unwrap()[0];
    let fork = b.clone();
    advance_until(&mut b, |b| preview.lock(b).is_none());
    assert!(preview.lock(&fork).is_some());
    assert_eq!(seen.lock().unwrap().len(), 1);
}
#[test]
fn nearest_routes_use_the_live_grid_and_do_not_change_a_siblings_cursor() {
    let (mut b, [id, other]) = slimes(|_, _| {});
    let uid = b
        .add_buff(id, None, buff("nearest", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let old = b.cursor(main_of(id)).route.clone();
    b.reassign_route(other, old.clone(), 1);
    let start = shipped_act("dctthf_flee_state", "EnemyChangeRouteToStartTile");
    assert!(run(&mut b, id, uid, &[start]));
    assert_ne!(b.cursor(main_of(id)).route, old);
    assert!(
        b.map()
            .tile(b.cursor(main_of(id)).data.end)
            .key
            .contains("tile_start")
    );
    let fork = b.clone();
    let end = shipped_act("aglina_m2_a[end_tile]", "EnemyChangeRouteToEndTile");
    assert!(run(&mut b, id, uid, &[end]));
    assert!(
        b.map()
            .tile(b.cursor(main_of(id)).data.end)
            .key
            .contains("tile_end")
    );
    assert_ne!(
        b.cursor(main_of(id)).data.end,
        fork.cursor(main_of(id)).data.end
    );
    assert_eq!(b.cursor(main_of(other)).index, 1);
}
#[test]
fn triggered_skill_uses_the_block_state_not_the_attack_state() {
    use super::super::{
        ability_component_tests::basic,
        projectile_tests::{arrow, shooter},
        side_tests::events,
    };
    use crate::{
        entity::{BattleSide, TargetSource},
        trace::Event,
    };
    let tile = at(3, 5);
    let mut run = super::super::side_tests::load(&[(SPOT, tile)], &[(1, 0, 1)], BattleSide::Enemy);
    let own = template(&run, SLIME);
    let mut shot = basic();
    shot.base.source = TargetSource::Input;
    shot.base.include = true;
    shot.base.base.event = true;
    shot.base.only_last = true;
    shot.base.ends[0] = "Idle".into();
    teach(&mut run, own, idle(0.), |s| {
        s.key = "hpRecover".into();
        s.ranged = true;
    });
    teach(
        &mut run,
        own,
        spec(shooter(shot, arrow("windup", 1., 1.))),
        |s| {
            s.ranged = true;
            s.melee = false;
        },
    );
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.enemies().count() >= 2 && b.bottom(tile).is_some_and(|id| b.unit(id).located)
    });
    let id = find(&b, SLIME).unwrap();
    let spot = b.bottom(tile).unwrap();
    let other = b.enemies().find(|&(i, _)| i != id).unwrap().0;
    let attack = b.enemy(id).skills[1].ability.clone();
    assert!(b.trigger_enemy_skill(id, 1, Some(spot), false));
    assert!(b.ability(&attack).cast.predelay && !b.in_combat(id));
    let aura = shipped_act("enemy_izklst_aura", "TriggerEnemySkill");
    assert_ne!(
        b.put(
            other,
            Some(id),
            with(buff("aura", &[]), &[(BuffEvent::OwnerFinish, vec![aura])])
        ),
        0
    );
    for blocked in [false, true] {
        let mut b = b.clone();
        if blocked {
            b.set_position(id, tile.center());
            b.add_blockee(spot, id);
        }
        assert_eq!(b.in_combat(id), blocked);
        assert_eq!(state(&b, id), EnemyState::Attack);
        let mut ending = b.clone();
        ending.unit_mut(id).playback = None;
        assert!(ending.interrupt_ability(&attack));
        b.finish_me(other, Reason::HpZero);
        assert_eq!(b.enemy(id).skills[0].used, 1);
        assert_eq!(b.ability(&attack).cast.active, blocked);
        assert_eq!(ending.unit(id).playback.is_some(), !blocked);
        b.emit(UnitEvent::Attack, id, crate::engine::Arg::Nothing);
        run_for(&mut b, 2);
        assert_eq!(
            events(&b).any(|e| matches!(e, Event::Launch { key, .. } if key == "windup")),
            blocked
        );
    }
}

#[test]
fn triggered_skill_does_not_interrupt_combat_after_release() {
    let (mut b, spot, id) = fight(|run, own| {
        teach(run, own, idle(0.), |s| {
            s.key = "hpRecover".into();
            s.ranged = true;
            s.initial = 1000.;
        });
    });
    let combat = b.raw_channel(id, Channel::Combat).unwrap();
    advance_until(&mut b, |b| b.ability(&combat).cast.active);
    let uid = b
        .add_buff(id, Some(id), buff("aura", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let action = shipped_act("enemy_izklst_aura", "TriggerEnemySkill");
    b.enemy_mut(id).skills[0].timer.remaining = Fp::default();
    for released in [false, true] {
        let mut b = b.clone();
        if released {
            b.remove_blockee(spot, id);
        }
        assert_eq!(state(&b, id), EnemyState::Combat);
        assert!(run(&mut b, id, uid, std::slice::from_ref(&action)));
        assert_eq!(b.ability(&combat).cast.active, released);
        assert_eq!(b.enemy(id).casted[1], Some(combat.clone()));
    }
}

#[test]
fn enemy_commands_apply_to_the_selected_units() {
    use super::super::node_tests::act;
    let (mut b, [id, other]) = slimes(|_, _| {});
    let uid = b
        .add_buff(id, None, buff("node", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let volume =
        shipped_act("enemy_dssalr_blockvolume", "AddEnemyBlockVolume").with("block_volume", 2.);
    assert!(run(&mut b, id, uid, &[volume]));
    assert_eq!(b.enemy(id).volume_addition, -2);
    let places = [place(&b, id), place(&b, other)];
    let swap = act(
        "Transport",
        json!({"_sourceType":"SOURCE","_targetType":"TARGET","_isBidirectional":true}),
    );
    let mut snap = Snapshot {
        target: Some(id),
        source: Some(other),
        ..b.snapshot()
    };
    assert!(run_as(&mut b, &[swap], BUFF, &mut snap));
    assert_eq!([place(&b, other), place(&b, id)], places);
    let (mut b, id) = hound_as(|run, i| {
        teach(run, i, idle(0.), |s| {
            s.key = "PoisonRelease".into();
            s.initial = 1000.;
            s.ranged = true;
            s.melee = false;
        })
    });
    run_for(&mut b, 2);
    let uid = b.add_buff(id, None, buff("ask", &[])).unwrap().unwrap().uid;
    let cast = shipped_act("smephi_t[poison]", "TriggerEnemySkill");
    assert!(run(&mut b, id, uid, &[cast]));
    assert_eq!(state(&b, id), EnemyState::Attack);
}

struct Carnival(RouteRef);
impl crate::engine::env::Component for Carnival {}
impl crate::engine::env::Manager for Carnival {
    fn route(&self, _: &BattleController, _: crate::engine::env::Part) -> Option<RouteRef> {
        Some(self.0.clone())
    }
}
#[test]
fn a_runtime_key_is_not_the_route_or_its_cursor() {
    let (mut b, [id, other]) = slimes(|_, _| {});
    let own = main_of(id);
    let source = (*b.cursor(own).data).clone();
    let serial = b.enemy(id).options.serial;
    let route = b.runtime_route(serial, source.clone());
    b.reassign_route(id, route.clone(), 0);
    b.reassign_route(other, route.clone(), 1);
    let uid = b
        .add_buff(id, None, buff("move", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let grid = b.grid(id);
    let go = shipped_act(
        "xb2cmp[trace_base]",
        "EnemyReconstructRouteToBlackboardGrid",
    )
    .with("row", grid.row as f32)
    .with("col", grid.col as f32);
    assert!(run(&mut b, id, uid, &[go]));
    assert_eq!(b.cursor(own).route, route);
    assert_eq!(b.cursor(own).data.checkpoints.len(), 2);
    assert_eq!(b.cursor(own).data.checkpoints[0].position, grid);
    assert_eq!(b.cursor(own).data.checkpoints[1].time, 999999.);
    assert_eq!(b.cursor(main_of(other)).index, 1);
    let mut fork = b.clone();
    for _ in 0..2 {
        let remove = shipped_act("trap_xbblure_attract", "TryRemoveRuntimeRoute");
        assert!(run(&mut b, id, uid, &[remove]));
    }
    assert_ne!(b.runtime_route(serial, source.clone()), route);
    assert_eq!(fork.runtime_route(serial, source), route);
    assert_eq!(b.stage().routes.get(&route).data.checkpoints.len(), 2);
    assert_eq!(b.cursor(main_of(other)).route, route);
}
#[test]
fn endpoint_preserves_progress_and_swap_consumes_its_cache() {
    let (mut b, [id, _]) = slimes(|_, _| {});
    let uid = b
        .add_buff(id, None, buff("swap", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let own = main_of(id);
    let route = b.cursor(own).route.clone();
    let data = (*b.cursor(own).data).clone();
    let at = b.grid(id);
    b.cursor_mut(own).index = 3;
    let end = shipped_act("enemy_flgshp[end_point]", "AssignSpecialEndPointOrRevert")
        .but("_revertToDefault", json!(false))
        .with("row", at.row as f32)
        .with("col", at.col as f32);
    assert!(run(&mut b, id, uid, std::slice::from_ref(&end)));
    assert_eq!(b.cursor(own).index, 3);
    assert_eq!(b.cursor(own).data.end, at);
    assert!(!b.restore_route(id));
    assert!(run(
        &mut b,
        id,
        uid,
        &[end.but("_revertToDefault", json!(true))]
    ));
    assert_eq!(b.cursor(own).data.end, data.end);
    let alternate = b.generate_route(data.clone());
    let swap = shipped_act("trap_cnvfwks[route]", "Act38SideTryGetRouteAndCacheOrigin")
        .but("_restoreCache", json!(false));
    assert!(!run(&mut b, id, uid, std::slice::from_ref(&swap)));
    b.test_manager("env_020_act38side", Carnival(alternate.clone()));
    assert!(run(&mut b, id, uid, std::slice::from_ref(&swap)));
    assert_eq!(b.cursor(own).route, alternate);
    assert_eq!(b.cursor(own).index, 0);
    let mut fork = b.clone();
    let restore = swap.but("_restoreCache", json!(true));
    assert!(run(&mut fork, id, uid, std::slice::from_ref(&restore)));
    assert_eq!(fork.cursor(own).route, route);
    assert_eq!(fork.cursor(own).index, 3);
    assert!(!run(&mut fork, id, uid, &[restore]));
    assert_eq!(b.cursor(own).route, alternate);
    let mut blocked = data;
    blocked.end = fork
        .all_tiles()
        .find(|&p| !fork.map().passable(p, MotionMode::Walk))
        .unwrap();
    let bad = fork.generate_route(blocked);
    assert!(!fork.try_swap_route(id, bad));
    assert_eq!(fork.cursor(own).index, 3);
}
#[test]
fn combat_interruption_only_consumes_the_flag_while_disarmed() {
    let (mut b, _, id) = fight(|_, _| {});
    let a = b.raw_channel(id, Channel::Combat).unwrap();
    advance_until(&mut b, |b| b.ability(&a).cast.active);
    let interrupt = |b: &mut BattleController| {
        let mut s = b.snapshot();
        s.modifier.target = Some(ObjectPtr::new(b, id));
        let act = shipped_act("siege2_t_2", "InterruptEnemyCombat");
        run_as(b, &[act], BUFF, &mut s)
    };
    let mut other = b.clone();
    assert!(interrupt(&mut b));
    assert!(b.enemy(id).combat_interrupted);
    assert!(!b.ability(&a).cast.active);
    advance_until(&mut b, |b| b.ability(&a).cast.active);
    assert!(!b.enemy(id).combat_interrupted);
    assert!(!other.enemy(id).combat_interrupted);
    other
        .add_buff(id, None, flagged("off", Flag::DisarmedCombat))
        .unwrap();
    assert!(interrupt(&mut other));
    assert!(!other.enemy(id).combat_interrupted);
    assert!(!interrupt(&mut other));
}

struct Aircraft([f32; 3]);
impl GameMode for Aircraft {
    fn kind(&self) -> i32 {
        3
    }
    fn aircraft_position(&self, _: &BattleController) -> Option<[f32; 3]> {
        Some(self.0)
    }
}
#[test]
fn hatred_order_changes_with_the_aircraft() {
    let (mut b, [first, second]) = pair("enemy_5010_catrdg");
    let rank = |b: &mut BattleController| {
        let mut candidates = vec![first, second];
        let reference = super::super::target::Reference {
            id: None,
            at: (0., 0.),
            side: b.unit(first).side,
        };
        b.rank(
            &mut candidates,
            crate::parts::sorts(4).unwrap(),
            &reference,
            2,
        );
        candidates
    };
    assert_eq!(rank(&mut b), [first, second]);
    let mut fork = b.clone();
    fork.set_hatred_offset(second, Fp::from(1000));
    assert_eq!(rank(&mut fork), [second, first]);
    assert_eq!(rank(&mut b), [first, second]);
    b.mode = Arc::new(Aircraft(b.root_position(second)));
    assert_eq!(rank(&mut b), [second, first]);
    b.mode = Arc::new(Aircraft([0., 0., 100.]));
    assert_eq!(rank(&mut b), [first, second]);
}
/// 2B04B0C and 2B0625C: the least wanted first, and the one with the most water left to fill, then the most wanted.
#[test]
fn b1_least_hatred_and_water_order() {
    use crate::entity::Element;
    let (mut b, [first, second]) = pair("enemy_5010_catrdg");
    let rank = |b: &mut BattleController, number| {
        let mut candidates = vec![first, second];
        let reference = super::super::target::Reference {
            id: None,
            at: (0., 0.),
            side: b.unit(first).side,
        };
        let sort = crate::parts::sorts(number).unwrap();
        b.rank(&mut candidates, sort, &reference, 2);
        candidates
    };
    for (number, order) in [(46, [second, first]), (60, [first, second])] {
        b.set_hatred_offset(first, Fp::from(1000));
        assert_eq!(rank(&mut b, number), order);
    }
    b.set_hatred_offset(first, Fp::from(-1000));
    assert_eq!(rank(&mut b, 46), [first, second]);
    assert_eq!(rank(&mut b, 60), [second, first]);
    // Water decides before the hatred does, and no other element.
    let full = b.unit(first).ep.left(Element::Water);
    b.unit_mut(second)
        .ep
        .set(Element::Water, full - Fp::from(5));
    assert_eq!(rank(&mut b, 60), [first, second]);
}
fn class(name: &str) -> Arc<dyn UnitClass> {
    let (.., read) = UNITS.iter().find(|(key, ..)| *key == name).unwrap();
    super::super::search_tests::part(&json!({}), read)
}
#[test]
fn mode_radius_distinguishes_zero_from_missing() {
    #[derive(Debug)]
    struct Radius;
    impl UnitClass for Radius {
        fn mode_radius(&self, _: usize, board: &Blackboard, default: f32) -> f32 {
            board.number("range_radius").unwrap_or(default)
        }
    }
    assert!(
        !UNITS
            .iter()
            .any(|(name, ..)| name.ends_with(".ArkDexEnemy"))
    );
    let dex = Radius;
    let mut board = Blackboard::default();
    assert_eq!(dex.mode_radius(0, &board, 2.), 2.);
    board.put("range_radius", BlackboardValue::Number(0.));
    assert_eq!(dex.mode_radius(1, &board, 2.), 0.);
    assert_eq!(class("Torappu.Battle.Enemy").mode_radius(1, &board, 2.), 2.);
}
#[test]
fn a_pooled_enemy_does_not_inherit_the_last_spawns_dynamic_rows() {
    use crate::entity::card::DynamicAbility;
    #[derive(Debug)]
    struct WithExtra;
    impl UnitClass for WithExtra {
        fn base(&self) -> Option<&dyn UnitClass> {
            Some(&crate::parts::unit::enemy::EnemyClass)
        }
        fn start_enemy(
            &self,
            b: &mut BattleController,
            id: InstanceId,
            route: RouteRef,
            options: Options,
        ) {
            if let Some(key) = &options.extra_meta {
                let rows = b
                    .extra_data
                    .get(key)
                    .as_ref()
                    .read()
                    .downcast_ref::<Vec<DynamicAbility>>()
                    .unwrap()
                    .clone();
                b.unit_mut(id).own.add(rows);
            }
            b.common_start_enemy(id, route, options);
        }
        fn assign_dynamic(
            &self,
            b: &mut BattleController,
            id: InstanceId,
            rows: &[DynamicAbility],
        ) {
            let mut rows = rows.to_vec();
            if let Some(extra) = b.unit(id).own.find::<Vec<DynamicAbility>>() {
                rows.extend_from_slice(extra);
            }
            b.common_assign_dynamic(id, &rows);
        }
    }
    let (mut b, [id, _]) = slimes(|run, i| run.enemies[i].class = Arc::new(WithExtra));
    let route = b.cursor(main_of(id)).route.clone();
    let key = b
        .scheduler(MAIN)
        .enemy(SLIME)
        .unwrap()
        .entry
        .level_key
        .clone();
    let row = |key: &str| {
        let mut data = super::super::ability_component_tests::assignment();
        Arc::make_mut(&mut data.board).put("key", BlackboardValue::String(key.into()));
        DynamicAbility {
            tree: Arc::default(),
            name: key.into(),
            data,
            root: ComponentKey(0),
            graph: vec![spec(crate::parts::ability::passive::Passive)].into(),
            at_root: true,
        }
    };
    let extra = b
        .extra_data
        .insert(Box::new(vec![row("talent"), row("item")]));
    let opts = Options {
        extra_meta: Some(extra),
        ..Options::default()
    };
    let car = b
        .spawn_enemy(MAIN, &key, Some(route.clone()), true, opts)
        .unwrap();
    let names = |b: &BattleController, id| {
        b.unit(id)
            .dynamics
            .iter()
            .map(|d| d.name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&b, car), ["talent", "item"]);
    assert!(
        b.unit(car)
            .dynamics
            .iter()
            .all(|d| b.ability(&d.ability).attached)
    );
    let fork = b.clone();
    let old = ObjectPtr::new(&b, car);
    b.suicide(car, false, true);
    advance_until(&mut b, |b| old.lock(b).is_none());
    let next = b
        .spawn_enemy(MAIN, &key, Some(route), true, Options::default())
        .unwrap();
    assert!(b.unit(next).dynamics.is_empty());
    assert_eq!(names(&fork, car), ["talent", "item"]);
}

/// Two of enemy_10111_ymgpck in the place of the slimes of main_00-01, with their own body, controller and clips.
fn marbles() -> (BattleController, [InstanceId; 2]) {
    use crate::stage::prefab::shipped::Shipped;
    let (mut b, ids) = slimes(|run, own| {
        turn_into(run, own, "enemy_10111_ymgpck");
        run.enemies[own].combat.clips = (*Shipped::clips("enemy_10111_ymgpck")).clone();
    });
    for id in ids {
        advance_until(&mut b, |b| state(b, id) == EnemyState::Move);
    }
    (b, ids)
}

#[test]
fn a_marble_gets_faster_until_it_meets_something() {
    use crate::parts::unit::bounce::lose_speed;
    let (mut b, [id, _]) = marbles();
    let raw = |b: &BattleController| b.unit(id).attributes.raw.get(Attribute::MoveSpeed);
    let class = b.enemy(id).steering.class.clone();
    let own = class.marbles().unwrap();
    // 2BB5F30: by the acceleration on each step, up to the most.
    b.unit_mut(id)
        .attributes
        .raw
        .set(Attribute::MoveSpeed, Fp::from(1));
    run_for(&mut b, 1);
    let step = crate::engine::FIXED_DELTA_TIME_FP * own.acceleration;
    assert_eq!(raw(&b), Fp::from(1) + step);
    b.unit_mut(id).attributes.raw.set(
        Attribute::MoveSpeed,
        own.max_speed - step * Fp::from_float(0.5),
    );
    run_for(&mut b, 1);
    assert_eq!(raw(&b), own.max_speed);
    // 2BB660C, 2BB6884 and 2BB681C: a weak push takes a part of both, a strong one all of the velocity.
    let (x, y) = b.enemy(id).steering.velocity;
    assert!(x * x + y * y > 0.);
    lose_speed(&mut b, id, own.clear_force - 1);
    assert_eq!(raw(&b), own.max_speed * (Fp::from(1) - own.speed_loss));
    let left = 1. - own.velocity_loss.as_float();
    assert_eq!(b.enemy(id).steering.velocity, (x * left, y * left));
    lose_speed(&mut b, id, own.clear_force);
    assert_eq!(b.enemy(id).steering.velocity, (0., 0.));
    // A slime has no such controller.
    let (mut b, [id, _]) = slimes(|_, _| {});
    let before = b.unit(id).attributes.raw.get(Attribute::MoveSpeed);
    lose_speed(&mut b, id, 9);
    run_for(&mut b, 1);
    assert_eq!(b.unit(id).attributes.raw.get(Attribute::MoveSpeed), before);
}

#[test]
fn a_marble_steers_by_its_speed_and_mass_and_no_obstacle() {
    let (mut b, [id, _]) = marbles();
    let class = b.enemy(id).steering.class.clone();
    b.enemy_mut(id).steering.velocity = (0., 0.);
    let speed = b.enemy(id).speed(b.stage());
    let mass = b.unit(id).mass_level() as f32;
    // 269B94C with the values of the export; at rest nothing else is in the force.
    let bits = f32::from_bits;
    let factor = bits(0x40c6_6666) - (speed + bits(0x3e4c_cccd) * mass) / bits(0x4000_0000);
    let factor = Fp::from_float(bits(0x3fd9_999a))
        .max(Fp::from_float(factor))
        .as_float();
    assert_eq!(
        class.steer(&mut b, id, (0., 0.), RIGHT),
        (speed * factor, 0.)
    );
    // 269B738: never more than 100, though its base has a limit of 10.
    let (x, y) = class.steer(&mut b, id, (300., 400.), (0., 0.));
    assert!((x - 60.).abs() < 1e-4 && (y - 80.).abs() < 1e-4);
    // 269B5EC: 3 for any other.
    let mut due = class.obstacle_ticker();
    assert!((0..9).all(|_| !due.due()));
}

#[test]
fn a_marble_follows_its_own_cursor_to_the_nearest_point_of_the_next_tile() {
    let (mut b, [id, other]) = marbles();
    let [own, main] = [b.main_cursor(id), main_of(id)];
    assert_eq!(b.move_cursor(id).slot, own.slot);
    assert!(b.has_cursor(own) && b.has_cursor(main));
    assert_eq!((b.cursor(own).offset, b.cursor(own).index), ((0., 0.), 0));
    let class = b.cursor(own).class.clone();
    // 297E458-E490: from beside the tile straight to it, from within to its centre.
    let to = (3., 2.);
    assert_eq!(class.heads((1.5, 2.3), to), (1., 0.));
    assert_eq!(class.heads((3., 1.75), to), (0., 1.));
    assert_eq!(class.heads(to, to), (0., 0.));
    assert_eq!(b.cursor(main).class.heads((3., 1.), to), (0., 1.));
    // ReassignRoute 2B7E330 writes m_cursor alone.
    let route = b.cursor(main_of(other)).route.clone();
    b.reassign_route(id, route, 1);
    assert_eq!((b.cursor(own).index, b.cursor(main).index), (0, 1));
}

#[test]
fn a_marble_rolls_as_fast_as_it_moves_and_is_not_pushed_faster_than_its_limit() {
    let (mut b, [id, _]) = marbles();
    run_for(&mut b, 1);
    let speed = |(x, y): Vec2| (x * x + y * y).sqrt();
    let v = b.enemy(id).steering.velocity;
    // The slime of main_00-01 walks to the left: 2BB6074 takes `_moveLeftAnimKey` then.
    assert!(v.0 < 0. && plays(&b, id, "Move_2"));
    assert_eq!(b.unit(id).playback.as_ref().unwrap().speed, speed(v));
    assert_eq!(b.velocity(id), v);
    b.enemy_mut(id).forced.velocity = (90., 0.);
    b.protect_unbalance(id);
    b.request_state(id, EnemyState::Unbalance as i32);
    run_for(&mut b, 1);
    let most = b.enemy(id).steering.class.marbles().unwrap().max_pushed;
    assert_eq!(speed(b.enemy(id).forced.velocity), most);
    // 2BB5C74: that of the body, as for any other enemy.
    assert_eq!(b.velocity(id), b.enemy(id).forced.velocity);
}

/// enemy_7047_xbdit in the place of the slimes of main_00-01, with each of its skeletons.
fn many_spines() -> (BattleController, InstanceId) {
    use crate::entity::Clips;
    use crate::stage::prefab::shipped::Shipped;
    let key = "enemy_7047_xbdit";
    let (mut b, [id, _]) = slimes(|run, own| {
        turn_into(run, own, key);
        let (spines, combat) = (Shipped::spines(key), &mut run.enemies[own].combat);
        let (clips, body) = &spines[0];
        (combat.clips, combat.body) = (Clips::clone(clips), body.clone());
        combat.spines = Some(spines);
    });
    advance_until(&mut b, |b| state(b, id) == EnemyState::Move);
    (b, id)
}

/// _SyncAnimationState 26B1000: the skeleton that shows next goes on where the last one was.
#[test]
fn a_unit_with_many_skeletons_goes_on_in_the_one_it_switches_to() {
    let (mut b, id) = many_spines();
    run_for(&mut b, 5);
    let spines = b.unit(id).combat.spines.clone().unwrap();
    assert_eq!((spines.len(), b.unit(id).spine), (12, 0));
    let shows = |b: &BattleController, i: usize| {
        let unit = b.unit(id);
        unit.spine == i && Arc::ptr_eq(&unit.clips, &spines[i].0)
    };
    // 26B1258: the same share of the length, and at most one second.
    for (share, at) in [(0.4, 0.4), (3., 1.)] {
        b.switch_spine(id, 0);
        let p = b.unit_mut(id).playback.as_mut().unwrap();
        assert_eq!(p.face.duration, 2.);
        p.spine.track().time = share * p.face.duration;
        b.switch_spine(id, 9);
        assert!(plays(&b, id, "Move") && shows(&b, 9));
        let p = b.unit_mut(id).playback.as_mut().unwrap();
        let own = spines[9].0.0["Move"].faces[0].as_ref();
        assert!(Arc::ptr_eq(&p.face, own.unwrap()));
        assert_eq!(p.face.duration, 1.);
        let time = p.spine.track().time;
        assert!((time - at).abs() < 1e-5, "{time} {at}");
        run_for(&mut b, 1);
        let p = b.unit_mut(id).playback.as_mut().unwrap();
        assert!(p.spine.track().time > at);
    }
    // 26AE72C-74C: no such one, or the same one.
    for same in [9, 12, -2] {
        b.switch_spine(id, same);
        assert!(shows(&b, 9));
    }
    // 26AE708: -1 is the next one, and after the last one the first.
    for next in [10, 11, 0] {
        b.switch_spine(id, -1);
        assert!(shows(&b, next));
    }
    // 2B7BF40 asks the skeleton that shows for the foot.
    let soles = b.enemy(id).prefab.soles.clone();
    let other = soles.iter().position(|own| *own != soles[0]).unwrap();
    let feet = [0, other].map(|i| {
        b.switch_spine(id, i as i32);
        b.start_enemy_movement(id);
        b.enemy(id).foot_offset()
    });
    assert_ne!(feet[0], feet[1]);
    b.switch_spine(id, 0);
    // 26B10CC: skeleton 1 has no Die.
    assert!(b.has_clip(id, "Die"));
    b.switch_spine(id, 1);
    assert!(shows(&b, 1) && !b.has_clip(id, "Die"));
    // 26B0268: skeleton 5 has a row for Attack and no such animation.
    let attacks = |i: usize| spines[i].0.0.contains_key("Attack");
    assert_eq!([4, 5, 6].map(attacks), [true, false, false]);
}

/// 3354FCC and 3350CCC, as the shipped template asks for them.
#[test]
fn a_node_draws_a_skeleton_and_another_one_writes_its_number() {
    use super::super::live_tests::action;
    let nodes = [2, 4].map(|i| action("enemy_xbdit[fake]", &format!("/ON_BUFF_START/{i}")));
    let run = |b: &mut BattleController, id| {
        let board = b.boards.insert(Blackboard::default());
        let answers = nodes.each_ref().map(|node| {
            let mut snapshot = Snapshot {
                buff: Some(crate::engine::BuffId { target: id, uid: 0 }),
                ..b.snapshot()
            };
            b.run_actions(node, Some(&board), BUFF, &mut snapshot)
        });
        (answers, b.board(Some(&board)).number("spine"))
    };
    let (mut b, id) = many_spines();
    let drawn = b.random_imp().clone().range_int(1, 12);
    assert_eq!(run(&mut b, id), ([true; 2], Some(drawn as f32)));
    assert_eq!(b.unit(id).spine, drawn as usize);
    // Another animator: neither a draw nor an entry.
    let (mut b, [slime, _]) = slimes(|_, _| {});
    let mut before = b.random_imp().clone();
    assert_eq!(run(&mut b, slime), ([false; 2], None));
    assert_eq!(b.random_imp().next(), before.next());
}

/// 269AE34 with the table 269B364. The first one runs at the second one: 3 x 0.6 x sqrt(4) + 3 - 1 = 5.6, or 56 of
/// a hit, is level 2. The second one stands: 1 - 3 is below zero, and level 0 is not enough against its mass.
#[test]
fn b1_two_marbles_that_meet_push_each_other_by_speed_and_mass() {
    // Their body is that of a marble, and their key still that of the slime.
    let key = SLIME;
    let shipped = || shipped_act("ymgpck_t[push_enemy]", "MarblesApplyForceWithTarget");
    let meet = |node| {
        let (mut b, [id, other]) = marbles();
        for (unit, x, mass, velocity) in [(id, 3., 1, (2., 0.)), (other, 4., 3, (0., 0.))] {
            b.set_position(unit, (x, 3.));
            b.overwrite_raw(unit, Attribute::MassLevel, Fp::from(mass), true);
            b.overwrite_raw(unit, Attribute::MoveSpeed, Fp::from(4), true);
            let enemy = b.enemy_mut(unit);
            enemy.steering.velocity = velocity;
            enemy.forced.velocity = (0., 0.);
        }
        let own = b.put(other, Some(id), alone("hit"));
        assert!(run(&mut b, other, own, &[node]));
        let pushed = [id, other].map(|unit| b.enemy(unit).forced.velocity);
        let speeds = [id, other].map(|unit| b.unit(unit).attributes.raw.get(Attribute::MoveSpeed));
        (pushed, speeds[0] < Fp::from(4), speeds[1] < Fp::from(4))
    };
    let ([(x, y), still], first, second) = meet(shipped());
    assert!(x < 0. && y.abs() < 1e-6 && still == (0., 0.));
    assert!(first && !second);
    // A quarter turn to the left of the way back.
    let ([(turned, down), _], ..) = meet(shipped().with("angle", 90.));
    assert!(turned.abs() < 1e-5 && (down - x).abs() < 1e-5);
    let extra = |from: &str| {
        let node = shipped().says("source", from).says("target", key);
        meet(node.says("delta_force", "3")).0
    };
    let [_, (away, _)] = extra(key);
    assert!(away > 0.);
    assert_eq!(extra("enemy_10111_ymgpck"), [(x, y), still]);
}

/// 316B2F4: a push of level 2 - 1 to the left, and only a marble loses speed by it.
#[test]
fn b1_a_box_pushes_a_marble_one_way_and_slows_it() {
    let push = |rolls: bool, force: f32| {
        let (mut b, [id, by]) = if rolls { marbles() } else { slimes(|_, _| {}) };
        b.overwrite_raw(id, Attribute::MassLevel, Fp::from(1), true);
        b.overwrite_raw(by, Attribute::BaseForceLevel, Fp::from(0), true);
        b.overwrite_raw(id, Attribute::MoveSpeed, Fp::from(1), true);
        b.enemy_mut(id).forced.velocity = (0., 0.);
        let own = b.put(id, Some(by), alone("box"));
        let node = shipped_act("trap_boxnma_t[push]", "YmgpckKnockBackWithDirection");
        let node = node.but("_direction", "LEFT".into()).with("force", force);
        let done = run(&mut b, id, own, &[node]);
        let speed = b.unit(id).attributes.raw.get(Attribute::MoveSpeed);
        (
            done,
            b.enemy(id).forced.velocity.0 < 0.,
            speed < Fp::from(1),
        )
    };
    assert_eq!(push(true, 2.), (true, true, true));
    assert_eq!(push(false, 2.), (true, true, false));
    assert_eq!(push(true, -2.), (false, false, false));
}

/// enemy_7047_xbdit in the place of the slimes of main_00-01, with each of its skeletons.
fn many_spines() -> (BattleController, InstanceId) {
    use crate::entity::Clips;
    use crate::stage::prefab::shipped::Shipped;
    let key = "enemy_7047_xbdit";
    let (mut b, [id, _]) = slimes(|run, own| {
        turn_into(run, own, key);
        let (spines, combat) = (Shipped::spines(key), &mut run.enemies[own].combat);
        let (clips, body) = &spines[0];
        (combat.clips, combat.body) = (Clips::clone(clips), body.clone());
        combat.spines = Some(spines);
    });
    advance_until(&mut b, |b| state(b, id) == EnemyState::Move);
    (b, id)
}

/// _SyncAnimationState 26B1000: the skeleton that shows next goes on where the last one was.
#[test]
fn a_unit_with_many_skeletons_goes_on_in_the_one_it_switches_to() {
    let (mut b, id) = many_spines();
    run_for(&mut b, 5);
    let spines = b.unit(id).combat.spines.clone().unwrap();
    assert_eq!((spines.len(), b.unit(id).spine), (12, 0));
    let shows = |b: &BattleController, i: usize| {
        let unit = b.unit(id);
        unit.spine == i && Arc::ptr_eq(&unit.clips, &spines[i].0)
    };
    // 26B1258: the same share of the length, and at most one second.
    for (share, at) in [(0.4, 0.4), (3., 1.)] {
        b.switch_spine(id, 0);
        let p = b.unit_mut(id).playback.as_mut().unwrap();
        assert_eq!(p.face.duration, 2.);
        p.spine.track().time = share * p.face.duration;
        b.switch_spine(id, 9);
        assert!(plays(&b, id, "Move") && shows(&b, 9));
        let p = b.unit_mut(id).playback.as_mut().unwrap();
        let own = spines[9].0.0["Move"].faces[0].as_ref();
        assert!(Arc::ptr_eq(&p.face, own.unwrap()));
        assert_eq!(p.face.duration, 1.);
        let time = p.spine.track().time;
        assert!((time - at).abs() < 1e-5, "{time} {at}");
        run_for(&mut b, 1);
        let p = b.unit_mut(id).playback.as_mut().unwrap();
        assert!(p.spine.track().time > at);
    }
    // 26AE72C-74C: no such one, or the same one.
    for same in [9, 12, -2] {
        b.switch_spine(id, same);
        assert!(shows(&b, 9));
    }
    // 26AE708: -1 is the next one, and after the last one the first.
    for next in [10, 11, 0] {
        b.switch_spine(id, -1);
        assert!(shows(&b, next));
    }
    // 2B7BF40 asks the skeleton that shows for the foot.
    let soles = b.enemy(id).prefab.soles.clone();
    let other = soles.iter().position(|own| *own != soles[0]).unwrap();
    let feet = [0, other].map(|i| {
        b.switch_spine(id, i as i32);
        b.start_enemy_movement(id);
        b.enemy(id).foot_offset()
    });
    assert_ne!(feet[0], feet[1]);
    b.switch_spine(id, 0);
    // 26B10CC: skeleton 1 has no Die.
    assert!(b.has_clip(id, "Die"));
    b.switch_spine(id, 1);
    assert!(shows(&b, 1) && !b.has_clip(id, "Die"));
    // 26B0268: skeleton 5 has a row for Attack and no such animation.
    let attacks = |i: usize| spines[i].0.0.contains_key("Attack");
    assert_eq!([4, 5, 6].map(attacks), [true, false, false]);
}

/// 3354FCC and 3350CCC, as the shipped template asks for them.
#[test]
fn a_node_draws_a_skeleton_and_another_one_writes_its_number() {
    use super::super::live_tests::action;
    let nodes = [2, 4].map(|i| action("enemy_xbdit[fake]", &format!("/ON_BUFF_START/{i}")));
    let run = |b: &mut BattleController, id| {
        let board = b.boards.insert(Blackboard::default());
        let answers = nodes.each_ref().map(|node| {
            let mut snapshot = Snapshot {
                buff: Some(crate::engine::BuffId { target: id, uid: 0 }),
                ..b.snapshot()
            };
            b.run_actions(node, Some(&board), BUFF, &mut snapshot)
        });
        (answers, b.board(Some(&board)).number("spine"))
    };
    let (mut b, id) = many_spines();
    let drawn = b.random_imp().clone().range_int(1, 12);
    assert_eq!(run(&mut b, id), ([true; 2], Some(drawn as f32)));
    assert_eq!(b.unit(id).spine, drawn as usize);
    // Another animator: neither a draw nor an entry.
    let (mut b, [slime, _]) = slimes(|_, _| {});
    let mut before = b.random_imp().clone();
    assert_eq!(run(&mut b, slime), ([false; 2], None));
    assert_eq!(b.random_imp().next(), before.next());
}
