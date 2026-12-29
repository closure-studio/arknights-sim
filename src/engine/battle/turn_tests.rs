use super::Reason;
use super::ability_tests::{MAIN_01_01, SLIME, SPOT, captured_battle, load};
use super::buff_tests::crowd;
use super::flag_tests::gives;
use super::modifier_tests::{Log as Told, does};
use super::push_tests::hound;
use super::side_tests::{advance_until, start, template};
use crate::engine::{
    BattleController, BuffEvent, FIXED_DELTA_TIME_FP, Flag, InstanceId, Listener, UnitEvent,
};
use crate::entity::MountKind;
use crate::math::Vec2;
use crate::parts::unit::UNITS;
use crate::read::{Field, Log};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

const LEFT: Vec2 = (-1., 0.);
const RIGHT: Vec2 = (1., 0.);
const UP: Vec2 = (0., 1.);

/// 95-p56d battle 2, where Meteor (84) turns from right to left at F1312, with her back shown.
pub(super) fn turning(frame: u32) -> (BattleController, InstanceId) {
    let mut b = captured_battle(
        72,
        "stage main_04-02
run seed=78182649
member 2147483654 char_126_shotst 1 1 0 0 -1 0
op 4212aaa2 0 2147483654 2 4 0
",
    );
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
    let found = b.operators().find(|&(id, _)| b.instance_uid(id) == 84);
    let id = found.unwrap().0;
    (b, id)
}

/// The sides that show in the next seven updates: `L` or `R`, small once at rest.
fn sides(b: &BattleController, id: InstanceId) -> String {
    let mut b = b.clone();
    let mut side = |_| {
        b.tick_tweens(FIXED_DELTA_TIME_FP);
        let pose = b.unit(id).pose();
        let side = if pose.left { 'l' } else { 'r' };
        match pose.turn {
            Some(_) => side.to_ascii_uppercase(),
            None => side,
        }
    };
    (0..7).map(&mut side).collect()
}
fn aim(b: &BattleController, id: InstanceId) -> [f32; 3] {
    let c = b.character(id);
    let (body, pose) = (c.unit.body.as_ref().unwrap(), c.unit.pose());
    let hit = body.mounts[usize::from(MountKind::HIT.0)].unwrap()[usize::from(pose.back)];
    body.graphic.as_ref().unwrap().point(hit, pose)
}

fn grani() -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[("char_220_grani", 30, (2, 2), 1)]);
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().any(|(id, _)| b.unit(id).located));
    let id = super::skill_tests::only(&b);
    (b, id)
}

#[test]
fn a_turn_without_the_playing_clip_resumes_the_destination_track() {
    let (mut b, id) = grani();
    b.face_to(id, UP, true, false);
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.tick_animation(id, 0.125);
    let idle = b.unit(id).playback.as_ref().unwrap().elapsed;
    b.face_to(id, RIGHT, true, false);
    b.play_at_speed(id, "Attack", 1.).unwrap();
    b.tick_animation(id, 0.1);
    let point = b.mount_point(id, MountKind(5));
    let events = super::modifier_tests::brought(&mut b, id, &[UnitEvent::Attack]);
    b.face_to(id, UP, true, false);
    let p = b.unit(id).playback.as_ref().unwrap();
    assert_eq!((p.face.name.as_ref(), p.elapsed), ("Idle", idle));
    assert_eq!(b.mount_point(id, MountKind(5)), point);
    b.tick_animation(id, 0.25);
    assert_ne!(b.mount_point(id, MountKind(5)), point);
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn a_back_only_attack_does_not_wait_for_the_half_turn() {
    let (mut b, id) = grani();
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let target = b.enemies().next().unwrap().0;
    b.set_position(target, (2., 3.));
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    assert!(!b.unit(id).pose().back);
    assert!(b.cast_on(&attack, Some(target), None, true));
    assert!(b.unit(id).pose().back);
    assert_eq!(
        b.unit(id).playback.as_ref().unwrap().face.name.as_ref(),
        "Attack_Up"
    );
    let events = super::modifier_tests::brought(&mut b, id, &[UnitEvent::Attack]);
    b.tick_animation(id, 0.4);
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[test]
fn a_normal_turn_syncs_the_track_only_when_it_shows_the_new_face() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.face_to(id, (0., -1.), true, false);
    b.play_at_speed(id, "Idle", 1.).unwrap();
    let face = |b: &BattleController| b.unit(id).playback.as_ref().unwrap().face.clone();
    let front = face(&b);
    b.face_to(id, UP, false, false);
    assert!(!b.unit(id).pose().back);
    assert!(Arc::ptr_eq(&face(&b), &front));
    let mut forced = b.clone();
    forced.face_to(id, UP, true, false);
    assert!(forced.unit(id).pose().back);
    let back = face(&forced);
    assert!(!Arc::ptr_eq(&back, &front));
    for _ in 0..3 {
        b.tick_tweens(FIXED_DELTA_TIME_FP);
        let expected = if b.unit(id).pose().back {
            &back
        } else {
            &front
        };
        assert!(Arc::ptr_eq(&face(&b), expected));
    }
    assert!(b.unit(id).pose().back);
}

/// No capture has one; read in 26A87A4, 26A8E30, 26A8FC0 and 26A92AC.
#[test]
fn a_second_turn_ends_the_first_and_starts_from_rest() {
    let (b, id) = turning(1312);
    assert_eq!(sides(&b, id), "RRLLLll");
    let rest = |to| {
        let mut b = b.clone();
        b.face_to(id, to, true, false);
        aim(&b, id)
    };
    let (right, left) = (rest((0.5, 1.)), rest((-0.5, 1.)));
    // The first turn shows the right until its second half, which the second cuts short: then
    // the switch to the side of the moment comes at once.
    for (updates, rest, then) in [
        (0, right, "RRRRRrr"),
        (2, right, "RRRRRrr"),
        (3, left, "LLRRRrr"),
        (5, left, "LLRRRrr"),
        (6, left, "LLRRRrr"),
    ] {
        let mut b = b.clone();
        for _ in 0..updates {
            b.tick_tweens(FIXED_DELTA_TIME_FP);
        }
        // The same direction again changes nothing.
        let before = aim(&b, id);
        b.face_to(id, LEFT, false, false);
        assert_eq!(aim(&b, id), before, "{updates}");
        b.face_to(id, RIGHT, false, false);
        assert_eq!(aim(&b, id), rest, "{updates}");
        assert_eq!(sides(&b, id), then, "{updates}");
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
        let mut b = b.clone();
        b.face_to(id, from, true, false);
        b.face_to(id, to, false, false);
        let turn = b.unit(id).pose().turn.unwrap();
        assert_eq!(turn.clockwise, clockwise, "{from:?} {to:?}");
    }
}

#[test]
fn what_forces_a_direction_shows_it_at_once() {
    let (b, id) = turning(1313);
    let rest = |to| {
        let mut b = b.clone();
        b.face_to(id, to, true, false);
        assert!(b.unit(id).pose().turn.is_none());
        aim(&b, id)
    };
    // DEAD turns to the front in any case (2B72194), here to the side of the turn it ends.
    for shown in [(0.5, 1.), (0.5, -1.)] {
        let mut dead = b.clone();
        dead.face_to(id, shown, true, false);
        dead.face_to(id, LEFT, false, false);
        dead.finish_me(id, Reason::HpZero);
        assert_eq!(aim(&dead, id), rest((-0.5, -1.)), "{shown:?}");
    }
    // An animation of the front alone asks for what shows, not for where the turn goes
    // (26A62F4-FC).
    for (from, to, front) in [((0., 1.), (0., -1.), true), ((0., -1.), (0., 1.), false)] {
        let mut b = b.clone();
        b.face_to(id, from, true, false);
        b.face_to(id, to, false, false);
        b.show_animation_face(id, false);
        let pose = b.unit(id).pose();
        assert_eq!((pose.back, pose.turn.is_none()), (false, front), "{to:?}");
        assert_eq!(b.unit(id).back, !front, "{to:?}");
    }
    // The first direction of an enemy (m_firstTouch 26A6160), here not the side of its prefab.
    let mut b = captured_battle(274, MAIN_01_01);
    let new = loop {
        b.on_tick(|_, _| {});
        let mut enemies = b.enemies().map(|(id, _)| id);
        if let Some(id) = enemies.next() {
            break id;
        }
    };
    let pose = b.unit(new).pose();
    assert!(!pose.left && pose.turn.is_none());
    // Its `_switchTime` is 0.1. From below, left is clockwise.
    b.face_to(new, LEFT, false, false);
    assert!(b.unit(new).pose().turn.unwrap().clockwise);
    assert_eq!(sides(&b, new), "RLLllll");
    // It slides to where it is blocked at the same time, in a fifth of a second.
    let ((x, y), mut blocked) = (b.enemy(new).map_position(), b.clone());
    blocked.slide(new, (x + 0.5, y));
    blocked.tick_tweens(FIXED_DELTA_TIME_FP);
    assert!((blocked.enemy(new).map_position().0 - x - 0.5 / 6.).abs() < 1e-3);
    assert_eq!(sides(&blocked, new), "LLlllll");
}

/// Unit.SwitchMode forces the last direction (2BC78BC). No admitted enemy that has two modes shows a
/// turn, so this one gets its second mode here.
#[test]
fn a_mode_switch_ends_the_turn_of_an_enemy_that_looks_sideways() {
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
    let slime = template(&run, SLIME);
    let modes = &mut run.enemies[slime].combat.modes;
    modes.push(modes[0].empty(1));
    let mut b = start(run);
    let id = loop {
        b.on_tick(|_, _| {});
        let found = b.enemies().map(|(id, _)| id).next();
        if let Some(id) = found {
            break id;
        }
    };
    // It moves to the left, turns to the right and still shows the left.
    b.face_to(id, LEFT, true, false);
    b.face_to(id, RIGHT, false, false);
    b.tick_tweens(FIXED_DELTA_TIME_FP);
    let pose = b.unit(id).pose();
    assert!(pose.left && pose.turn.is_some());
    let mut up = b.clone();
    assert!(b.switch_mode(id, 1).unwrap());
    let pose = b.unit(id).pose();
    assert!(!pose.left && pose.turn.is_none());
    // Its animator knows only left and right (26B4D0C): from any other direction the turn goes on.
    up.face_to(id, (0., 1.), false, false);
    assert!(up.switch_mode(id, 1).unwrap());
    let pose = up.unit(id).pose();
    assert!(pose.left && pose.turn.is_some());
}

/// With all routes starting in column 8, deploying there facing up gives no horizontal bias.
#[test]
fn single_spine_tokens_turn_with_and_without_a_face_switcher() {
    use super::PlayerSide::Default as LOCAL;
    use super::ability_tests::input;
    use super::side_tests::DATA;
    use crate::stage::Run;

    let mut party = input(&[
        ("token_10004_otter_motter", 1, (3, 8), 1),
        ("token_10012_rosmon_shield", 1, (3, 8), 1),
    ]);
    let at = party.operations[0].tile;
    party.operations.clear();
    let prefabs = crate::stage::prefab::shipped::stock_prefabs();
    let mut b = start(Run::load(&DATA.0, "main_00-01", &prefabs, &party).unwrap());
    let deploy = |b: &mut BattleController, index, direction| {
        b.create_runtime_instance(index, at, direction, LOCAL, Default::default())
            .unwrap()
    };
    let otter = deploy(&mut b, 0, 1);
    b.face_to(otter, LEFT, false, false);
    b.face_to(otter, UP, true, false);
    let pose = b.unit(otter).pose();
    assert!(pose.turn.is_some() && !pose.back && !pose.left);
    b.finish_me(otter, Reason::Other);

    let shield = deploy(&mut b, 1, 1);
    // Test OnFaceChanged directly: fixed rotation filters ordinary requests at FaceTo (27B6438).
    b.face_changed(shield, LEFT, false, false);
    let pose = b.unit(shield).pose();
    assert!(pose.turn.is_none() && pose.left);
    b.finish_me(shield, Reason::Other);
    let again = deploy(&mut b, 1, 0);
    assert_eq!(again, shield);
    assert!(b.unit(again).left && b.unit(again).pose().left);
}

/// 2B7215C-94: whoever it blocked hears of the release before an operator turns to the front to die, which
/// `_disableRotateWhenDead` keeps it from.
#[test]
fn an_operator_turns_to_die_after_it_has_let_go() {
    let dies = |fixed: bool| {
        let (mut b, spot) = crowd();
        let (.., read) = UNITS[0];
        let fields = json!({ "_disableRotateWhenDead": fixed });
        let class = Log::load(|log| {
            let mut object = Field::root(log, Path::new("test"), &fields).object()?;
            let class = read(&mut object)?;
            object.close();
            Ok(class)
        });
        b.unit_mut(spot).class = class.unwrap();
        b.face_to(spot, UP, true, false);
        let told = Told::default();
        let own = told.clone();
        let hears: Listener = Arc::new(move |b, _| own.say(b.unit(spot).back.to_string()));
        let held = b.blocked_by(spot)[0];
        b.unit_mut(held)
            .events
            .listen(UnitEvent::BlockeeChanged, false, &hears);
        b.finish_me(spot, Reason::HpZero);
        (told.take(), b.unit(spot).back)
    };
    assert_eq!(dies(false), ("true".to_owned(), false));
    assert_eq!(dies(true), ("true".to_owned(), true));
}

/// 2BC7820 and 2BC78BC-D4: a switch of the mode turns the graphic to where the unit was last told to look and
/// then its body to where that did look, which differs for one that was stunned meanwhile.
#[test]
fn a_switch_of_the_mode_leaves_the_direction_of_the_body() {
    let (mut b, id) = hound();
    b.face_to(id, LEFT, true, false);
    let stun = b.put(id, None, gives("held", &[Flag::Stunned]));
    b.face_to(id, UP, true, false);
    b.end_buff(id, stun);
    let log = Told::default();
    let own = log.clone();
    does(&mut b, id, BuffEvent::DirectionChanged, move |b, _| {
        own.say(b.unit(id).direction.to_string());
    });
    b.switch_ability_mode(id, 0, true, false, false);
    assert_eq!(log.take(), "0 3");
}

/// N2, 27B0660: 67 still sees the old direction of the body and 66 the new one, and the same one tells nothing
/// though it is forced. 27B634C and 2B87E8C: one that is frozen turns only by force, one that is stunned not at
/// all. 2B87B48: a body can follow the side of its graphic alone.
#[test]
fn a_body_tells_of_its_direction_before_and_after_it_turns() {
    let turns = |sideways, given: Option<Flag>| {
        let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
        let slime = template(&run, SLIME);
        Arc::make_mut(&mut run.stage.enemies.0[slime].prefab).sideways = sideways;
        let mut b = start(run);
        advance_until(&mut b, |b| b.enemies().next().is_some());
        let id = b.enemies().next().unwrap().0;
        b.face_to(id, LEFT, true, false);
        if let Some(flag) = given {
            b.put(id, None, gives("held", &[flag]));
        }
        let log = Told::default();
        for (event, number) in [
            (BuffEvent::BeforeDirectionChange, 67),
            (BuffEvent::DirectionChanged, 66),
        ] {
            let own = log.clone();
            does(&mut b, id, event, move |b, _| {
                own.say(format!("{number}:{}", b.unit(id).direction));
            });
        }
        [
            (false, LEFT),
            (true, LEFT),
            (false, UP),
            (true, UP),
            (false, RIGHT),
        ]
        .map(|(forced, to)| {
            b.face_to(id, to, forced, false);
            log.take()
        })
    };
    assert_eq!(turns(false, None), ["", "", "67:3 66:0", "", "67:0 66:1"]);
    assert_eq!(turns(true, None), ["", "", "", "", "67:3 66:1"]);
    assert_eq!(
        turns(false, Some(Flag::Frozen)),
        ["", "", "", "67:3 66:0", ""]
    );
    assert_eq!(turns(false, Some(Flag::Stunned)), [""; 5]);
}

/// 27B6414-38, with the push of 2B80F48, which asks before the enemy is in UNBALANCE. The push turned everyone.
#[test]
fn only_force_turns_who_cannot_move_or_never_turns() {
    let mut b = start(load("main_00-01", &[(SPOT, 160, (2, 2), 1)]));
    let ready =
        |b: &BattleController| b.enemies().next().is_some() && b.operators().next().is_some();
    advance_until(&mut b, ready);
    let (enemy, spot) = (
        b.enemies().next().unwrap().0,
        b.operators().next().unwrap().0,
    );
    for id in [enemy, spot] {
        b.face_to(id, LEFT, true, false);
    }
    let held = |id, given: Option<Flag>| {
        let mut b = b.clone();
        match given {
            Some(flag) => _ = b.put(id, None, gives("held", &[flag])),
            None => b.unit_mut(id).fixed = true,
        }
        b
    };
    let mut free = b.clone();
    free.knock_back(enemy, LEFT, 450., true);
    assert!(!free.unit(enemy).left);
    for given in [None, Some(Flag::Frozen), Some(Flag::Stunned)] {
        let mut b = held(enemy, given);
        b.knock_back(enemy, LEFT, 450., true);
        let unit = b.unit(enemy);
        assert_eq!((unit.left, unit.face_to), (true, LEFT), "{given:?}");
        b.face_to(enemy, RIGHT, true, false);
        // 2B87E8C keeps the graphic of a stunned enemy even then, though not that of an operator.
        let kept = given == Some(Flag::Stunned);
        let unit = b.unit(enemy);
        assert_eq!((unit.left, unit.face_to), (kept, RIGHT), "{given:?}");
    }
    let mut b = held(spot, Some(Flag::Stunned));
    b.face_to(spot, RIGHT, false, false);
    assert!(b.unit(spot).left);
    b.face_to(spot, RIGHT, true, false);
    assert!(!b.unit(spot).left);
}
