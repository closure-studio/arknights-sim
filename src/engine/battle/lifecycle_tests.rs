//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: how a unit leaves.
use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, crowd, keys, strike};
use super::event_tests::{costs, pays};
use super::flag_tests::{gives, masked};
use super::lifecycle::Reason;
use super::modifier_tests::{Log, does, doing};
use super::node_tests::{learn, with};
use super::push_tests::hound;
use super::side_tests::{advance_until, start};
use super::talent_tests::neighbours;
use super::{BattleController, GameResult};
use crate::engine::context::AttackInfo;
use crate::engine::{
    BuffEvent, EnemyState, Flag, Fp, InstanceId, Listener, ObjectPtr, Operation, PeriodicTimer,
    UnitEvent,
};
use crate::entity::Attribute::{MaxHp, RespawnTime};
use crate::entity::{AbilityId, BattleSide, Character, DamageType, Masks, Trigger};
use crate::stage::squad::Request;
use crate::stage::{ActiveTalent, SpConfig, SpSource};
use crate::trace::Event;
use std::sync::Arc;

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
        (told, b.instance_uid(croissant) != 0, card)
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
        advance_until(&mut b, |b| b.instance_uid(id) != uid);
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
            b.instance_uid(id) != 0,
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

/// 2BCFA7C: whoever hears of its own birth is not yet among the units of the battle, but its common abilities
/// find it there.
#[test]
fn a_unit_is_registered_between_its_birth_and_its_common_abilities() {
    let log = Log::default();
    let tells = |event| {
        let own = log.clone();
        doing(event, move |b, _| {
            own.say(format!(
                "{} of {}",
                b.tables().all().len(),
                b.units().count()
            ));
        })
    };
    let mut run = load("main_00-01", &[(SPOT, 60, (2, 6), 1)]);
    let operator = run.squad.iter_mut().next().unwrap();
    operator.talents = vec![ActiveTalent {
        mode: None,
        dummy: true,
        passives: vec![tells(BuffEvent::OwnerBorn)],
        aura: None,
    }];
    operator.commons = vec![tells(BuffEvent::BuffStart)];
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().next().is_some());
    assert_eq!(log.take(), "0 of 1 1 of 1");
}

/// 2BD442C and 2BD467C: a unit stays in its tables until it is recycled, and then the last entry of each takes
/// its place. _DoFinishGame 26D3684 walks that of all from its first entry on.
#[test]
fn the_last_unit_takes_the_place_of_one_that_is_recycled() {
    let (mut b, spot) = crowd();
    let enemies: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    let [first, between @ .., last] = &enemies[..] else {
        panic!("two enemies at least")
    };
    let log = Log::default();
    for &id in &enemies {
        let own = log.clone();
        does(&mut b, id, BuffEvent::GameOver, move |b, _| {
            own.say(b.instance_uid(id).to_string());
        });
    }
    let mut dead = b.clone();
    dead.finish_me(spot, Reason::Falldown);
    assert_eq!(dead.tables().all()[..2], [*first, spot]);

    b.finish_me(spot, Reason::Withdraw);
    let all = [&[*first, *last], between].concat();
    assert!(!between.is_empty());
    assert_eq!(b.tables().all(), all);
    assert_eq!(b.tables().of_type(true), enemies);
    assert!(b.tables().of_side(BattleSide::Ally).is_empty());
    let expected = all.iter().map(|&id| b.instance_uid(id).to_string());
    let expected = expected.collect::<Vec<_>>().join(" ");
    b.finish_game(GameResult::Lose);
    assert_eq!(log.take(), expected);
}

/// 27BD0E8: Entity.Init writes the HP only after the talents, so they find what the object has kept, and no
/// change of the maximum rescales it (27BD378). The first object is that of loading, which has had the talents
/// for a dummy alone (2B694A0-C4), the next one that which was withdrawn.
#[test]
fn the_talents_of_an_operator_find_the_hp_of_its_last_object() {
    let log = Log::default();
    let own = log.clone();
    let tells = doing(BuffEvent::BuffEnable, move |b, snapshot| {
        let unit = b.unit(snapshot.buff.unwrap().target);
        own.say(format!("{} {}", unit.hp.as_int(), unit.inited));
    });
    let talent = |dummy, passive| ActiveTalent {
        mode: None,
        dummy,
        passives: vec![passive],
        aura: None,
    };
    let more = |key, by| with(buff(key, &[(MaxHp, Operation::Addition, by)]), &[]);
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap;
    let operator = &mut run.squad[0];
    operator.panel.set(RespawnTime, Fp::from(1));
    operator.talents = vec![
        talent(true, more("both", 100.)),
        talent(false, more("field", 10.)),
        talent(false, tells),
    ];
    let max = operator.panel.get(MaxHp).as_int();
    let again = Request {
        stamp: 4.,
        ..run.operations[0]
    };
    run.operations.push(again);
    let mut b = start(run);
    let there = |b: &BattleController| b.operators().next().map(|(id, _)| id);
    advance_until(&mut b, |b| there(b).is_some());
    assert_eq!(log.take(), format!("{} false", max + 100));
    let first = there(&b).unwrap();
    assert_eq!(b.unit(first).hp, Fp::from(max + 110));

    b.unit_mut(first).hp = Fp::from(7);
    b.finish_me(first, Reason::Withdraw);
    advance_until(&mut b, |b| there(b).is_some());
    assert_eq!(log.take(), "7 false");
    let next = there(&b).unwrap();
    assert_eq!(b.unit(next).hp, Fp::from(max + 110));
    assert!(b.unfinished(next) && b.alive(next));
}

/// 274D720 asks nothing of the unit, so the buff of a talent also takes off those of the talents before it, and
/// both have no start until the operator updates (274D6FC).
#[test]
fn the_buff_of_a_talent_takes_off_what_it_is_against() {
    let mut run = load("main_00-01", &[(SPOT, 60, (2, 6), 1)]);
    let against = masked(
        "against",
        Masks {
            antis: Flag::Silenced.bit(),
            ..Masks::default()
        },
    );
    run.squad[0].talents = vec![ActiveTalent {
        mode: None,
        dummy: true,
        passives: vec![gives("own", &[Flag::Silenced]), against],
        aura: None,
    }];
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().next().is_some());
    let (id, _) = b.operators().next().unwrap();
    assert!(!b.unit(id).has(Flag::Silenced));
    b.on_tick(|_, _| {});
    assert_eq!(keys(&b, id), ["against"]);
}

/// 49FD008 and 49FC54C: the pool of a template gives back the object that came last, with the HP that it left
/// with. Loading has put one there that has never had any.
#[test]
fn the_pool_keeps_the_hp_of_an_enemy() {
    let (mut b, id) = hound();
    let template = b.enemy(id).template();
    let pooled = |b: &BattleController| b.game().unwrap().pooled[template].clone();
    assert!(pooled(&b).is_empty());
    let left = b.unit(id).hp;
    b.reach_exit(id);
    advance_until(&mut b, |b| !pooled(b).is_empty());
    assert_eq!((pooled(&b), b.instance_uid(id)), (vec![left], 0));
}

/// 27C3738: what an ability brings can end its owner at once, and then the later ones do not count down.
#[test]
fn an_ability_that_ends_its_owner_is_the_last_to_count_down() {
    let counted = |ends: bool| {
        let (mut b, id, _) = neighbours();
        let unit = b.unit_mut(id);
        let first = unit.attached().next().unwrap();
        // One more after it.
        let second = AbilityId(unit.abilities.len());
        unit.abilities.push(unit.abilities[first.0].clone());
        unit.commons = vec![first, second];
        let leave: Listener = Arc::new(move |b, _| {
            if ends {
                b.finish_me(id, Reason::Withdraw);
            }
        });
        unit.events.listen(UnitEvent::BuffStart, false, &leave);
        let ability = &mut unit.abilities[first.0];
        (ability.pending, ability.after) = (true, [gives("own", &[Flag::Silenced])].into());
        for ability in [first, second] {
            let cooldown = &mut unit.abilities[ability.0].cooldown;
            *cooldown = PeriodicTimer::new(Fp::from(1));
            cooldown.restart();
        }
        learn(Arc::make_mut(&mut b.running_game().run));
        b.tick_unit(id, Fp::from(1));
        [first, second].map(|a| b.unit(id).abilities[a.0].cooldown.ready())
    };
    assert_eq!([false, true].map(counted), [[true, true], [true, false]]);
}
