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
pub(super) const FORCES: [f32; 7] = [0., 100., 200., 400., 450., 530., 580.];
const LEFT: Vec2 = (-1., 0.);
const RIGHT: Vec2 = (1., 0.);
const UP: Vec2 = (0., 1.);

pub(super) fn hound() -> (BattleController, InstanceId) {
    let mut b = start(load("main_01-01", &[]));
    advance_until(&mut b, |b| find(b, HOUND).is_some());
    let id = find(&b, HOUND).unwrap();
    assert_eq!(b.enemy(id).map_position(), (0., 3.));
    (b, id)
}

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

pub(super) fn push(b: &mut BattleController, source: InstanceId, target: InstanceId, level: i32) {
    let mut snapshot = Snapshot {
        source: Some(source),
        target: Some(target),
        ..b.snapshot()
    };
    run_as(b, &[knockback(level)], BUFF, &mut snapshot);
}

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

fn captured(at: (&str, &str), from: Vec2, source: Vec2, force: f32) -> Vec<(i32, i32)> {
    path_of(at, from, (from.0 - source.0, from.1 - source.1), force)
}
