use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, stunning};
use super::node_tests::{if_not, knockback, run_as, with};
use super::side_tests::{advance_until, events, find, start};
use super::talent_tests::uids;
use super::*;
use crate::engine::action::BUFF;
use crate::engine::context::Snapshot;
use crate::engine::{Attribute, Buff, EnemyState, InstanceId, ObjectPtr};

use crate::math::{Vec2, nds, round4};
use crate::stage::map::MotionMode;

const HOUND: &str = "enemy_1000_gopro_2";
const LEVEL_1: f32 = FORCES[4];
/// `pushForces` of gamedata_const.json.
pub(super) const FORCES: [f32; 7] = [0., 100., 200., 400., 450., 530., 580.];
const LEFT: Vec2 = (-1., 0.);
const RIGHT: Vec2 = (1., 0.);
const UP: Vec2 = (0., 1.);

/// The first hound of main_01-01, on its start tile at x = 0 and y = 3, before its first update.
pub(super) fn hound() -> (BattleController, InstanceId) {
    let mut b = start(load("main_01-01", &[]));
    advance_until(&mut b, |b| find(b, HOUND).is_some());
    let id = find(&b, HOUND).unwrap();
    assert_eq!(b.enemy(id).map_position(), (0., 3.));
    (b, id)
}

/// Puts an enemy at `to`, as the block displacement does, and lets it go.
pub(super) fn put(b: &mut BattleController, enemy: InstanceId, to: Vec2) {
    let anyone = b.units().next().unwrap().0;
    b.enemy_mut(enemy).blocker = ObjectPtr::new(b, anyone);
    b.slide(enemy, to);
    while rounded(b.enemy(enemy).map_position()) != to {
        b.on_tick(|_, _| {});
    }
    b.enemy_mut(enemy).blocker = ObjectPtr::NULL;
    b.release_from_blocker(enemy);
}

/// A push of `level` by the node.
pub(super) fn push(b: &mut BattleController, source: InstanceId, target: InstanceId, level: i32) {
    let mut snapshot = Snapshot {
        source: Some(source),
        target: Some(target),
        ..b.snapshot()
    };
    run_as(b, &[knockback(level)], BUFF, &mut snapshot);
}

/// The positions after each further update in UNBALANCE, and the state that follows.
fn slide(b: &mut BattleController, id: InstanceId) -> (Vec<Vec2>, Option<EnemyState>) {
    let mut path = Vec::new();
    loop {
        b.on_tick(|_, _| {});
        let state = b.enemy(id).state();
        if state != Some(EnemyState::Unbalance) {
            return (path, state);
        }
        path.push(b.enemy(id).map_position());
    }
}

fn rounded((x, y): Vec2) -> Vec2 {
    (round4(x), round4(y))
}

/// 2B98950 runs before the coroutine that pushes it (26D9764).
#[test]
fn position_writeback_precedes_a_late_push() {
    let (mut b, id) = hound();
    b.on_tick(|_, _| {}); // BORN -> MOVE, before the first step.
    let mut walking = b.clone();
    b.invoke_next_fixed_frame(None, move |b| b.knock_back(id, RIGHT, LEVEL_1, true));
    for battle in [&mut walking, &mut b] {
        battle.on_tick(|_, _| {});
    }
    let x = walking.enemy(id).map_position().0;
    assert_eq!(walking.enemy(id).state(), Some(EnemyState::Move));
    assert_ne!(x, round4(x));
    assert_eq!(x, (round4(x) - 4.) + 4.);
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Unbalance));
    assert_eq!(b.enemy(id).map_position().0, x);
    b.on_tick(|_, _| {});
    let pushed = b.enemy(id).map_position();
    assert_ne!(pushed.0, x);
    assert_eq!(pushed, rounded(pushed));
}

/// 2B9A9F4 switches off the body after the ninth simulation; 2B908E8 keeps running.
#[test]
fn position_writeback_stops_after_the_disappear_coroutine() {
    let (mut b, id) = hound();
    b.set_position(id, (0.1, 3.));
    b.set_disappeared(id, true);
    super::buff_tests::run_for(&mut b, 9);
    assert!(b.enemy(id).hidden);
    let trip = (0.1_f32 - 4.) + 4.;
    assert_eq!(b.enemy(id).map_position().0, trip);
    b.on_tick(|_, _| {});
    assert_eq!(b.enemy(id).map_position().0, 0.1);
    b.set_disappeared(id, false);
    b.on_tick(|_, _| {});
    assert_eq!(b.enemy(id).map_position().0, trip);
}

/// 561CF4 / 561E20: the simulated flag, not the ability to take forces, gates write-back.
#[test]
fn a_stationary_kinematic_body_writes_back_only_while_simulated() {
    let (mut b, id) = hound();
    b.enemy_mut(id).body.dynamic = false;
    for (simulated, expected) in [(true, (0.1_f32 - 4.) + 4.), (false, 0.1)] {
        b.enemy_mut(id).body.simulated = simulated;
        b.set_position(id, (0.1, 3.));
        assert_eq!(b.enemy(id).map_position().0, 0.1);
        b.simulate_physics(b.delta_play_time());
        assert_eq!(b.enemy(id).map_position().0, expected);
    }
}

#[test]
fn a_free_push_slides_by_the_native_path() {
    let (mut b, id) = hound();
    b.knock_back(id, RIGHT, LEVEL_1, true);
    let (path, next) = slide(&mut b, id);
    // In ten-thousandths of a tile.
    let expected = [
        1445, 2836, 4172, 5454, 6681, 7854, 8972, 10036, 11046, 12001, 12901, 13747, 14539, 15276,
        15958, 16586, 17160, 17679, 18144, 18554, 18910, 19211, 19458, 19650, 19788, 19871,
    ];
    // 2B98950 stores the local position after the physics write-back, not before.
    let bits: Vec<_> = path.iter().map(|p| p.0.to_bits()).collect();
    assert_eq!(bits, expected.map(|x| (x as f32 / 1e4).to_bits()));
    assert!(path.iter().all(|p| p.1 == 3.));
    // Update 27 finds it slow enough, before the physics, and only the next one walks.
    assert_eq!(next, Some(EnemyState::Move));
    assert_eq!(b.enemy(id).map_position(), ((path[25].0 - 4.) + 4., 3.));
    b.on_tick(|_, _| {});
    assert!(b.enemy(id).map_position().0 > path[25].0);
}

#[test]
fn the_body_moves_about_the_centre_of_its_capsule() {
    let (mut b, id) = hound();
    put(&mut b, id, (4., 3.5));
    b.knock_back(id, UP, LEVEL_1, true);
    let (path, _) = slide(&mut b, id);
    // About its feet it would end at 5.4868.
    assert_eq!(rounded(path[25]), (4., 5.4871));
}

/// Spot at (3, 1), looking right, and the hound at (3, 2).
fn beside_spot() -> (BattleController, InstanceId, InstanceId) {
    let mut run = load("main_01-01", &[(SPOT, 1, (3, 1), 1)]);
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| find(b, HOUND).is_some());
    let id = find(&b, HOUND).unwrap();
    let spot = b.operators().next().unwrap().0;
    put(&mut b, id, (2., 3.));
    (b, spot, id)
}

#[test]
fn the_force_level_less_the_mass_level_picks_the_force() {
    let (b, spot, id) = beside_spot();
    // Force level of the buff and of the operator, mass level, end and updates in UNBALANCE.
    for (force, base, mass, x, updates) in [
        (1, 0, 3, 2.0849, 5),
        (1, 0, 2, 2.3737, 11),
        (2, 0, 2, 3.5623, 23),
        (0, 1, 0, 3.987, 26),
        (2, 0, 0, 4.7737, 31),
        (3, 0, 0, 5.3303, 34),
        (3, 1, 0, 5.3303, 34),
    ] {
        let mut b = b.clone();
        b.unit_mut(spot)
            .overwrite(Attribute::BaseForceLevel, Fp::from(base));
        b.unit_mut(id)
            .overwrite(Attribute::MassLevel, Fp::from(mass));
        b.unit_mut(id).left = false;
        push(&mut b, spot, id, force);
        assert!(b.unit(id).left, "it faces what pushes it");
        let (path, _) = slide(&mut b, id);
        let end = rounded(*path.last().unwrap());
        assert_eq!(
            (end, path.len()),
            ((x, 3.), updates),
            "{force} {base} {mass}"
        );
    }
}

/// Spot holds the first slime of main_00-01, which has just begun to strike it.
pub(super) fn held() -> (BattleController, InstanceId, InstanceId) {
    let mut b = start(load("main_00-01", &[(SPOT, 160, (2, 6), 1)]));
    let casts = |b: &BattleController, id| {
        b.unit(id)
            .parts
            .iter()
            .map(|a| b.ability(a))
            .any(|a| a.cast.active)
    };
    advance_until(&mut b, |b| {
        b.enemies()
            .any(|(id, _)| b.blocker(id).is_some() && casts(b, id))
    });
    let (id, _) = b
        .enemies()
        .find(|&(id, _)| b.blocker(id).is_some())
        .unwrap();
    let spot = b.blocker(id).unwrap();
    (b, spot, id)
}

#[test]
fn a_push_without_force_changes_nothing() {
    let (mut b, spot, id) = held();
    b.unit_mut(id).overwrite(Attribute::MassLevel, Fp::from(4));
    push(&mut b, spot, id, 1);
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Combat));
    assert_eq!(b.blocker(id), Some(spot));
    assert!(
        b.unit(id)
            .parts
            .iter()
            .map(|a| b.ability(a))
            .any(|a| a.cast.active)
    );
}

/// 327A4D0-5F8: only the target has to be an enemy. An enemy pushes with its own force level from where it
/// stands, and from its own place it has no direction.
#[test]
fn an_enemy_can_push_as_well() {
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().count() == 2);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    let (id, other) = (ids[0], ids[1]);
    put(&mut b, id, (5., 3.));
    put(&mut b, other, (7., 3.));
    b.unit_mut(id).overwrite(Attribute::MassLevel, Fp::from(2));
    let from = b.enemy(id).map_position().0;
    // How far it goes along the row.
    let pushed = |source, base| {
        let mut b = b.clone();
        b.unit_mut(source)
            .overwrite(Attribute::BaseForceLevel, Fp::from(base));
        let mut snapshot = Snapshot {
            source: Some(source),
            target: Some(id),
            ..b.snapshot()
        };
        assert!(run_as(&mut b, &[knockback(1)], BUFF, &mut snapshot));
        assert_eq!(b.enemy(id).state(), Some(EnemyState::Unbalance));
        let (path, _) = slide(&mut b, id);
        path.last().map_or(0., |end| round4(end.0 - from))
    };
    assert_eq!(pushed(id, 0), 0.);
    // As far as an operator pushes it from the other side.
    assert_eq!([pushed(other, 0), pushed(other, 1)], [-0.3737, -1.5623]);
}

/// The buff of a push is over with its start (274D730): it takes a UID, NewBuff returns none and nothing stays
/// on the target. Its node returns whether there was any force (327A750-7B0).
#[test]
fn the_buff_of_a_push_takes_a_uid_and_does_not_stay() {
    let (b, spot, id) = held();
    let weak = -9;
    // One that finds no enemy to move is as good as one without force.
    let fails = || knockback(1).but("_target", "SOURCE".into());
    for (nodes, moves) in [
        (vec![knockback(weak)], false),
        (vec![knockback(1)], true),
        (vec![fails(), knockback(1)], false),
        (vec![fails(), if_not(), knockback(1)], true),
        (vec![knockback(1), if_not(), knockback(1)], true),
    ] {
        let mut b = b.clone();
        let before = uids(&b, id);
        let from = b.trace().unwrap().len();
        let instant = Buff {
            lifetime: Some(Fp::from(0)),
            ..buff("push", &[])
        };
        let push = with(instant, &[(BuffEvent::BuffStart, nodes)]);
        assert_eq!(b.bring(id, Some(spot), push.clone()), None);
        assert_eq!(b.bring(id, None, push), None);
        let moved = b.enemy(id).state() == Some(EnemyState::Unbalance);
        assert_eq!(moved, moves);
        assert_eq!(uids(&b, id), before);
        let rows = b.trace().unwrap()[from..].iter();
        let rows = rows.filter_map(|r| match r.event {
            Event::BuffNew { buff, .. } => Some(("new", buff)),
            Event::BuffOn { buff, .. } => Some(("on", buff)),
            Event::BuffOff { buff, .. } => Some(("off", buff)),
            _ => None,
        });
        let first = before.last().map_or(0, |last| *last) + 1;
        let one = |uid| [("new", uid), ("off", uid), ("on", 0)];
        assert!(rows.eq([one(first), one(first + 1)].concat()));
        let next = b.add_buff(id, None, buff("next", &[])).unwrap().unwrap();
        assert_eq!(next.uid, before.last().map_or(0, |last| *last) + 3);
    }
}

#[test]
fn a_push_ends_the_cast_and_the_block_until_it_is_over() {
    let (mut b, spot, id) = held();
    // Close to Spot, who keeps it in reach to the end of the push.
    b.slide(id, (6.1, 2.));
    while b.enemy(id).map_position() != (6.1, 2.) {
        b.on_tick(|_, _| {});
    }
    let uid = b.instance_uid(id);
    let hits = |b: &BattleController| {
        events(b)
            .filter(|e| matches!(e, Event::Modify { target_type: 0, source, .. } if *source == uid))
            .count()
    };
    push(&mut b, spot, id, -1);
    assert!(events(&b).any(|e| matches!(e, Event::CastEnd { uid: u, reason: 1, .. } if *u == uid)),);
    let before = hits(&b);
    let from = b.trace().unwrap().len();
    while b.enemy(id).state() == Some(EnemyState::Unbalance) {
        assert!(b.blocker(id).is_none() && b.blocked_by(spot).is_empty());
        b.on_tick(|_, _| {});
    }
    // Spot has looked for enemies to block meanwhile.
    let operator = b.instance_uid(spot);
    let slid = &b.trace().unwrap()[from..];
    assert!(
        slid.iter()
            .any(|r| matches!(r.event, Event::Search { uid, .. } if uid == operator))
    );
    advance_until(&mut b, |b| b.blocker(id).is_some());
    assert_eq!(hits(&b), before);
}

#[test]
fn a_stun_runs_on_during_a_push_and_shows_after_it() {
    let (mut b, id) = hound();
    b.on_tick(|_, _| {});
    let stun = |b: &mut BattleController| {
        let lifetime = Some(Fp::from_float(2.5));
        let buff = Buff {
            lifetime,
            ..stunning()
        };
        b.add_buff(id, None, buff).unwrap();
    };
    let free_at = |b: &mut BattleController| {
        b.on_tick(|_, _| {});
        advance_until(b, |b| b.enemy(id).state() == Some(EnemyState::Move));
        b.fixed_frame_cnt()
    };
    let mut only_stunned = b.clone();
    stun(&mut only_stunned);
    let end = free_at(&mut only_stunned);

    let mut late = b.clone();
    b.knock_back(id, RIGHT, LEVEL_1, true);
    stun(&mut b);
    let (path, next) = slide(&mut b, id);
    assert_eq!((path.len(), next), (26, Some(EnemyState::Stun)));
    assert_eq!(free_at(&mut b), end);

    // STUN lets it go for a push (2B95850).
    stun(&mut late);
    late.on_tick(|_, _| {});
    assert_eq!(late.enemy(id).state(), Some(EnemyState::Stun));
    late.knock_back(id, RIGHT, LEVEL_1, true);
    let (path, next) = slide(&mut late, id);
    assert_eq!((path.len(), next), (26, Some(EnemyState::Stun)));
}

#[test]
fn a_second_push_adds_its_speed_and_renews_the_protection() {
    let (b, id) = hound();
    let mut faster = b.clone();
    put(&mut faster, id, (2., 3.));
    faster.knock_back(id, RIGHT, FORCES[1], true);
    faster.on_tick(|_, _| {});
    faster.knock_back(id, RIGHT, FORCES[2], true);
    let (path, _) = slide(&mut faster, id);
    assert_eq!(
        (rounded(*path.last().unwrap()), path.len()),
        ((2.7996, 3.), 16)
    );

    // Two that cancel out leave it where it is, for three updates after the second one.
    let mut still = b;
    still.knock_back(id, RIGHT, LEVEL_1, true);
    still.knock_back(id, LEFT, LEVEL_1, true);
    still.on_tick(|_, _| {});
    still.knock_back(id, (0., 0.), LEVEL_1, true);
    let (path, next) = slide(&mut still, id);
    assert_eq!(path, [(0., 3.); 3]);
    assert_eq!(next, Some(EnemyState::Move));
}

#[test]
fn a_push_past_a_checkpoint_is_walked_back() {
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    // Beside the checkpoint (3, 3), whose reach is 0.05.
    put(&mut b, id, (3.6, 3.2));
    let next = b.enemy(id).cursor_index();
    b.knock_back(id, LEFT, FORCES[2], true);
    b.knock_back(id, LEFT, FORCES[1], true);
    let (path, _) = slide(&mut b, id);
    let (x, _) = *path.last().unwrap();
    assert!(x < 2.8 && b.enemy(id).cursor_index() == next);
    advance_until(&mut b, |b| b.enemy(id).cursor_index() > next);
    let (x, y) = b.enemy(id).map_position();
    assert!((x - 3.).abs() < 0.1 && (y - 3.).abs() < 0.1);
}

#[test]
fn a_push_onto_the_exit_leaves_through_it() {
    let (mut b, id) = hound();
    let life = b.game().unwrap().life_point();
    put(&mut b, id, (7., 3.));
    b.knock_back(id, RIGHT, FORCES[3], true);
    while b.enemy(id).state().is_some() {
        assert_eq!(b.enemy(id).state(), Some(EnemyState::Unbalance));
        b.on_tick(|_, _| {});
    }
    assert_eq!(b.game().unwrap().life_point(), life - 1);
}

#[test]
fn a_dead_enemy_slides_no_further() {
    let (mut b, id) = hound();
    b.knock_back(id, RIGHT, LEVEL_1, true);
    b.on_tick(|_, _| {});
    let position = b.enemy(id).map_position();
    b.finish_me(id, Reason::HpZero);
    b.on_tick(|_, _| {});
    // 2B97CC4 / 2B89F74 wake the body; 2B97D24 unregisters the rounding callback.
    assert_eq!(b.enemy(id).map_position(), ((position.0 - 4.) + 4., 3.));
}

#[test]
fn pushed_enemies_pass_through_each_other() {
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().count() == 2);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    put(&mut b, ids[1], (6.5, 2.));
    b.add_buff(ids[1], None, stunning()).unwrap();
    put(&mut b, ids[0], (5.5, 2.));
    let mut alone = b.clone();
    alone.finish_me(ids[1], Reason::HpZero);
    let stands = b.enemy(ids[1]).map_position();
    for b in [&mut b, &mut alone] {
        b.knock_back(ids[0], RIGHT, LEVEL_1, true);
    }
    let (path, _) = slide(&mut b, ids[0]);
    assert!(path.last().unwrap().0 > 7.);
    assert_eq!(path, slide(&mut alone, ids[0]).0);
    assert_eq!(b.enemy(ids[1]).map_position(), stands);
}

#[test]
fn the_physics_writes_back_in_the_order_of_the_pushes() {
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().count() == 2);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    let registered = |b: &BattleController| b.object_manager.physic_objects.clone();
    b.knock_back(ids[1], RIGHT, LEVEL_1, true);
    b.knock_back(ids[0], RIGHT, LEVEL_1, true);
    // The second push of the same slide does not register it again.
    b.knock_back(ids[1], RIGHT, LEVEL_1, true);
    assert_eq!(registered(&b), [ids[1], ids[0]]);
    b.finish_me(ids[1], Reason::HpZero);
    assert_eq!(registered(&b), [ids[0]]);
    slide(&mut b, ids[0]);
    assert_eq!(registered(&b), []);
    b.knock_back(ids[0], RIGHT, LEVEL_1, true);
    assert_eq!(registered(&b), [ids[0]]);
}

/// The path of the first `enemy` of `stage`, put at `from` and pushed, in ten-thousandths of a tile.
fn path_of(
    (stage, enemy): (&str, &str),
    from: Vec2,
    direction: Vec2,
    force: f32,
) -> Vec<(i32, i32)> {
    let mut b = start(load(stage, &[]));
    advance_until(&mut b, |b| find(b, enemy).is_some());
    let id = find(&b, enemy).unwrap();
    put(&mut b, id, from);
    b.knock_back(id, nds(direction), force, true);
    let whole = |x: f32| (x * 1e4).round() as i32;
    let (path, next) = slide(&mut b, id);
    assert_eq!(next, Some(EnemyState::Move));
    path.into_iter()
        .map(|(x, y)| (whole(x), whole(y)))
        .collect()
}

/// A push by the second skill of Croissant on the tile `source`, from 92-p56a.
fn captured(at: (&str, &str), from: Vec2, source: Vec2, force: f32) -> Vec<(i32, i32)> {
    path_of(at, from, (from.0 - source.0, from.1 - source.1), force)
}

#[test]
fn a_push_straight_into_a_tile_ends_there() {
    // Battle 0, F1428: it stops within the fourth update, before it enters the tile (7, 3).
    let enemy = ("wk_armor_2", "enemy_1029_shdsbr_2");
    assert_eq!(
        captured(enemy, (3.0083, 6.), (3., 5.), 400.),
        [
            (30094, 61279),
            (30104, 62503),
            (30114, 63673),
            (30117, 63952)
        ]
    );
}

#[test]
fn a_push_onto_a_corner_is_turned_back() {
    // Battle 3, F1963: at the lower right corner of the tile (4, 3).
    let enemy = ("main_01-01", "enemy_1007_slime_2");
    let expected = [
        (41887, 32475),
        (40557, 32881),
        (39279, 33271),
        (38053, 33645),
        (36879, 34003),
        (35757, 34345),
        (35735, 34305),
    ];
    assert_eq!(captured(enemy, (4.327, 3.2053), (5., 3.), 450.), expected);
}

#[test]
fn a_push_between_two_tiles_touches_both() {
    // Battle 5, F1563: into the tiles (2, 9) and (3, 9).
    let enemy = ("wk_armor_3", "enemy_1029_shdsbr");
    let expected = [
        (78089, 27719),
        (79428, 27341),
        (80714, 26978),
        (81948, 26630),
        (83129, 26297),
        (83950, 26037),
    ];
    assert_eq!(captured(enemy, (7.6698, 2.8111), (7., 3.), 450.), expected);
}

#[test]
fn a_skewed_push_slides_along_an_edge_to_the_next_tile() {
    // Battle 1, F1454: the friction at the tile (4, 3) takes much of its speed, then it slides along
    // to the corner of (4, 2), which sends it away.
    let enemy = ("wk_armor_2", "enemy_1029_shdsbr");
    let expected = [
        (28578, 48722),
        (27607, 48048),
        (26999, 48048),
        (26446, 48048),
        (25947, 48048),
        (25503, 48048),
        (25113, 48048),
        (24796, 48082),
        (24533, 48110),
        (24324, 48133),
        (24169, 48150),
        (24069, 48161),
        (24023, 48166),
    ];
    assert_eq!(captured(enemy, (2.9653, 4.9688), (3., 5.), 450.), expected);
}

#[test]
fn a_push_among_tiles_takes_the_native_path() {
    // What b2World::Step of libunity makes of them, run in an emulator that repeats every update of
    // 92-p56a. They show what the pushes there leave open; the last six begin inside of a tile.
    let hound = |from, direction, force, expected: &[(i32, i32)]| {
        // The isolated b2World contains the tile fixtures only, not the scene's DeathArea.
        let (mut b, id) = hound();
        put(&mut b, id, from);
        b.knock_back(id, nds(direction), force, true);
        let map = b.map().clone();
        let mut path = Vec::new();
        loop {
            let dt = b.advance_clock();
            b.tick_content(id, dt);
            if b.enemy(id).state() != Some(EnemyState::Unbalance) {
                break;
            }
            b.object_manager.simulate(&map, &[], dt.as_float());
            b.set_position(id, b.enemy(id).map_position());
            let (x, y) = b.enemy(id).map_position();
            let whole = |v: f32| (v * 1e4).round() as i32;
            path.push((whole(x), whole(y)));
        }
        assert_eq!(b.enemy(id).state(), Some(EnemyState::Move));
        assert_eq!(&path[..expected.len()], expected, "{from:?} {direction:?}");
    };
    hound(
        (2.3, 3.1),
        (1., -2.),
        580.,
        &[(23840, 29320), (24525, 28048)],
    );
    // Two tiles at once, in the order of their contacts.
    hound(
        (4.65, 0.75),
        (-1., -1.),
        200.,
        &[(46067, 7067), (46081, 6845), (46092, 6677)],
    );
    hound(
        (1.3, 3.1),
        (-1., -2.),
        450.,
        &[
            (12354, 29707),
            (11732, 28463),
            (11407, 28044),
            (11342, 28045),
        ],
    );
    hound((5.4, 0.45), (1., 0.), 450., &[(53982, 4500), (53970, 4500)]);
    hound(
        (4.8, 1.3),
        (3., 1.),
        580.,
        &[
            (49782, 13594),
            (51513, 14171),
            (53192, 14731),
            (53950, 15013),
        ],
    );
    // A corner meets the side of the capsule.
    hound(
        (5.4, 1.45),
        (-3., 1.),
        450.,
        &[
            (52629, 14957),
            (51309, 15397),
            (50041, 15820),
            (48825, 16225),
            (47660, 16613),
            (46547, 16984),
            (46050, 17183),
        ],
    );
    hound(
        (1.65, -0.25),
        (2., -1.),
        200.,
        &[(15926, -2555), (15926, -2555)],
    );
    hound(
        (0.47, 0.65),
        (-1., -3.),
        200.,
        &[(6042, 5997), (6049, 6134)],
    );
    // A tile is met 0.1 ahead of the capsule.
    hound((2.8, 0.3), (-1., 1.), 580., &[(25926, 3950), (25926, 3950)]);
    // An update begins with the impulses of the last one, each kept by the features that touch.
    hound(
        (0.4, 0.45),
        (-1., -3.),
        580.,
        &[(5926, 2405), (5926, 1390), (5926, 905)],
    );
    hound(
        (3.4, 2.45),
        (-1., 3.),
        580.,
        &[(34074, 26045), (34074, 27535), (34074, 29484)],
    );
    hound(
        (2.47, -0.35),
        (-1., 1.),
        580.,
        &[(24074, -2703), (24074, -2703)],
    );
}

#[test]
fn a_kinematic_body_takes_no_impulse() {
    let mut b = start(load("main_00-04", &[]));
    advance_until(&mut b, |b| {
        b.enemies().any(|(_, e)| e.motion == MotionMode::Fly)
    });
    let id = b
        .enemies()
        .find(|(_, e)| e.motion == MotionMode::Fly)
        .unwrap()
        .0;
    let position = b.enemy(id).map_position();
    b.knock_back(id, RIGHT, LEVEL_1, true);
    assert_eq!(slide(&mut b, id).0, [position; 3]);
}
