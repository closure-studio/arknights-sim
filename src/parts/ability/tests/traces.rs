//! SimpleTraceTargetAbility.
use super::checks::changed;
use super::*;
use crate::engine::Buff;
use crate::entity::BattleSide;
use crate::entity::cursor::{At, Slot};
use crate::stage::GridPosition;

const CLASS: &str = "SimpleTraceTargetAbility";
const HUNTER: (AssetKind, &str, &str) = (Enemy, "enemy_9017_achunt", CLASS);
const DOG: (AssetKind, &str, &str) = (Enemy, "enemy_9018_actrpa", CLASS);
const REACHED: &str = "achunt_s_1[reached]";

fn mark(b: &mut BattleController, id: InstanceId, key: &str) {
    let own = Buff {
        key: key.into(),
        lifetime: None,
        modifiers: Vec::new(),
        flags: Vec::new(),
    };
    b.add_buff(id, None, own).unwrap().unwrap();
}
#[test]
fn b2x_dsjxb_uses_the_priority_selector_only_with_a_valid_period() {
    let from = (
        Enemy,
        "enemy_10253_dsjxb",
        "EnemyTraceTargetByPriorityAbility",
    );
    for period in [0., 1.] {
        let (mut b, target, id) = both();
        b.set_position(id, (3., 3.));
        b.update_current_tile(id, false);
        let a = attach(&mut b, id, from, &[("cooldown", period)]);
        assert!(!b.cast_direct(&a, None, true));
        assert!(!b.cast_on(&a, Some(target), None, true));
        b.tick_ability(&a, Fp::default());
        assert_eq!(b.uses_trace_cursor(id), period > 0.);
        if period > 0. {
            let tile = b.root_tile(target).unwrap();
            assert_eq!(goal(&b, id).0, tile);
            assert_eq!(b.ability(&a).cooldown.remaining, Fp::from(1));
            b.tick_ability(&a, Fp::from(1));
            assert!(b.ability(&a).cooldown.ready());
            b.finish_me(target, crate::engine::Reason::Withdraw);
            assert!(b.uses_trace_cursor(id));
            let at = b.trace_cursor_of(id);
            b.cursor_mut(at).marked = true;
            b.tick_ability(&a, Fp::default());
            assert!(!b.uses_trace_cursor(id));
        }
        b.detach_ability(&a);
        assert!(b.enemy(id).tracer.is_none());
    }
}

#[test]
fn b2x_acloon_uses_the_random_tile_fallback_without_a_target() {
    let (mut b, first, second) = two();
    let id = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    for operator in [first, second] {
        b.finish_me(operator, crate::engine::Reason::Withdraw);
    }
    let from = (
        Enemy,
        "enemy_9012_acloon",
        "EnemyTraceTargetByPriorityAbility",
    );
    let a = attach(&mut b, id, from, &[("default_cooldown", 0.5)]);
    let draws = b.random_imp().drawn;
    b.tick_ability(&a, Fp::default());
    assert!(b.random_imp().drawn > draws);
    assert_eq!(b.ability(&a).cooldown.remaining, Fp::from_float(0.25));
}

#[test]
fn ynshp_only_carries_a_marked_enemy_and_releases_it_after_detach() {
    let (mut b, _, _) = edited_neighbours(|run| {
        // The test host has one mode: keep the grants but isolate SwitchMode.
        for name in ["enemy_ynshp_start", "enemy_ynshp_mark"] {
            run.templates.insert(name.into(), KNOWN["empty"].clone());
        }
    });
    let host = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(host)).route.clone();
    let id = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    b.set_position(id, b.ability_position(host));
    b.update_current_tile(id, false);
    let a = attach(
        &mut b,
        host,
        (Enemy, "enemy_1346_ynshp", "DurbusAbility"),
        &[("max_cnt", 1.)],
    );
    // The mark runs ON_BUFF_START and expires immediately.
    let tick = |b: &mut BattleController| b.tick_ability(&a, Fp::default());
    let grant = (host, "enemy_ynshp_mark");
    assert_eq!(super::listeners::gives(&mut b, grant, tick), 0);
    assert!(!b.unit(id).disappeared);
    mark(&mut b, id, "enemy_ddlamb_die");
    assert_eq!(super::listeners::gives(&mut b, grant, tick), 1);
    assert!(b.unit(id).disappeared);
    let draws = b.random_imp().drawn;
    b.detach_ability(&a);
    assert_eq!(b.random_imp().drawn - draws, 2);
    assert!(b.unit(id).disappeared);
    frames(&mut b, 45);
    assert!(!b.unit(id).disappeared);
}

/// Where it goes and how far beside the middle of the tile.
fn goal(b: &BattleController, id: InstanceId) -> (GridPosition, (f32, f32)) {
    let slot = Slot::Trace;
    let cursor = b.cursor(At { id, slot });
    (cursor.data.end, cursor.reached_offset)
}
/// Two enemies, of which the second follows the first.
fn pack(shipped: &Shipped) -> (BattleController, AbilityRef, [InstanceId; 2]) {
    let (mut b, _, _) = two();
    while b.enemies().count() < 2 {
        frames(&mut b, 1);
    }
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    mark(&mut b, ids[0], "achunt_trace_target");
    let a = attach_of(shipped, &mut b, ids[1], DOG, &[]);
    (b, a, [ids[0], ids[1]])
}

/// 30FFE38, 310070C: enemy_9017_achunt goes for an operator on the ground. Only a new way draws an offset, within 0.4;
/// the next search, 0.3 s later, puts the one of the target in its place (297CDA0). 0.4 from the middle of the tile it
/// gives itself the buff once and is back on its route. Who blocks it, or dies, keeps it from that.
#[test]
fn a_hunter_follows_its_target_until_it_is_there() {
    let spot = GridPosition { row: 3, col: 5 };
    for (room, dies) in [(0, false), (1, false), (0, true)] {
        let (mut b, target, _) = two();
        let id = b.enemies().next().unwrap().0;
        b.overwrite_raw(target, Attribute::BlockCnt, Fp::from(room), true);
        b.unit_mut(id).overwrite(Attribute::MoveSpeed, Fp::from(2));
        let a = attach(&mut b, id, HUNTER, &[]);
        cast(&mut b, &a, target);
        assert!(!b.uses_trace_cursor(id));
        frames(&mut b, 1);
        assert!(b.uses_trace_cursor(id) && b.affecting(&a));
        let (end, (x, y)) = goal(&b, id);
        assert!(end == spot && (x, y) != (0., 0.) && x.abs() <= 0.4 && y.abs() <= 0.4);
        frames(&mut b, 10);
        assert_eq!(goal(&b, id), (spot, (0., 0.)));
        if dies {
            b.suicide(target, false, true);
        }
        let start = b.trace().unwrap().len();
        let mut last = b.enemy(id).map_position();
        for _ in 0..200 {
            if !b.uses_trace_cursor(id) {
                break;
            }
            last = b.enemy(id).map_position();
            frames(&mut b, 1);
        }
        let reached = room == 0 && !dies;
        assert_eq!(b.uses_trace_cursor(id), room == 1);
        assert_eq!(b.affecting(&a), room == 1);
        let far = (5. - last.0).hypot(3. - last.1);
        assert_eq!(far < 0.7, room == 1 || reached, "{far}");
        frames(&mut b, 20);
        let given = b.trace().unwrap()[start..].iter();
        let given =
            given.filter(|r| matches!(&r.event, Event::BuffNew { key, .. } if key == REACHED));
        assert_eq!(given.count(), usize::from(reached));
    }
}

/// 30FFE38: the nearest of the four tiles beside one that it cannot reach will do, a quarter of the way to it. Without
/// `_findNearbyReachableTile` it stays on its route.
#[test]
fn a_tracer_goes_beside_a_tile_that_it_cannot_reach() {
    let alone = changed(DOG, CLASS, &[("_findNearbyReachableTile", json!(0))]);
    for (shipped, finds) in [(&*SHIPPED, true), (&alone, false)] {
        let (mut b, a, [front, id]) = pack(shipped);
        let high = GridPosition { row: 4, col: 5 };
        b.enemy_mut(front).place(high.center());
        b.enemy_mut(front).registered = Some(high);
        cast(&mut b, &a, front);
        frames(&mut b, 10);
        let found = b.uses_trace_cursor(id).then(|| goal(&b, id));
        let beside = GridPosition { row: 4, col: 4 };
        assert_eq!(found, finds.then_some((beside, (0.25, 0.))));
    }
}

/// 3100320: it looks for the way again only when the target has gone further than `_updateDistSqrEps`, 0.5 tiles, and
/// with `_stopAffectIfInSqrEps` lets it go as near as that. `_dontUpdateTargetOnTick` leaves both out (3100254).
#[test]
fn a_tracer_looks_again_when_its_target_has_moved() {
    let with = |field| changed(DOG, CLASS, &[(field, json!(1))]);
    let stops = with("_stopAffectIfInSqrEps");
    let still = with("_dontUpdateTargetOnTick");
    for (shipped, near, looks) in [
        (&*SHIPPED, false, true),
        (&stops, true, true),
        (&still, false, false),
    ] {
        let (mut b, a, [front, id]) = pack(shipped);
        cast(&mut b, &a, front);
        frames(&mut b, 20);
        let (x, y) = b.enemy(front).map_position();
        let from = goal(&b, id);
        assert_eq!(from.1 == (x - 4., y - 3.), looks);
        for (step, moves) in [(0.45, false), (0.55, looks)] {
            b.enemy_mut(front).place((x - step, y));
            frames(&mut b, 1);
            b.enemy_mut(front).place((x - step, y));
            frames(&mut b, 9);
            assert_eq!(goal(&b, id) != from, moves, "{step}");
        }
        b.enemy_mut(front).place((x, y));
        frames(&mut b, 80);
        assert_eq!(b.uses_trace_cursor(id), !near);
        b.detach_ability(&a);
        assert!(!b.uses_trace_cursor(id) && b.enemy(id).tracer.is_none());
    }
}

/// 3100194 keeps the target itself and 30BC548 asks for no UID: an enemy that comes out of the pool in the object of the
/// target before the next search is followed on.
#[test]
fn a_tracer_follows_whoever_its_target_comes_back_as() {
    let late = changed(DOG, CLASS, &[("_searchCoolDown", json!("42c80000"))]);
    let (mut b, _, _) = two();
    let slimes = |b: &BattleController| -> Vec<_> {
        let all = b.enemies().map(|(id, _)| id);
        all.filter(|&id| b.alive(id) && b.unit_key(id) == "enemy_1007_slime_2")
            .collect()
    };
    let mut found = slimes(&b);
    for _ in 0..3600 {
        if found.len() > 1 {
            break;
        }
        frames(&mut b, 1);
        found = slimes(&b);
    }
    let (front, id) = (found[0], found[1]);
    super::funnels::dummy(&mut b, id);
    mark(&mut b, front, "achunt_trace_target");
    let a = attach_of(&late, &mut b, id, DOG, &[]);
    cast(&mut b, &a, front);
    frames(&mut b, 1);
    assert!(b.affecting(&a));
    let object = b.unit(front).object;
    b.finish_me(front, Reason::Withdraw);
    assert!(!b.affecting(&a));
    let next = |b: &BattleController| {
        let mut all = slimes(b).into_iter();
        all.find(|&id| b.unit(id).object == object)
    };
    for _ in 0..1800 {
        if next(&b).is_some() {
            break;
        }
        frames(&mut b, 1);
    }
    let next = next(&b).unwrap();
    assert_ne!(next, front);
    assert!(b.affecting(&a));
    // 27BB040: on its way to the other side it is in no table of units.
    let heard = Arc::new(Mutex::new(Vec::new()));
    let (own, to) = (a.clone(), heard.clone());
    let ask: Listener = Arc::new(move |b, _| to.lock().unwrap().push(b.affecting(&own)));
    let mut turned = b.clone();
    let events = &mut turned.events;
    events.listen(BattleEvent::UnitSwitchSide, true, &ask);
    turned.switch_side(next, BattleSide::Ally);
    assert_eq!(*heard.lock().unwrap(), [true]);
    b.ability_mut(&a).cooldown.make_ready();
    frames(&mut b, 1);
    assert!(b.uses_trace_cursor(id) && b.affecting(&a));
    assert_eq!(goal(&b, id).0, b.root_tile(next).unwrap());
}
