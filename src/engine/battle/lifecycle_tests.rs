//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: how a unit leaves.
use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, crowd, keys, run_for, strike};
use super::event_tests::{costs, pays};
use super::flag_tests::{gives, masked};
use super::lifecycle::Reason;
use super::modifier::HpSwitches;
use super::modifier_tests::{Log, brought, does, doing};
use super::node_tests::{Act, act, learn, run, run_as, with};
use super::push_tests::hound;
use super::sequence_tests::plain;
use super::side_tests::{advance_until, start};
use super::talent_tests::neighbours;
use super::{BattleController, GameResult};
use crate::engine::action::ALL;
use crate::engine::context::{AttackInfo, Snapshot};
use crate::engine::modifier::{CancelReason, Modifier};
use crate::engine::{
    Arg, BattleEvent, BuffEvent, EnemyState, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, Listener,
    ObjectPtr, Operation, PeriodicTimer, UnitClass, UnitEvent,
};
use crate::entity::Attribute::{MaxHp, RespawnTime};
use crate::entity::Recovery;
use crate::entity::{BattleSide, Character, DamageType, Element, Masks, Trigger};
use crate::parts::unit::enemy::EnemyClass;
use crate::stage::squad::OpLog;
use crate::trace::Event;
use serde_json::json;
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
    // 2B64B34 counts both death requests before the first-reason gate, but not withdrawal.
    assert_eq!(b.shared(croissant).death_count, 2);
    assert_eq!(unit.finish_reason, Some(Reason::Falldown));

    let (mut b, id) = hound();
    let life = b.game().unwrap().life_point();
    does(&mut b, id, BuffEvent::OwnerFinish, move |b, _| {
        b.reach_exit(id, true)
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
        let id = b.blocked_by(spot)[0];
        if frozen {
            b.put(id, None, gives("own", &[Flag::Frozen]));
            b.request_state(id, EnemyState::Frozen as i32);
        }
        let log = Log::default();
        let own = log.clone();
        does(&mut b, id, BuffEvent::OwnerFinish, move |b, _| {
            own.say(b.blocked_by(spot).contains(&id).to_string());
        });
        let life = b.game().unwrap().life_point();
        b.reach_exit(id, true);
        assert_eq!(log.take(), held);
        assert!(!b.blocked_by(spot).contains(&id));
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
        Arc::make_mut(&mut b.enemy_mut(id).prefab).specific_dead = false;
        b.unit_mut(id).recycle_delay = delay;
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
        b.set_hp(id, Fp::from_raw(raw), HpSwitches::default());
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
        b.unit_mut(id).start_sp(&Recovery {
            cost: 9,
            initial: 0,
            charges: 1,
            kinds: 1,
            increments: [Fp::from(1); 4],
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
    operator.talents =
        vec![
            operator
                .combat
                .passive_talent(None, true, vec![tells(BuffEvent::OwnerBorn)]),
        ];
    operator.combat.commons = vec![operator.combat.passive(tells(BuffEvent::BuffStart))];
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
    b.finish_game(GameResult::Lose, false, None);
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
    let more = |key, by| with(buff(key, &[(MaxHp, Operation::Addition, by)]), &[]);
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap;
    let operator = &mut run.squad[0];
    operator.panel.set(RespawnTime, Fp::from(1));
    let mut talent = |dummy, passive| operator.combat.passive_talent(None, dummy, vec![passive]);
    operator.talents = vec![
        talent(true, more("both", 100.)),
        talent(false, more("field", 10.)),
        talent(false, tells),
    ];
    let max = operator.panel.get(MaxHp).as_int();
    let again = OpLog {
        stamp: 4.,
        ..run.operations[0].clone()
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

/// 275A1D4 and 2741E60: the recycle of a unit ends none of its buffs. Each goes with the one from which it is
/// derived, and its row names the unit that it came to (120-r2b.6.main_09-11, lines 75519-75525).
#[test]
fn a_buff_outlasts_its_unit_until_its_parent_ends() {
    let (mut b, spot) = crowd();
    let [gone, going, stays] = b.blocked_by(spot)[..] else {
        unreachable!("it blocks three")
    };
    let units = [spot, gone, going, stays].map(|id| b.instance_uid(id));
    let [parent, other] = ["parent", "other"].map(|key| b.bring(spot, None, plain(key)).unwrap());
    let give = |b: &mut BattleController, target, parent| {
        let new = b.bring(target, None, plain("derived")).unwrap();
        b.derive(new, parent, true);
        new
    };
    // Those that it has by now end with it, unlike what comes until its recycle.
    b.finish_me(gone, Reason::HpZero);
    let first = give(&mut b, gone, parent);
    let nested = give(&mut b, gone, first);
    advance_until(&mut b, |b| b.instance_uid(gone) == 0);
    b.finish_me(going, Reason::HpZero);
    let second = give(&mut b, going, parent);
    b.derive(second, other, true);
    let ended = give(&mut b, going, other);
    assert!(b.remove_buff(ended));
    b.recycle_unit(going);
    let last = give(&mut b, stays, parent);
    let ends = |b: &mut BattleController, own| {
        let from = b.trace().unwrap().len();
        assert!(b.remove_buff(own));
        let rows = b.trace().unwrap()[from..].iter();
        let off = rows.filter_map(|r| match r.event {
            Event::BuffOff { uid, buff } => Some((uid, buff)),
            _ => None,
        });
        off.collect::<Vec<_>>()
    };
    let [own, gone, going, stays] = units;
    let expected = [
        (own, parent),
        (gone, first),
        (gone, nested),
        (going, second),
        (stays, last),
    ];
    let expected = expected.map(|(unit, buff)| (unit, buff.uid));
    assert_eq!(ends(&mut b, parent), expected);
    // Neither the second one nor the one that had ended at the recycle ends again.
    run_for(&mut b, 1);
    assert_eq!(ends(&mut b, other), [(own, other.uid)]);
}

fn recycled_operator() -> (BattleController, InstanceId) {
    let mut b = super::skill_tests::alone(SPOT, &[(60, 1), (130, 0)], |run| {
        let op = &mut run.squad[0];
        op.panel.set(RespawnTime, Fp::from(1));
        let data = with(buff("kept-talent", &[]), &[]);
        op.talents = vec![op.combat.passive_talent(None, false, vec![data])];
    });
    super::skill_tests::run_to(&mut b, 40);
    let id = super::skill_tests::only(&b);
    (b, id)
}

#[test]
fn recycled_skill_reuses_the_ability_but_not_its_cast_or_working_board() {
    let (mut b, id) = recycled_operator();
    let allocation = crate::engine::ObjectPtr::new(&b, id);
    let first = b.main_skill(id);
    let board = b.ability(&first).board.clone();
    b.write(
        Some(&board),
        "old",
        crate::engine::BlackboardValue::Number(12.),
    );
    super::skill_tests::fill(&mut b, id);
    assert!(b.use_skill(id));
    b.skill_mut(id).state.pending_appear = true;
    super::skill_tests::run_to(&mut b, 150);
    let next = super::skill_tests::only(&b);
    // ObjectPtr.Lock 7F99558: this is the same pool slot but not the old allocation.
    assert_eq!(id, next);
    assert_eq!(allocation.lock(&b), None);
    assert_ne!(allocation, crate::engine::ObjectPtr::new(&b, next));
    assert_eq!(first, b.main_skill(next));
    assert_eq!(b.ability_owner(&first), next);
    assert!(!b.ability(&first).cast.active && !b.skill(next).state.pending_appear);
    assert_eq!(b.skill(next).state.count, 0);
    assert_eq!(b.skill_count(next), 1);
    assert_eq!(b.board(Some(&b.ability(&first).board)).number("old"), None);
}

#[test]
fn recycled_talent_rebinds_its_owner_and_grants_a_fresh_buff() {
    let (mut b, id) = recycled_operator();
    let allocation = crate::engine::ObjectPtr::new(&b, id);
    let first = b.talent_ability(id, 0).unwrap();
    let old = super::talent_tests::keyed(&b, id, "kept-talent");
    assert_eq!(old.len(), 1);
    let t = &mut b.unit_mut(id).talents[0];
    t.uses = 3;
    t.inherited = Some(Fp::from(1));
    t.probability = 0.;
    super::skill_tests::run_to(&mut b, 150);
    let next = super::skill_tests::only(&b);
    assert_eq!(id, next);
    assert_eq!(allocation.lock(&b), None);
    assert_ne!(allocation, crate::engine::ObjectPtr::new(&b, next));
    assert_eq!(b.talent_ability(next, 0).unwrap(), first);
    assert_eq!(b.ability_owner(&first), next);
    let t = &b.unit(next).talents[0];
    assert_eq!((t.uses, t.inherited, t.probability), (0, None, 1.));
    let new = super::talent_tests::keyed(&b, next, "kept-talent");
    assert_eq!(new.len(), 1);
    assert_ne!(new, old);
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
    run.squad[0].talents = vec![run.squad[0].combat.passive_talent(
        None,
        true,
        vec![gives("own", &[Flag::Silenced]), against],
    )];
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
    let key = b.enemy(id).prefab_key().to_owned();
    let pooled = |b: &BattleController| b.game().unwrap().pooled[&*key].clone();
    assert!(pooled(&b).is_empty());
    let left = b.unit(id).hp;
    b.reach_exit(id, true);
    advance_until(&mut b, |b| !pooled(b).is_empty());
    let hp = pooled(&b).iter().map(|kept| kept.hp).collect::<Vec<_>>();
    assert_eq!((hp, b.instance_uid(id)), (vec![left], 0));
}

/// Neither 27BF880 nor 27BCA6C writes m_direction, so an enemy that comes from the pool looks where the last
/// one did until 2B87558 turns it, and nobody hears of a turn to where it looks already (27B06E0).
#[test]
fn an_enemy_from_the_pool_looks_where_the_last_one_did() {
    let mut b = start(load("main_00-01", &[]));
    let log = Log::default();
    let own = log.clone();
    let hears: Listener = Arc::new(move |b, (id, _)| {
        let id = id.unwrap();
        own.say(format!("35:{}", b.unit(id).direction));
        let own = own.clone();
        does(b, id, BuffEvent::DirectionChanged, move |b, _| {
            own.say(format!("66:{}", b.unit(id).direction));
        });
    });
    b.events.listen(BattleEvent::UnitPostBorn, false, &hears);
    let next = |b: &mut BattleController| {
        advance_until(b, |b| b.enemies().next().is_some());
        let (id, enemy) = b.enemies().next().unwrap();
        (id, enemy.prefab_key().to_owned())
    };
    let (first, template) = next(&mut b);
    assert_eq!(log.take(), "35:0 66:3");
    b.finish_me(first, Reason::Other);
    assert_eq!(next(&mut b).1, template);
    assert_eq!(log.take(), "35:3");
}

#[test]
fn a_changed_hook_is_shared_by_mode_and_kept_by_the_pooled_object() {
    use crate::entity::{AnimationChange, AnimationHook};
    let mut run = load("main_00-01", &[]);
    for enemy in &mut run.enemies {
        enemy.combat.modes[0].animations = vec![AnimationHook {
            path: 19,
            pairs: vec![
                ["Walk".into(), "Move".into()],
                ["Still".into(), "Idle".into()],
            ],
            ..Default::default()
        }]
        .into();
    }
    let mut b = start(run);
    let next = |b: &mut BattleController| {
        advance_until(b, |b| b.enemies().next().is_some());
        b.enemies().next().unwrap().0
    };
    let id = next(&mut b);
    let first = b.unit(id).object;
    let initial = b.clone();
    assert!(b.has_clip(id, "Walk"));
    let shared = b.unit(id).modes[0].clone();
    b.unit_mut(id).modes.push(shared);
    let mut change = AnimationChange {
        mode: Some(1),
        pairs: vec![["Walk".into(), "Idle".into()]],
        overwrite: false,
    };
    assert!(b.change_animation_pairs(id, &change));
    assert_eq!(b.clip_time(id, "Walk"), b.clip_time(id, "Idle"));
    assert!(b.has_clip(id, "Still"));
    change.mode = None;
    change.overwrite = true;
    change.pairs.push(["Walk".into(), "Move".into()]);
    assert!(b.change_animation_pairs(id, &change));
    assert!(!b.has_clip(id, "Still"));
    assert!(initial.has_clip(id, "Still"));
    b.finish_me(id, Reason::Other);
    let id = next(&mut b);
    assert_eq!(b.unit(id).object, first);
    assert!(!b.has_clip(id, "Still"));
    assert_eq!(b.unit(id).animation_pairs[&19], change.pairs);
    change.pairs.clear();
    assert!(b.change_animation_pairs(id, &change));
    assert!(!b.has_clip(id, "Walk"));
    change.overwrite = false;
    assert!(!b.change_animation_pairs(id, &change));
}

#[test]
fn animator_exclude_key_changes_runtime_resolution_and_can_be_removed() {
    use crate::entity::AnimationHook;
    let mut run = load("main_00-01", &[]);
    for enemy in &mut run.enemies {
        enemy.combat.modes[0].animations = vec![AnimationHook {
            path: 19,
            ..Default::default()
        }]
        .into();
    }
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    assert!(b.has_clip(id, "Idle"));
    assert!(b.modify_animation_excluded(id, &["Idle".into()], false));
    assert!(!b.has_clip(id, "Idle"));
    assert!(b.remove_animation_excluded(id, &["Idle".into()]));
    assert!(b.has_clip(id, "Idle"));
}
#[test]
fn a_skin_key_is_not_a_path_and_the_animator_decides_what_the_pool_keeps() {
    use crate::stage::prefab::shipped::Shipped;
    for (key, initial, skin, reset, faces) in [
        ("enemy_10220_kljbp", "default", "Fire_4", false, 1),
        ("enemy_10159_mntrjn", "Full", "full", true, 1),
        ("char_1030_noirc2", "default", "WhiteBlade", false, 2),
    ] {
        let mut run = load("main_00-01", &[]);
        let clips = Shipped::clips(key);
        for enemy in &mut run.enemies {
            enemy.combat.clips = (*clips).clone();
        }
        let mut b = start(run);
        let next = |b: &mut BattleController| {
            advance_until(b, |b| b.enemies().next().is_some());
            b.enemies().next().unwrap().0
        };
        let id = next(&mut b);
        assert_eq!(b.unit(id).skins.len(), faces);
        assert_eq!(&*b.unit(id).skins[0], initial);
        assert!(!b.unit_mut(id).set_spine_skin("missing", false));
        assert!(b.unit_mut(id).set_spine_skin(skin, true));
        assert!(!b.unit_mut(id).set_spine_skin(skin, true));
        assert!(b.unit_mut(id).set_spine_skin(skin, false));
        assert!(b.unit(id).skins.iter().all(|s| &**s == skin));
        b.finish_me(id, Reason::Other);
        let reused = next(&mut b);
        assert_eq!(
            &*b.unit(reused).skins[0],
            if reset { initial } else { skin }
        );
    }
}

fn mesh_enemies(key: &str) -> BattleController {
    use crate::stage::prefab::shipped::Shipped;
    let mut run = load("main_00-01", &[]);
    let clips = Shipped::clips_without_legacy(key);
    for enemy in &mut run.enemies {
        enemy.combat.clips = (*clips).clone();
    }
    for enemy in &mut run.stage.enemies.0 {
        let prefab = Arc::make_mut(&mut enemy.prefab);
        prefab.soles.clear();
        prefab.holder = (0., 0.); // Both mesh graphics are at the root, unlike the slime's skeleton.
    }
    start(run)
}

fn predefined_mesh(key: &str) -> (BattleController, InstanceId) {
    use crate::stage::prefab::shipped::Shipped;
    let mut run = load("act5d0_02", &[]);
    let trap = run.squad.iter_mut().find(|c| c.placed.is_some()).unwrap();
    trap.combat.clips = (*Shipped::clips(key)).clone();
    let b = start(run);
    let id = b.predefined_character("trap_008_farm#1").unwrap();
    (b, id)
}

#[test]
fn a_predefined_mesh_can_sample_before_the_first_battle_tick() {
    use crate::entity::MountKind;
    let (b, id) = predefined_mesh("trap_154_mugtps");
    assert_eq!(b.fixed_frame_cnt(), 0);
    assert!(b.mount_local(id, MountKind(0)).is_err());
}

#[test]
fn mesh_mount_aim_survives_automatic_play_and_clip_changes() {
    use crate::entity::MountKind;
    let (mut b, id) = predefined_mesh("trap_014_tower");
    let hit = b.aim_at(id, MountKind::HIT);
    let at = b.aim_point(&hit).unwrap().unwrap();
    for (key, force) in [("Actived", true), ("IdleOccupied", false), ("Idle", false)] {
        assert!(b.play_animation(id, key, force));
        assert_eq!(b.aim_point(&hit), Ok(Some(at)));
    }
    assert!(b.mount_local(id, MountKind(5)).is_err());
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(error.contains("SPECIAL_0 after idle_01"), "{error}");
}

// 110-p5x-uncounted.0: both ristar births read the original foot before Unity samples the clip.
#[test]
fn an_automatic_mesh_clip_leaves_the_birth_foot_intact_until_sampling() {
    use crate::entity::MountKind;
    let mut b = mesh_enemies("enemy_1334_ristar");
    advance_until(&mut b, |b| b.enemies().next().is_some());
    b.game().unwrap().checked_result().unwrap();
    let id = b.enemies().next().unwrap().0;
    let uid = b.instance_uid(id);
    let feet = b.trace().unwrap().iter().find_map(|r| match r.event {
        Event::Foot { uid: own, offset } if own == uid => Some(offset),
        _ => None,
    });
    assert_eq!(feet, Some((0, 0)));
    assert!(b.mount_local(id, MountKind(0)).is_err());
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(error.contains("FOOT after m_Animation(7,"), "{error}");
}

#[test]
fn a_hidden_mesh_waits_for_the_first_active_frame_to_sample() {
    use crate::engine::TickEvent;
    use crate::entity::MountKind;
    let mut b = mesh_enemies("enemy_1334_ristar");
    let hide: Listener = Arc::new(|b, (id, _)| b.show_object(id.unwrap(), false));
    b.events.listen(BattleEvent::UnitBorn, true, &hide);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    let foot = MountKind(0);
    assert!(b.mount_local(id, foot).is_ok());
    b.show_object(id, true);
    b.enemy_mut(id).born_remaining = Fp::from(1); // Don't start an explicit Idle on leaving BORN.
    let mut before_sample = None;
    b.on_tick(|b, event| {
        if event == TickEvent::LateTick(id) {
            before_sample = Some(b.mount_local(id, foot));
        }
    });
    assert!(matches!(before_sample, Some(Ok(_))));
    assert!(b.mount_local(id, foot).is_err());
}

#[test]
fn mesh_mount_follows_the_pooled_enemy_object_even_with_an_unexported_clip() {
    use crate::entity::MountKind;
    let mut b = mesh_enemies("enemy_1236_bouncy");
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let first = b.enemies().next().unwrap().0;
    let object = b.unit(first).object;
    let head = b.aim_at(first, MountKind(3));
    assert!(b.aim_point(&head).unwrap().is_some());
    b.request_state(first, crate::engine::EnemyState::Dead as i32);
    b.game().unwrap().checked_result().unwrap();
    let other = b.clone();
    assert!(other.aim_point(&head).is_err());
    let error = other
        .game()
        .unwrap()
        .checked_result()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("HEAD") && error.contains("Take 001"),
        "{error}"
    );
    b.finish_me(first, Reason::Other);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let (next, enemy) = b.enemies().next().unwrap();
    assert_eq!(enemy.unit.object, object);
    assert_eq!(b.aim_point(&head), Ok(None));
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(
        error.contains("FOOT") && error.contains(&format!("uid {} ", b.instance_uid(next))),
        "{error}"
    );
}

#[test]
fn a_baked_point_before_the_first_update_is_fresh_only_on_first_allocation() {
    use crate::entity::MountKind;
    let mut b = start(load("main_00-01", &[]));
    let points = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = points.clone();
    let born: Listener = Arc::new(move |b, (id, _)| {
        let id = id.unwrap();
        let point = b.mount_point(id, MountKind::HIT);
        let sample = b
            .unit(id)
            .mount_sample
            .as_ref()
            .and_then(|s| s.face.map(|_| s.time));
        seen.lock()
            .unwrap()
            .push((b.unit(id).object, point, sample));
    });
    b.events.listen(BattleEvent::UnitPostBorn, false, &born);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    let object = b.unit(id).object;
    let (x, y) = b.stage().map.anchor();
    let mut static_mounts = b.clone();
    static_mounts.unit_mut(id).mount_sample = None;
    let hit = static_mounts.mount_point(id, MountKind::HIT);
    let foot = static_mounts.mount_point(id, MountKind(0));
    assert_ne!(hit, [-x, -y, 0.]);
    assert_eq!(points.lock().unwrap()[0], (object, hit, None));
    b.play_at_speed(id, "Move", 1.).unwrap();
    assert_eq!(b.mount_point(id, MountKind(0)), foot);
    b.tick_animation(id, 0.125);
    assert_eq!(b.mount_point(id, MountKind(0)), foot);
    let last = b.unit(id).mount_sample.as_ref().unwrap().time;
    assert!(last > 0.);
    assert_ne!(b.mount_point(id, MountKind::HIT), [-x, -y, 0.]);
    b.finish_me(id, Reason::Other);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let (second, point, time) = points.lock().unwrap()[1];
    assert_eq!((second, time), (object, Some(last)));
    assert_ne!(point, [-x, -y, 0.]);
}

#[test]
fn an_enemy_with_a_born_clip_plays_it_for_the_time_until_it_is_born() {
    use crate::entity::MountKind;
    // The first enemy of H10-3 has the clip, which lasts a second; the one of 0-1 has none.
    for (stage, plays) in [("hard_10-03", true), ("main_00-01", false)] {
        let mut run = load(stage, &[]);
        for enemy in &mut run.stage.enemies.0 {
            Arc::make_mut(&mut enemy.prefab).delay = 2.;
        }
        let mut b = start(run);
        advance_until(&mut b, |b| b.enemies().next().is_some());
        let id = b.enemies().next().unwrap().0;
        assert_eq!(b.has_clip(id, "Born"), plays, "{stage}");
        if !plays {
            assert!(b.unit(id).playback.is_none());
            continue;
        }
        let (seconds, rate) = b.clip_time(id, "Born").unwrap();
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(play.speed, seconds / 2. * rate);
        run_for(&mut b, 2);
        assert_eq!(b.enemy(id).state(), Some(EnemyState::Born));
        let (x, y) = b.stage().map.anchor();
        assert_ne!(b.mount_point(id, MountKind::HIT), [-x, -y, 0.]);
    }
}

#[test]
fn the_shown_side_survives_recycling_mid_turn_but_the_switcher_resets() {
    let mut run = load("main_00-01", &[]);
    for enemy in &mut run.stage.enemies.0 {
        Arc::make_mut(&mut enemy.prefab).soles = vec![[(0.25, 0.), (-0.25, 0.)]];
    }
    let mut b = start(run);
    let log = Log::default();
    let own = log.clone();
    let born: Listener = Arc::new(move |b, (id, _)| {
        let unit = b.unit(id.unwrap());
        own.say(format!("{}:{}", unit.left, unit.pose().left));
    });
    b.events.listen(BattleEvent::UnitPostBorn, false, &born);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    let object = b.unit(id).object;
    assert!(b.enemy(id).foot_offset().0 > 0.);
    b.face_to(id, (1., 0.), true, false);
    b.face_to(id, (-1., 0.), false, false);
    assert!(!b.unit(id).pose().left);
    b.finish_me(id, Reason::Other);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let (_, enemy) = b.enemies().next().unwrap();
    assert_eq!(enemy.unit.object, object);
    assert!(enemy.foot_offset().0 < 0.);
    assert_eq!(log.take(), "true:false true:true");
}

/// A class that says what there is of an element as its talents would attach, and what it has as the class is
/// asked for the most of it.
#[derive(Debug)]
struct Asked(Log);

impl UnitClass for Asked {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn init_unit(&self, b: &mut BattleController, id: InstanceId, _: bool) {
        self.0
            .say(b.unit(id).ep.left(Element::Fire).as_int().to_string());
    }
    fn max_ep(&self, b: &BattleController, id: InstanceId) -> Fp {
        let unit = b.unit(id);
        if !unit.machine.is_running() {
            self.0.say(format!("{}:{}", unit.hp.as_int(), unit.inited));
        }
        Fp::from(100)
    }
}

/// 273BCA0-CCC and 27BD0B8-194: a new unit has nothing of any element until it is initialized, and then the
/// class is asked for each one, after the first HP.
#[test]
fn a_unit_gets_each_of_its_elements_after_its_hp() {
    let log = Log::default();
    let mut run = load("main_00-01", &[]);
    for enemy in &mut run.enemies {
        enemy.class = Arc::new(Asked(log.clone()));
        enemy.panel.set(MaxHp, Fp::from(7));
    }
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    assert_eq!(log.take(), "0 7:true 7:true 7:true 7:true 7:true 7:true");
    let (id, enemy) = b.enemies().next().unwrap();
    assert_eq!(enemy.unit.ep.left(Element::Fire), Fp::from(100));
    let ep = &mut b.unit_mut(id).ep;
    let max = Fp::from(200);
    ep.rescale(Fp::from(100), max);
    assert_eq!(ep.minimum(max), Fp::from(100));
    ep.set(Element::Fire, Fp::from(150));
    assert_eq!(ep.minimum(max), Fp::from(150));
}

/// 27C09C0 and 27BF9A4: a unit that is recycled has no buff any more, also none that came after its end, but
/// whoever listens to it still hears it.
#[test]
fn a_recycled_unit_has_no_buffs_but_still_tells() {
    let (mut b, _, rangers) = neighbours();
    let log = Log::default();
    does(&mut b, rangers, BuffEvent::OwnerFinish, |b, snapshot| {
        let id = snapshot.buff.unwrap().target;
        b.put(id, None, pays("late", &[]));
    });
    let ends: Listener = Arc::new(move |b, _| b.finish_me(rangers, Reason::Withdraw));
    let own = log.clone();
    let hears: Listener = Arc::new(move |b, _| own.say(b.instance_uid(rangers).to_string()));
    let events = &mut b.unit_mut(rangers).events;
    events.listen(UnitEvent::BuffTrigger, false, &ends);
    events.listen(UnitEvent::BuffTrigger, false, &hears);
    b.emit(UnitEvent::BuffTrigger, rangers, Arg::Nothing);
    assert_eq!(log.take(), "0");
    let mapped = b.unit(rangers).buffs.listed().count();
    assert_eq!(mapped, 0);
}

/// 27C3738: what an ability brings can end its owner at once, and then the later ones do not count down.
#[test]
fn an_ability_that_ends_its_owner_is_the_last_to_count_down() {
    let counted = |ends: bool| {
        let (mut b, id, _) = neighbours();
        let mut spec =
            super::ability_component_tests::spec(crate::parts::ability::passive::Passive);
        let data = gives("own", &[Flag::Silenced]).data;
        spec.behaviours
            .push(Arc::new(crate::parts::behaviour::buff::AfterAffecting {
                buffs: vec![data].into(),
                stop_only: false,
            }));
        let parts = b.make_abilities(id, &[spec.clone(), spec]);
        for a in &parts {
            b.give_ability(a, id, &super::ability_component_tests::assignment());
            b.attach_ability(a, id, false);
            let cooldown = &mut b.ability_mut(a).cooldown;
            *cooldown = PeriodicTimer::new(Fp::from(1));
            cooldown.restart();
        }
        b.ability_event(&parts[0], crate::entity::AbilityEvent::CastStart);
        let leave: Listener = Arc::new(move |b, _| {
            if ends {
                b.finish_me(id, Reason::Withdraw);
            }
        });
        b.unit_mut(id)
            .events
            .listen(UnitEvent::BuffStart, false, &leave);
        learn(Arc::make_mut(&mut b.running_game().run));
        b.tick_unit(id, Fp::from(1));
        [0, 1].map(|i| b.ability(&parts[i]).cooldown.ready())
    };
    assert_eq!([false, true].map(counted), [[true, true], [true, false]]);
}

pub(super) fn instant_kill() -> Act {
    let fields = json!({
        "_targetType": "TARGET",
        "_killSource": false,
        "_noSource": false,
        "_withdrawIfRallyPoint": false,
        "_resultIfInRallyPointMode": false,
        "_skipReborn": false,
        "_noReason": false,
        "_markReachExit": false,
        "_switchState": false,
    });
    act("InstantKill", fields)
}

/// N3, InstantKill 322B0C8: whom it ends, for which reason, whether 72 is heard and whether the unit moves on
/// afterwards (2B93DD0). Neither the flag nor a buff that cancels the attempt keeps it alive (27BD5E4,
/// 27BD8C0).
#[test]
fn each_switch_of_a_kill_has_its_own_end() {
    let (mut b, croissant, _) = neighbours();
    let enemy = b.enemies().next().unwrap().0;
    let log = Log::default();
    for (id, name) in [(croissant, "source"), (enemy, "target")] {
        b.put(id, None, gives("undeadable", &[Flag::Undeadable]));
        does(&mut b, id, BuffEvent::BeforeTrySetHpZero, |_, snapshot| {
            snapshot.modifier.cancel(CancelReason::None);
        });
        let own = log.clone();
        does(&mut b, id, BuffEvent::OwnerBeforeDead, move |_, _| {
            own.say(name.to_owned());
        });
    }
    let ended = |on: &[&str]| {
        let mut b = b.clone();
        let kill = on
            .iter()
            .fold(instant_kill(), |kill, field| kill.but(field, json!(true)));
        let mut snapshot = Snapshot {
            source: Some(croissant),
            target: Some(enemy),
            ..b.snapshot()
        };
        assert!(!run_as(&mut b, &[kill], ALL, &mut snapshot));
        let at = b.enemy(enemy).map_position();
        let reasons = [croissant, enemy].map(|id| b.any_unit(id).unwrap().finish_reason);
        b.tick_unit(enemy, FIXED_DELTA_TIME_FP);
        let moves = b.enemy(enemy).map_position() != at;
        (reasons, log.take(), moves)
    };
    let target = |reason, told: &str, moves| ([None, Some(reason)], told.to_owned(), moves);
    assert_eq!(ended(&[]), target(Reason::HpZero, "target", false));
    let source = ([Some(Reason::HpZero), None], "source".to_owned(), true);
    assert_eq!(ended(&["_killSource"]), source);
    let nobody = target(Reason::HpZeroWithNoSource, "target", false);
    assert_eq!(ended(&["_noSource"]), nobody);
    assert_eq!(ended(&["_noReason"]), target(Reason::Other, "", false));
    let stays = target(Reason::ReachExit, "", false);
    assert_eq!(ended(&["_markReachExit"]), stays);
    let goes = target(Reason::ReachExit, "", true);
    assert_eq!(ended(&["_markReachExit", "_switchState"]), goes);

    assert_eq!(
        ended(&["_skipReborn"]),
        target(Reason::HpZero, "target", false)
    );
    // 322B0C8: the switch diverts only a RallyPoint, never this enemy.
    assert_eq!(
        ended(&["_withdrawIfRallyPoint"]),
        target(Reason::HpZero, "target", false)
    );
}

/// 27C06F8 and 27C0818: both events of the pool say whether the unit disappears.
#[test]
fn the_unit_is_told_whether_it_disappears() {
    let (mut b, _, rangers) = neighbours();
    let events = [
        UnitEvent::BeforeAppearOrDisappear,
        UnitEvent::AppearOrDisappear,
    ];
    let all = brought(&mut b, rangers, &events);
    for on in [true, true, false] {
        b.set_disappeared(rangers, on);
    }
    let expected = [true, true, false, false].map(Arg::On);
    assert_eq!(*all.lock().unwrap(), expected);
}

/// N1, 273BBA8 and 27C0630: 28 and 43 still see the old value and the old state, and the same value again
/// tells nothing. Only an enemy listens to the node (334D930).
#[test]
fn who_disappears_is_told_before_its_state_changes() {
    let node = |on: bool| {
        let fields = json!({ "_targetType": "TARGET", "_isDisappear": on });
        act("SetDisappear", fields)
    };
    let (mut b, croissant, _) = neighbours();
    let enemy = b.enemies().next().unwrap().0;
    let log = Log::default();
    let now = |b: &BattleController, id| {
        let unit = b.unit(id);
        format!("{} {}", unit.disappeared, unit.machine.current())
    };
    for id in [croissant, enemy] {
        for (event, number) in [
            (BuffEvent::BeforeDisappear, 28),
            (BuffEvent::BeforeAppear, 43),
        ] {
            let own = log.clone();
            does(&mut b, id, event, move |b, _| {
                own.say(format!("{number}: {}", now(b, id)));
            });
        }
    }
    let before = b.unit(enemy).machine.current();
    let away = EnemyState::Disappear as i32;
    for (on, told, then) in [
        (true, format!("28: false {before}"), away),
        (true, String::new(), away),
        (false, format!("43: true {away}"), away),
        (false, String::new(), away),
    ] {
        assert!(run(&mut b, enemy, 0, &[node(on)]));
        assert_eq!((log.take(), now(&b, enemy)), (told, format!("{on} {then}")));
    }
    // 2B9A13C.
    b.tick_unit(enemy, FIXED_DELTA_TIME_FP);
    assert_eq!(now(&b, enemy), "false 1");

    assert!(!run(&mut b, croissant, 0, &[node(true)]));
    assert_eq!(log.take(), "");
    let before = b.unit(croissant).machine.current();
    b.set_disappeared(croissant, true);
    assert_eq!(log.take(), format!("28: false {before}"));
    assert_eq!(now(&b, croissant), "true 8");
    b.set_disappeared(croissant, false);
    b.tick_unit(croissant, FIXED_DELTA_TIME_FP);
    assert_eq!(now(&b, croissant), "false 1");
}

/// 27C461C, 27B5184, 27B56C0 and 2B99684: who has disappeared is not hurt though the damage is forced, is no
/// target, is not blocked and does not walk.
#[test]
fn nobody_finds_who_has_disappeared() {
    let (mut b, spot) = crowd();
    let enemy = b.blocked_by(spot)[0];
    let selector = b.unit(spot).selectors[0].clone();
    let finds = |b: &mut BattleController| {
        let found = b.find_targets(&selector);
        found.unwrap_or_default().contains(&enemy)
    };
    assert!(finds(&mut b));
    b.set_disappeared(enemy, true);
    assert!(!finds(&mut b));
    let (hp, at) = (b.unit(enemy).hp, b.enemy(enemy).map_position());
    let info = AttackInfo::new(Fp::from(1_000), DamageType::Pure, Fp::from(1));
    let target = ObjectPtr::new(&b, enemy);
    let mut modifier = Modifier::damage(Fp::from(1_000), &info, None, target);
    b.apply_modifier(enemy, &mut modifier, true);
    assert_eq!(b.unit(enemy).hp, hp);
    run_for(&mut b, 5);
    let e = b.enemy(enemy);
    assert_eq!((b.blocker(enemy), e.map_position()), (None, at));
    b.set_disappeared(enemy, false);
    b.apply_modifier(
        enemy,
        &mut Modifier::damage(Fp::from(1_000), &info, None, target),
        true,
    );
    assert!(b.unit(enemy).hp < hp);
}

/// 2BCF81C and 334B27C: a unit leaves its tables and comes back at their end, on the side of the entry `value`
/// if there is one. Its pool and that of the battle hear of it in between.
#[test]
fn a_unit_that_changes_its_side_is_registered_anew() {
    let node = act(
        "SwitchSide",
        json!({
            "_targetType": "TARGET",
            "_sideType": "ALLY",
            "_alwaysShowEnemyHp": false,
            "_markEnemyKilled": false,
        }),
    );
    let (mut b, spot) = crowd();
    let enemy = b.enemies().next().unwrap().0;
    let log = Log::default();
    let listener = |name: &'static str| -> Listener {
        let own = log.clone();
        Arc::new(move |b: &mut BattleController, _| {
            let held = b.tables().all().contains(&enemy);
            own.say(format!("{name} {:?} {held}", b.unit(enemy).side));
        })
    };
    let own = listener("unit");
    let all = listener("battle");
    let pool = &mut b.unit_mut(enemy).events;
    pool.listen(UnitEvent::SideSwitch, false, &own);
    b.events.listen(BattleEvent::UnitSwitchSide, false, &all);
    assert!(run(&mut b, enemy, 0, &[node.clone()]));
    assert_eq!(log.take(), "unit Ally false battle Ally false");
    assert_eq!(b.tables().all().last(), Some(&enemy));
    assert_eq!(b.tables().of_side(BattleSide::Ally), [spot, enemy]);
    assert!(!b.tables().of_side(BattleSide::Enemy).contains(&enemy));
    assert!(b.tables().of_type(true).contains(&enemy));
    assert!(run(&mut b, enemy, 0, &[node.with("value", 4.)]));
    assert_eq!(b.tables().of_side(BattleSide::Neutral), [enemy]);
}
