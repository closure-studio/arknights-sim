use super::Reason;
use super::ability_tests::{MAIN_01_01, SLIME, SPOT, captured_battle, load};
use super::side_tests::{start, template};
use crate::engine::{BattleController, Fp, InstanceId};
use crate::entity::{Character, ModeEntry, Unit};
use crate::math::Vec2;

const LEFT: Vec2 = (-1., 0.);
const RIGHT: Vec2 = (1., 0.);

/// 95-p56d battle 2, where Meteor (84) turns from right to left at F1312, with her back shown.
fn turning(frame: u32) -> (BattleController, InstanceId) {
    let mut b = captured_battle(include_str!(
        "../../../tests/references/95-p56d.2.main_04-02.trace"
    ));
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
    let found = b.operators().find(|&(id, _)| b.instance_uid(id) == 84);
    let id = found.unwrap().0;
    (b, id)
}

/// The sides that show in the next seven updates: `L` or `R`, small once at rest.
fn sides(mut unit: Unit, dt: Fp) -> String {
    let mut side = |_| {
        unit.tick_turn(dt);
        let pose = unit.pose();
        let side = if pose.left { 'l' } else { 'r' };
        match pose.turn {
            Some(_) => side.to_ascii_uppercase(),
            None => side,
        }
    };
    (0..7).map(&mut side).collect()
}
fn aim(c: &Character) -> [f32; 3] {
    let (body, pose) = (c.unit.body.unwrap(), c.unit.pose());
    let hit = body.hit[usize::from(pose.back)];
    body.graphic.point(hit, pose)
}

/// No capture has one; read in 26A87A4, 26A8E30, 26A8FC0 and 26A92AC.
#[test]
fn a_second_turn_ends_the_first_and_starts_from_rest() {
    let (b, id) = turning(1312);
    let dt = b.delta_play_time_fp();
    assert_eq!(sides(b.unit(id).clone(), dt), "RRLLLll");
    let mut right = b.character(id).clone();
    right.face((0.5, 1.), true);
    let mut left = b.character(id).clone();
    left.face((-0.5, 1.), true);
    let mut c = b.character(id).clone();
    // The first turn shows the right until its second half, which the second cuts short: then
    // the switch to the side of the moment comes at once.
    for (updates, rest, then) in [
        (0, &right, "RRRRRrr"),
        (2, &right, "RRRRRrr"),
        (3, &left, "LLRRRrr"),
        (5, &left, "LLRRRrr"),
        (6, &left, "LLRRRrr"),
    ] {
        c.clone_from(b.character(id));
        for _ in 0..updates {
            c.unit.tick_turn(dt);
        }
        // The same direction again changes nothing.
        let before = aim(&c);
        c.face(LEFT, false);
        assert_eq!(aim(&c), before, "{updates}");
        c.face(RIGHT, false);
        assert_eq!(aim(&c), aim(rest), "{updates}");
        assert_eq!(sides(c.unit.clone(), dt), then, "{updates}");
    }
}

/// MapUtil.CheckClockwise 2BFF368 of what shows and the new direction.
#[test]
fn the_face_and_the_direction_decide_the_way_round() {
    let (b, id) = turning(1312);
    let (up, down) = ((0., 1.), (0., -1.));
    for (from, to, clockwise) in [
        ((-0.5, 1.), RIGHT, true),
        ((0.5, 1.), LEFT, false),
        ((-0.5, -1.), RIGHT, false),
        ((0.5, -1.), LEFT, true),
        (up, down, true),
        (down, up, true),
    ] {
        let mut c = b.character(id).clone();
        c.face(from, true);
        c.face(to, false);
        let (turn, _) = c.unit.pose().turn.unwrap();
        assert_eq!(turn.clockwise, clockwise, "{from:?} {to:?}");
    }
}

#[test]
fn what_forces_a_direction_shows_it_at_once() {
    let (b, id) = turning(1313);
    let rest = |to| {
        let mut c = b.character(id).clone();
        c.face(to, true);
        assert!(c.unit.pose().turn.is_none());
        aim(&c)
    };
    // DEAD turns to the front in any case (2B72194), here to the side of the turn it ends.
    for shown in [(0.5, 1.), (0.5, -1.)] {
        let mut dead = b.clone();
        let c = dead.character_mut(id);
        c.face(shown, true);
        c.face(LEFT, false);
        dead.finish_me(id, Reason::Death);
        assert_eq!(aim(dead.character(id)), rest((-0.5, -1.)), "{shown:?}");
    }
    // An animation of the front alone asks for what shows, not for where the turn goes
    // (26A62F4-FC).
    for (from, to, front) in [((0., 1.), (0., -1.), true), ((0., -1.), (0., 1.), false)] {
        let mut c = b.character(id).clone();
        c.face(from, true);
        c.face(to, false);
        c.show_front();
        let pose = c.unit.pose();
        assert_eq!((pose.back, pose.turn.is_none()), (false, front), "{to:?}");
        assert_eq!(c.unit.back, !front, "{to:?}");
    }
    // The first direction of an enemy (m_firstTouch 26A6160), here not the side of its prefab.
    let mut b = captured_battle(MAIN_01_01);
    let new = loop {
        b.on_tick(|_, _| {});
        let mut enemies = b.enemies().map(|(id, _)| id);
        if let Some(id) = enemies.next() {
            break id;
        }
    };
    let mut hound = b.unit(new).clone();
    let pose = hound.pose();
    assert!(!pose.left && pose.turn.is_none());
    // Its `_switchTime` is 0.1. From below, left is clockwise.
    hound.face(LEFT, false);
    assert!(hound.pose().turn.unwrap().0.clockwise);
    assert_eq!(sides(hound, b.delta_play_time_fp()), "RLLllll");
}

/// Unit.SwitchMode forces the last direction (2BC78BC). No admitted enemy that has two modes shows a
/// turn, so this one gets its second mode here.
#[test]
fn a_mode_switch_ends_the_turn_of_an_enemy_that_looks_sideways() {
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
    let slime = template(&run, SLIME);
    let modes = &mut run.enemies[slime].combat.as_mut().unwrap().modes;
    modes.push(ModeEntry {
        path_id: 1,
        slots: Ok(Default::default()),
    });
    let mut b = start(run);
    let id = loop {
        b.on_tick(|_, _| {});
        let found = b.enemies().map(|(id, _)| id).next();
        if let Some(id) = found {
            break id;
        }
    };
    let dt = b.delta_play_time_fp();
    // It moves to the left, turns to the right and still shows the left.
    b.unit_mut(id).face(LEFT, true);
    b.unit_mut(id).face(RIGHT, false);
    b.unit_mut(id).tick_turn(dt);
    let pose = b.unit(id).pose();
    assert!(pose.left && pose.turn.is_some());
    let mut up = b.clone();
    assert!(b.switch_mode(id, 1).unwrap());
    let pose = b.unit(id).pose();
    assert!(!pose.left && pose.turn.is_none());
    // Its animator knows only left and right (26B4D0C): from any other direction the turn goes on.
    up.unit_mut(id).face((0., 1.), false);
    assert!(up.switch_mode(id, 1).unwrap());
    let pose = up.unit(id).pose();
    assert!(pose.left && pose.turn.is_some());
}
