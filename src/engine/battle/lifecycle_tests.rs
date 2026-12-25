//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: how a unit leaves.
use super::BattleController;
use super::buff_tests::{crowd, strike};
use super::event_tests::{costs, pays};
use super::flag_tests::gives;
use super::lifecycle::Reason;
use super::modifier_tests::{Log, does, doing};
use super::push_tests::hound;
use super::side_tests::advance_until;
use super::talent_tests::neighbours;
use crate::engine::context::AttackInfo;
use crate::engine::{BuffEvent, EnemyState, Flag, Fp, InstanceId, ObjectPtr};
use crate::entity::{Character, DamageType, Trigger};
use crate::stage::{SpConfig, SpSource};
use crate::trace::Event;

/// Has `id` leave while `killer` is on top of the sources.
pub(super) fn finish(
    b: &mut BattleController,
    id: InstanceId,
    reason: Reason,
    killer: Option<InstanceId>,
) {
    let source = killer.map(|killer| ObjectPtr::new(b, killer));
    b.within(|top| top.source = source, |b| b.finish_me(id, reason));
}

const ENDS: [(BuffEvent, i32); 5] = [
    (BuffEvent::OwnerFinish, 4),
    (BuffEvent::OwnerKilled, 3),
    (BuffEvent::OwnerKilledByMainTarget, 29),
    (BuffEvent::OwnerReachExit, 34),
    (BuffEvent::OwnerDying, 50),
];

/// 275D5B0, 27C043C, 27C48B4, 26E6CF4 and 2D8E014, for each number of FinishReason (cs 490796). Without a
/// killer nobody hears 9 and 29.
#[test]
fn each_reason_has_its_events_its_delay_and_its_card() {
    use Reason::*;
    const BY: &[i32] = &[9, 3, 29, 4];
    let (mut base, croissant, rangers) = neighbours();
    base.put(croissant, None, pays("ends", &ENDS));
    base.put(
        rangers,
        None,
        pays("kills", &[(BuffEvent::TargetKilled, 9)]),
    );
    let gone = |reason, killer| {
        let mut b = base.clone();
        let from = b.trace().unwrap().len();
        let told = costs(&mut b, |b| finish(b, croissant, reason, killer));
        let rows = &b.trace().unwrap()[from..];
        let card = rows.iter().any(|r| matches!(r.event, Event::Card { .. }));
        (told, b.any_unit(croissant).is_some(), card)
    };
    for (reason, told, stays, card) in [
        (ReachExit, &[34, 4][..], true, true),
        (HpZero, &[50, 9, 3, 29, 4], true, true),
        (Falldown, BY, true, true),
        (Withdraw, &[4], false, true),
        (DeadlikeWithdraw, BY, true, true),
        (SilentWithdraw, &[4], false, true),
        (Other, &[4], false, true),
        (HpZeroWithNoSource, &[50, 9, 3, 4], true, true),
        (Replaced, &[4], false, true),
        (RespawnSelf, &[4], false, false),
        (MoveLikeRespawnSelf, &[4], false, false),
        (MoveLikeRespawnExternal, &[4], false, true),
    ] {
        let expected = (told.to_vec(), stays, card);
        assert_eq!(gone(reason, Some(rangers)), expected, "{reason:?}");
    }
    assert_eq!(gone(HpZero, None).0, [50, 3, 4]);
}

/// 27C0220: the killer is whoever is on top of the sources, not the source of the damage.
#[test]
fn the_top_of_the_sources_has_killed_it() {
    let (mut b, croissant, rangers) = neighbours();
    let other = b.enemies().next().unwrap().0;
    b.put(rangers, None, pays("a", &[(BuffEvent::TargetKilled, 1)]));
    b.put(other, None, pays("b", &[(BuffEvent::TargetKilled, 2)]));
    let info = AttackInfo::new(Fp::from(1_000_000), DamageType::Physical, Fp::from(1));
    let top = ObjectPtr::new(&b, other);
    let told = costs(&mut b, |b| {
        b.within(
            |layer| layer.source = Some(top),
            |b| strike(b, Some(rangers), croissant, &info),
        );
    });
    assert_eq!(told, [2]);
}

/// 27BE400: the first reason holds and one end is all there is, but what an operator does before that line it
/// does again (2B64B94).
#[test]
fn only_the_first_reason_counts() {
    let (mut b, croissant, _) = neighbours();
    b.put(croissant, None, pays("ends", &ENDS));
    does(&mut b, croissant, BuffEvent::OwnerFinish, move |b, _| {
        b.finish_me(croissant, Reason::HpZero);
        b.finish_me(croissant, Reason::Withdraw);
    });
    let told = costs(&mut b, |b| b.finish_me(croissant, Reason::Falldown));
    assert_eq!(told, [3, 4, 50]);
    let unit = b.any_unit(croissant).unwrap();
    assert_eq!(unit.finish_reason, Some(Reason::Falldown));

    let (mut b, id) = hound();
    let life = b.game().unwrap().life_point();
    does(&mut b, id, BuffEvent::OwnerFinish, move |b, _| {
        b.reach_exit(id)
    });
    b.finish_me(id, Reason::HpZero);
    let game = b.game().unwrap();
    assert_eq!(
        (game.life_point(), game.counts().finished_enemies_cnt),
        (life, 1)
    );
}

/// 2B93BA8 and 2B8CE8C: an enemy at the exit is released as it enters that state, before its buffs hear of
/// the end. FROZEN does not let it in there (2B967FC), and then only its departure releases it.
#[test]
fn an_enemy_at_the_exit_is_released_before_its_buffs_leave() {
    for (frozen, held) in [(false, "false"), (true, "true")] {
        let (mut b, spot) = crowd();
        let id = b.character(spot).blocked[0];
        if frozen {
            b.put(id, None, gives("own", &[Flag::Frozen]));
            b.request_state(id, EnemyState::Frozen as i32);
        }
        let log = Log::default();
        let own = log.clone();
        does(&mut b, id, BuffEvent::OwnerFinish, move |b, _| {
            own.say(b.character(spot).blocked.contains(&id).to_string());
        });
        let life = b.game().unwrap().life_point();
        b.reach_exit(id);
        assert_eq!(log.take(), held);
        assert!(!b.character(spot).blocked.contains(&id));
        assert_eq!(b.game().unwrap().life_point(), life - 1);
    }
}

/// 2B930EC-104 and 273C178. The seconds are those of the unit: what is within the tolerance of zero is no
/// delay, and half a second is 15 updates.
#[test]
fn a_unit_stays_an_object_for_its_own_delay() {
    let stays = |delay: f32| {
        let (mut b, id) = hound();
        advance_until(&mut b, |b| b.enemy(id).state() == Some(EnemyState::Move));
        b.enemy_mut(id).die = Some(delay);
        let uid = b.instance_uid(id);
        b.finish_me(id, Reason::HpZero);
        let from = b.fixed_frame_cnt();
        let there = |b: &BattleController| b.any_unit(id).is_some() && b.instance_uid(id) == uid;
        advance_until(&mut b, |b| !there(b));
        b.fixed_frame_cnt() - from
    };
    assert_eq!([0., 0.000_005, 0.5, 1.].map(stays), [0, 0, 15, 30]);
}

/// 273B954, 27AEE6C, 27AEF74, 27AF010 and 27B03E8, with the edge of Q02: an HP of 42950 raw is not above
/// zero, but nothing has brought the unit to its end either.
#[test]
fn the_questions_whether_a_unit_lives_differ() {
    let asked = |b: &BattleController, id| {
        [
            b.any_unit(id).is_some(),
            b.alive(id),
            b.alive_or_dying(id),
            b.alive_or_reborn(id),
            b.unfinished(id),
        ]
        .map(u8::from)
    };
    let written = |raw| {
        let (mut b, id, _) = neighbours();
        b.set_hp(id, Fp::from_raw(raw), |_, _| {});
        (asked(&b, id), b, id)
    };
    assert_eq!(written(42_951).0, [1, 1, 1, 1, 1]);
    assert_eq!(written(42_950).0, [1, 0, 0, 1, 1]);
    let (stopped, mut b, id) = written(42_949);
    assert_eq!(stopped, [1, 0, 0, 0, 0]);
    b.recycle_unit(id);
    assert_eq!(asked(&b, id), [0, 0, 0, 0, 0]);
}

/// 27C35FC-3644: a unit without HP that has not left, as one that is dying, still updates its state and its
/// buffs. It is asked after them whether it is alive, so what gives it HP there lets it recover at once.
#[test]
fn an_operator_without_hp_goes_on_with_its_state_and_its_buffs() {
    let updated = |hp: i32| {
        let (mut b, id, _) = neighbours();
        b.put(id, None, gives("own", &[Flag::Stunned]));
        let log = Log::default();
        let own = log.clone();
        let mut buff = doing(BuffEvent::BuffTrigger, move |b, _| {
            own.say(format!("state {}", b.character(id).state()));
            b.unit_mut(id).hp = Fp::from(hp);
        });
        buff.edit().trigger = Some(Trigger {
            count: 1,
            interval: Fp::from(1),
            waits: false,
            first: Fp::from(0),
        });
        b.put(id, None, buff);
        let zero = Fp::from(0);
        b.unit_mut(id).hp = zero;
        b.unit_mut(id).start_sp(&SpConfig {
            cost: 9,
            initial: 0,
            source: SpSource::Time,
            increment: Fp::from(1),
            recovers_during_effect: false,
        });
        b.tick_unit(id, Fp::from(1));
        (log.take(), b.unit(id).sp.value() > zero)
    };
    let stunned = format!("state {}", Character::STUN);
    assert_eq!(updated(0), (stunned.clone(), false));
    assert_eq!(updated(1), (stunned, true));
}
