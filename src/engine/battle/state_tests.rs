//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: the state machines of the units.
use super::BattleController;
use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, crowd, run_for};
use super::event_tests::{costs, pays};
use super::flag_tests::gives;
use super::lifecycle::Reason;
use super::lifecycle_tests::instant_kill;
use super::modifier_tests::{Log, does};
use super::push_tests::hound;
use super::side_tests::{advance_until, start};
use super::skill_tests::alone;
use super::talent_tests::passive;
use crate::engine::{
    BattleEvent, BuffEvent, EnemyState, Flag, Fp, InstanceId, Listener, UnitClass, UnitEvent,
};
use crate::entity::{Attribute, Character, Operation, StateMachine};
use crate::parts::unit::enemy::EnemyClass;
use crate::trace::{Event, Record};
use serde_json::json;
use std::sync::{Arc, Mutex};

fn state(b: &BattleController, id: InstanceId) -> i32 {
    b.unit(id).machine.current()
}

/// The states in which the unit `id` tells of `event`. Each time `then` follows, with how many there were.
fn states(
    b: &mut BattleController,
    id: InstanceId,
    event: UnitEvent,
    then: fn(&mut BattleController, InstanceId, usize),
) -> Arc<Mutex<Vec<i32>>> {
    let told = Arc::new(Mutex::new(Vec::new()));
    let own = Arc::clone(&told);
    let listener: Listener = Arc::new(move |b, _| {
        let count = own.lock().unwrap().len();
        own.lock().unwrap().push(state(b, id));
        then(b, id, count);
    });
    b.unit_mut(id).events.listen(event, false, &listener);
    told
}

/// 462C364-520 and 462CBE4: the old state is left before the new one is written, and that is entered after. A
/// request meanwhile waits, and the state that has been entered by then judges it: FROZEN keeps out MOVE
/// (2B967FC), but not a push. Without the queue both would have been judged by MOVE.
#[test]
fn a_request_within_a_change_waits_and_is_judged_in_the_new_state() {
    const MOVE: i32 = EnemyState::Move as i32;
    const FROZEN: i32 = EnemyState::Frozen as i32;
    const UNBALANCE: i32 = EnemyState::Unbalance as i32;
    let (mut b, id) = hound();
    advance_until(&mut b, |b| state(b, id) == MOVE);
    b.put(id, None, gives("own", &[Flag::Frozen]));
    // The modifiers of the states tell of their flags.
    let told = states(&mut b, id, UnitEvent::AbnormalFlagDirty, |b, id, count| {
        if count == 0 {
            b.request_state(id, MOVE);
            b.request_state(id, UNBALANCE);
            assert_eq!(state(b, id), FROZEN);
        }
    });
    b.request_state(id, FROZEN);
    assert_eq!(*told.lock().unwrap(), [FROZEN, FROZEN, UNBALANCE]);
    assert_eq!(state(&b, id), UNBALANCE);
}

/// 462C414, 462C42C, 462C6D0 and 462C190.
#[test]
fn a_machine_that_has_stopped_takes_no_request() {
    let (mut b, id) = hound();
    b.put(id, None, gives("own", &[Flag::Frozen]));
    advance_until(&mut b, |b| state(b, id) == EnemyState::Frozen as i32);
    let told = states(&mut b, id, UnitEvent::AbnormalFlagDirty, |_, _, _| {});
    b.request_state(id, EnemyState::Frozen as i32);
    assert!(told.lock().unwrap().is_empty(), "it is that state already");
    // It leaves the state and enters it again.
    b.restart_state(id);
    assert_eq!(*told.lock().unwrap(), [13, 13]);
    // FROZEN lets nothing out to -1, but Stop asks nobody.
    b.stop_state(id);
    b.request_state(id, EnemyState::Move as i32);
    assert_eq!(state(&b, id), StateMachine::STOPPED);
    assert!(!b.alive_or_reborn(id) && b.unit(id).has_hp());
}

/// 462C1DC, 2B9066C.
#[test]
fn a_machine_that_starts_again_forgets_how_long_its_states_protect() {
    for (restarts, held) in [(false, true), (true, false)] {
        let (mut b, id) = hound();
        b.request_state(id, EnemyState::Frozen as i32);
        b.protect_unbalance(id);
        let enemy = b.enemy_mut(id);
        enemy.hanging = true;
        (enemy.blink.distance, enemy.blink.place, enemy.blink.direct) = (2., (1., 1.), true);
        if restarts {
            b.restart_state(id);
        }
        assert_eq!(state(&b, id), EnemyState::Frozen as i32);
        let enemy = b.enemy(id);
        assert_eq!(
            (enemy.hanging, enemy.forced.until > Fp::from(0)),
            (held, held)
        );
        assert_eq!(
            (enemy.blink.distance, enemy.blink.direct),
            (if held { 2. } else { 0. }, true)
        );
    }
}

/// CheckSwitchOut of each state: where a unit can go while the flag of its state holds, and anywhere once that
/// has gone. None leaves DEAD or REACH_EXIT.
#[test]
fn a_state_lets_out_only_to_some_while_its_flag_holds() {
    let lets_out = |(mut b, id): (BattleController, InstanceId), last: i32, flag: Option<Flag>| {
        b.unit_mut(id).machine.enter(last);
        let free = |b: &BattleController| -> Vec<i32> {
            (1..=16)
                .filter(|&next| b.lets_out(id, last, next))
                .collect()
        };
        let Some(flag) = flag else {
            return free(&b);
        };
        let uid = b.put(id, None, gives("own", &[flag]));
        let held = free(&b);
        b.end_buff(id, uid);
        assert_eq!(free(&b).len(), 16);
        held
    };
    let (frozen, stunned) = (Some(Flag::Frozen), Some(Flag::Stunned));
    // 2B957B8, 2B967FC, 2B93848 and 2B94674.
    for (last, flag, next) in [
        (EnemyState::Stun, stunned, vec![5, 8, 9, 10, 14]),
        (EnemyState::Frozen, frozen, vec![4, 5, 8, 9, 10, 14]),
        (EnemyState::Dead, None, vec![]),
        (EnemyState::ReachExit, None, vec![]),
    ] {
        assert_eq!(lets_out(hound(), last as i32, flag), next, "{last:?}");
    }
    // 2B74DE8, 2B75E08, 2B75564 and 2B72A24.
    for (last, flag, next) in [
        (Character::STUN, stunned, vec![6, 10, 11, 13]),
        (Character::FROZEN, frozen, vec![5, 6, 10, 11, 13]),
        (Character::DOZE, Some(Flag::Doze), vec![6, 10, 11]),
        (Character::DEAD, None, vec![]),
    ] {
        assert_eq!(lets_out(crowd(), last, flag), next, "{last}");
    }
}

/// 2B70AF4 and the masks of the states, 2B74FF4 and 2B75784.
#[test]
fn an_operator_sleeps_before_it_is_stunned_and_is_stunned_before_it_is_frozen() {
    let (mut b, spot) = crowd();
    let own = [Flag::Doze, Flag::Stunned, Flag::Frozen];
    let own = own.map(|flag| b.put(spot, None, gives("own", &[flag])));
    let has = |b: &BattleController| {
        [Flag::BlockFree, Flag::Invincible, Flag::Disarmed].map(|flag| b.unit(spot).has(flag))
    };
    run_for(&mut b, 1);
    assert_eq!((state(&b, spot), has(&b)), (Character::DOZE, [true; 3]));
    assert!(b.blocked_by(spot).is_empty());
    let expected = [
        (Character::STUN, [false; 3]),
        (Character::FROZEN, [false, false, true]),
        (Character::IDLE, [false; 3]),
    ];
    for (uid, expected) in own.into_iter().zip(expected) {
        b.end_buff(spot, uid);
        run_for(&mut b, 1);
        assert_eq!((state(&b, spot), has(&b)), expected);
    }
}

/// 2B74BE8, 2B74DD0, 2B75338, 2B75528, 2B75B48, 2B75D70, 2B964DC and 2B96754: a state tells that it begins
/// before it gives its flag, and that it ends before it takes that back. That of an enemy that is stunned tells
/// nothing (2B954E4).
#[test]
fn a_state_tells_of_itself_before_its_flag_changes() {
    use UnitEvent::{DozeChanged, Frozen, Stunned};
    let told = |(mut b, id): (BattleController, InstanceId), flag| {
        let log = Arc::new(Mutex::new(Vec::new()));
        for event in [
            Stunned(true),
            Stunned(false),
            Frozen(true),
            Frozen(false),
            DozeChanged,
        ] {
            let own = Arc::clone(&log);
            let listener: Listener = Arc::new(move |b, _| {
                let disarmed = b.unit(id).has(Flag::Disarmed);
                if event == DozeChanged {
                    let play = b.unit(id).playback.as_ref().unwrap();
                    assert_eq!((&*play.face.name, play.speed), ("Idle", 0.65));
                }
                own.lock().unwrap().push((event, disarmed));
            });
            b.unit_mut(id).events.listen(event, false, &listener);
        }
        let uid = b.put(id, None, gives("own", &[flag]));
        run_for(&mut b, 1);
        b.end_buff(id, uid);
        run_for(&mut b, 1);
        let log = log.lock().unwrap();
        log.clone()
    };
    let frozen = [(Frozen(true), false), (Frozen(false), true)];
    assert_eq!(told(crowd(), Flag::Frozen), frozen);
    let doze = [(DozeChanged, false), (DozeChanged, true)];
    assert_eq!(told(crowd(), Flag::Doze), doze);
    let stunned = [(Stunned(true), false), (Stunned(false), false)];
    assert_eq!(told(crowd(), Flag::Stunned), stunned);
    let walker = || {
        let (mut b, id) = hound();
        advance_until(&mut b, |b| state(b, id) == EnemyState::Move as i32);
        (b, id)
    };
    assert_eq!(told(walker(), Flag::Frozen), frozen);
    assert_eq!(told(walker(), Flag::Stunned), []);
}

/// 2B91D10, 2B92C7C, 2B951B4, 2B9576C and 2B965E8. No enemy has a state DOZE.
#[test]
fn an_enemy_is_stunned_before_it_is_frozen_and_does_not_move_in_either() {
    let (mut b, id) = hound();
    advance_until(&mut b, |b| state(b, id) == EnemyState::Move as i32);
    let own = [Flag::Doze, Flag::Stunned, Flag::Frozen];
    let own = own.map(|flag| b.put(id, None, gives("own", &[flag])));
    run_for(&mut b, 1);
    let position = b.enemy(id).map_position();
    for (uid, next) in own
        .into_iter()
        .zip([EnemyState::Stun, EnemyState::Frozen, EnemyState::Move])
    {
        b.end_buff(id, uid);
        run_for(&mut b, 1);
        assert_eq!(b.enemy(id).state(), Some(next));
        assert_eq!(b.enemy(id).map_position(), position);
    }
    run_for(&mut b, 1);
    assert_ne!(b.enemy(id).map_position(), position);
}

/// 2B96724–54: the exit reports the flag, not whether the state is being entered.
#[test]
fn a_frozen_enemy_that_is_stunned_tells_that_it_is_still_frozen() {
    let (mut b, id) = hound();
    advance_until(&mut b, |b| state(b, id) == EnemyState::Move as i32);
    b.put(id, None, gives("own", &[Flag::Frozen]));
    run_for(&mut b, 1);
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Frozen));
    let [still, thawed] =
        [true, false].map(|on| states(&mut b, id, UnitEvent::Frozen(on), |_, _, _| {}));
    b.put(id, None, gives("other", &[Flag::Stunned]));
    run_for(&mut b, 1);
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Stun));
    assert_eq!(*still.lock().unwrap(), [EnemyState::Frozen as i32]);
    assert!(thawed.lock().unwrap().is_empty());
}

#[test]
fn thaw_restarts_the_loop_but_not_the_stopped_attack_events() {
    for key in ["Move", "Attack"] {
        let (mut b, id) = hound();
        b.play_at_speed(id, key, 0.5).unwrap();
        let speed = b.unit(id).playback.as_ref().unwrap().speed;
        b.tick_animation(id, 0.25);
        let events = super::modifier_tests::brought(&mut b, id, &[UnitEvent::Attack]);
        b.request_state(id, EnemyState::Frozen as i32);
        let mut still = b.clone();
        b.tick_animation(id, 2.);
        assert!(b.unit(id).playback.is_none());
        // Disappear does not ask for a new animation on entry.
        b.request_state(id, EnemyState::Disappear as i32);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert!(Arc::ptr_eq(&play.clip, &b.unit(id).clips.0[key]));
        assert_eq!((play.elapsed, play.speed), (0., speed));
        b.tick_animation(id, 2.);
        assert!(events.lock().unwrap().is_empty());
        if key == "Move" {
            assert!(b.unit(id).playback.as_ref().unwrap().elapsed > 0.);
        } else {
            assert!(b.play_animation(id, key, true));
            b.tick_animation(id, 1.);
            assert_eq!(events.lock().unwrap().len(), 1);
        }
        assert!(still.unit(id).playback.is_none());
        still.request_state(id, EnemyState::Disappear as i32);
        assert_eq!(still.unit(id).playback.as_ref().unwrap().speed, speed);
    }
}

#[test]
fn a_frozen_operator_stops_before_the_attack_marker_and_replays_after_the_exit_event() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.play_at_speed(id, "Attack", 0.5).unwrap();
    let events = super::modifier_tests::brought(&mut b, id, &[UnitEvent::Attack]);
    let uid = b.put(id, None, gives("own", &[Flag::Frozen]));
    b.request_state(id, Character::FROZEN);
    b.tick_animation(id, 2.);
    assert!(events.lock().unwrap().is_empty());
    let exit = states(&mut b, id, UnitEvent::Frozen(false), |b, id, _| {
        assert!(b.unit(id).playback.is_none());
    });
    b.end_buff(id, uid);
    b.stop_state(id);
    assert_eq!(*exit.lock().unwrap(), [Character::FROZEN]);
    let play = b.unit(id).playback.as_ref().unwrap();
    assert_eq!(
        (&*play.face.name, play.elapsed, play.speed),
        ("Attack", 0., 0.5)
    );
}

/// 27B12D8 and 2BB1644-64: a frozen operator attacks nobody, but holds whom it blocks.
#[test]
fn a_frozen_operator_goes_on_blocking() {
    let (mut b, spot) = crowd();
    let blocked = b.blocked_by(spot);
    b.put(spot, None, gives("own", &[Flag::Frozen]));
    run_for(&mut b, 1);
    let casts = |b: &BattleController| {
        let abilities = b.unit(spot).parts.iter().map(|a| b.ability(a));
        abilities.filter(|ability| ability.cast.active).count()
    };
    for _ in 0..90 {
        assert_eq!((state(&b, spot), casts(&b)), (Character::FROZEN, 0));
        run_for(&mut b, 1);
    }
    assert_eq!(b.blocked_by(spot), blocked);
}

/// A class whose machine starts in what is no state. It says from which it enters one, and whether the battle
/// has the unit in its tables by then.
#[derive(Debug, Default)]
struct Still(Mutex<Vec<(i32, i32, bool)>>);

impl UnitClass for Still {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn first_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        0
    }
    fn enter_state(&self, b: &mut BattleController, id: InstanceId, last: i32) {
        let known = b.tables().all().contains(&id);
        self.0.lock().unwrap().push((last, state(b, id), known));
        EnemyClass.enter_state(b, id, last);
    }
}

/// 27BFE20 and 462C1F4: a unit enters its first state as any other, before its birth is told. 0 is the default
/// one (462C3B4-BC).
#[test]
fn a_unit_enters_its_first_state_before_its_birth_is_told() {
    let class = Arc::new(Still::default());
    let mut run = load("main_00-01", &[]);
    for enemy in &mut run.enemies {
        enemy.class = Arc::clone(&class) as Arc<dyn UnitClass>;
    }
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    assert_eq!(*class.0.lock().unwrap(), [(-1, 1, false)]);
}

/// A class that looks at its maximum before the common step does.
#[derive(Debug)]
struct Eager;

impl UnitClass for Eager {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn attribute_changed(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        attribute: Attribute,
        old: Fp,
    ) {
        b.unit(id).max_hp();
        EnemyClass.attribute_changed(b, id, attribute, old);
    }
}

/// 26FCC50 and 27C3B78: the old maximum comes with the call, whatever has read the new one since. 50 of 100 are
/// 100 of 200.
#[test]
fn the_old_value_of_an_attribute_comes_with_its_change() {
    let (mut b, id) = hound();
    let unit = b.unit_mut(id);
    unit.class = Arc::new(Eager);
    unit.attributes.raw.set(Attribute::MaxHp, Fp::from(100));
    unit.attributes.mark(Attribute::MaxHp);
    b.unit(id).max_hp();
    b.unit_mut(id).hp = Fp::from(50);
    b.add_buff(
        id,
        None,
        buff("more", &[(Attribute::MaxHp, Operation::Addition, 100.)]),
    )
    .unwrap();
    assert_eq!(b.unit(id).hp, Fp::from(100));
}

/// 27BFF98 and 2B6A19C: a unit is located before anybody hears of it, an operator at the end of its birth and
/// an enemy after 35 (2B87538). An operator that leaves the state before that is located too (2B71248), and
/// nobody hears of it. The exit has an event of its own for any state but the end (2B7124C-5C), so also as a
/// skill starts, which had none.
#[test]
fn a_unit_is_located_before_it_is_heard_of() {
    let born = || {
        let mut b = alone(SPOT, &[], |_| {});
        advance_until(&mut b, |b| b.operators().next().is_some());
        let (id, _) = b.operators().next().unwrap();
        assert_eq!(state(&b, id), Character::BORN);
        b.put(id, None, pays("own", &[(BuffEvent::OwnerBornExit, 5)]));
        (b, id)
    };
    let (mut b, id) = born();
    let told = states(&mut b, id, UnitEvent::Locate, |b, id, _| {
        assert!(b.unit(id).located);
    });
    does(&mut b, id, BuffEvent::OwnerLocate, move |b, _| {
        assert!(b.unit(id).located);
        b.common_locate(id);
    });
    assert_eq!(
        costs(&mut b, |b| advance_until(b, |b| b.unit(id).located)),
        [5]
    );
    assert_eq!(*told.lock().unwrap(), [Character::BORN]);
    assert_eq!(state(&b, id), Character::IDLE);
    for (next, expected) in [(Character::SKILL, &[5][..]), (Character::DEAD, &[])] {
        let (mut b, id) = born();
        assert_eq!(costs(&mut b, |b| b.request_state(id, next)), expected);
        assert!(b.unit(id).located);
    }

    let mut b = start(load("main_00-01", &[]));
    let log = Log::default();
    let own = log.clone();
    let hears: Listener = Arc::new(move |b, (id, _)| {
        let id = id.unwrap();
        own.say(format!("35 {}", b.unit(id).located));
        let own = own.clone();
        let located: Listener = Arc::new(move |b, _| own.say(b.unit(id).located.to_string()));
        b.unit_mut(id)
            .events
            .listen(UnitEvent::Locate, false, &located);
    });
    b.events.listen(BattleEvent::UnitPostBorn, false, &hears);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    assert_eq!(log.take(), "35 false true");
}

/// 462C4EC-50C and 462CAA0: what the exit of the last state asks for is dropped with the machine. Withdrawn
/// out of FROZEN, the operator hears of the end of DISARMED (30) and starts its machine again.
#[test]
fn a_machine_that_stops_forgets_what_its_last_state_asks_for() {
    let (mut b, spot) = crowd();
    b.put(spot, None, gives("own", &[Flag::Frozen]));
    advance_until(&mut b, |b| state(b, spot) == Character::FROZEN);
    let log = Log::default();
    does(&mut b, spot, BuffEvent::AbnormalFlagDirty, move |b, _| {
        b.restart_state(spot);
    });
    let own = log.clone();
    does(&mut b, spot, BuffEvent::OwnerFinish, move |b, _| {
        own.say(state(b, spot).to_string());
    });
    b.finish_me(spot, Reason::Withdraw);
    assert_eq!(log.take(), "-1");
}

/// 2787C04 and 278F09C: an operator that dies while it is built never has its card in use, so that is ready at
/// once. It has been paid for.
#[test]
fn an_operator_that_dies_at_its_birth_leaves_its_card_ready() {
    let mut run = load("main_00-01", &[(SPOT, 60, (2, 6), 1)]);
    let kill = instant_kill().but("_targetType", json!("BUFF_OWNER"));
    let combat = &mut run.squad[0].combat;
    combat.commons = vec![combat.passive(passive("kills", BuffEvent::OwnerPostBorn, vec![kill]))];
    run.initial = run.cap;
    let cost = run.squad[0].panel.int(Attribute::Cost);
    let mut b = start(run);
    let paid = costs(&mut b, |b| advance_until(b, |b| b.fixed_frame_cnt() == 120));
    assert_eq!(paid, [-cost]);
    let rows = b.trace().unwrap().iter();
    let dead =
        |row: &&Record| matches!(&row.event, Event::Log { log_type: 3, extra, .. } if extra == "2");
    assert_eq!(rows.clone().filter(dead).count(), 1);
    assert!(
        !rows
            .skip(1)
            .any(|row| matches!(row.event, Event::Card { .. }))
    );
    assert_eq!(b.operators().count(), 0);
}
