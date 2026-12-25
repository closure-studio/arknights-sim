//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: the state machines of the units.
use super::BattleController;
use super::ability_tests::SPOT;
use super::buff_tests::{crowd, run_for};
use super::event_tests::{costs, pays};
use super::flag_tests::gives;
use super::push_tests::hound;
use super::side_tests::advance_until;
use super::skill_tests::alone;
use crate::engine::{BuffEvent, EnemyState, Flag, InstanceId, Listener, UnitEvent};
use crate::entity::{Character, StateMachine};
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
    assert!(b.character(spot).blocked.is_empty());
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

/// 27B12D8 and 2BB1644-64: a frozen operator attacks nobody, but holds whom it blocks.
#[test]
fn a_frozen_operator_goes_on_blocking() {
    let (mut b, spot) = crowd();
    let blocked = b.character(spot).blocked.clone();
    b.put(spot, None, gives("own", &[Flag::Frozen]));
    run_for(&mut b, 1);
    let casts = |b: &BattleController| {
        let abilities = b.unit(spot).abilities.iter();
        abilities.filter(|ability| ability.cast.is_some()).count()
    };
    for _ in 0..90 {
        assert_eq!((state(&b, spot), casts(&b)), (Character::FROZEN, 0));
        run_for(&mut b, 1);
    }
    assert_eq!(b.character(spot).blocked, blocked);
}

/// 2B71148 comes before the exit of BORN, 2B71248: whatever hears that an operator is there finds it not yet
/// located. The exit has an event of its own for any state but the end (2B7124C-5C), so also as a skill
/// starts, which had none.
#[test]
fn an_operator_is_located_as_it_leaves_its_birth() {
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
        assert!(!b.character(id).located);
    });
    assert_eq!(
        costs(&mut b, |b| advance_until(b, |b| b.character(id).located)),
        [5]
    );
    assert_eq!(*told.lock().unwrap(), [Character::BORN]);
    assert_eq!(state(&b, id), Character::IDLE);
    for (next, expected) in [(Character::SKILL, &[5][..]), (Character::DEAD, &[])] {
        let (mut b, id) = born();
        assert_eq!(costs(&mut b, |b| b.request_state(id, next)), expected);
        assert!(b.character(id).located);
    }
}
