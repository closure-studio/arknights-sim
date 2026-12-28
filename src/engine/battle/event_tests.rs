//! Chapters 8 and 10 of P5_BATTLE_FRAMEWORK.md: the context, the walks and the entries of the events.
use super::ability_tests::{MAIN_01_01, SPOT, captured_battle, load};
use super::buff_tests::{buff, run_for, struck, stunning};
use super::lifecycle::Reason;
use super::lifecycle_tests::finish;
use super::node_tests::{
    Act, clear_all, cost, create, damage_scale, evade, finish_buff, give, named, new, with,
};
use super::side_tests::{advance_until, start};
use super::talent_tests::{neighbours, passive, uids};
use super::*;
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::event_pool::Told;
use crate::engine::{Arg, InstanceId, Listener, Modifier, ObjectPtr, TargetType, UnitEvent};
use crate::entity::{AbilityBuff, Attribute, BuffData, DamageType, Operation};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// What `act` changes the cost by, one change after another. Only nodes do that here.
pub(super) fn costs(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<i32> {
    let from = b.trace().unwrap().len();
    act(b);
    let rows = b.trace().unwrap()[from..].iter();
    let costs = rows.filter_map(|row| match row.event {
        Event::CostMod { delta, .. } => Some(delta),
        _ => None,
    });
    costs.collect()
}

fn hit(b: &mut BattleController, id: InstanceId) {
    struck(b, None, id, Fp::from(100), DamageType::Physical);
}

/// A part of no class, which changes the cost by this much.
#[derive(Debug)]
struct Pays(i32);

impl ActionNode for Pays {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        battle.modify_cost(None, self.0);
        true
    }
}

/// A buff without a group that pays for each of these events.
pub(super) fn pays(key: &str, events: &[(BuffEvent, i32)]) -> AbilityBuff {
    let events = events.iter();
    let lists = events.map(|&(event, by)| (event, ActionList::new(vec![Box::new(Pays(by))])));
    let data = BuffData {
        alone: true,
        template: named(Arc::new(lists.collect())),
        ..buff(key, &[]).into()
    };
    AbilityBuff {
        data: data.into(),
        board: Arc::default(),
    }
}

/// D2: 2749B90 takes the source of the buff itself, who need not be its owner and can be gone.
#[test]
fn a_list_runs_with_the_source_of_its_own_buff() {
    let (base, croissant, rangers) = neighbours();
    let sources = |b: &mut BattleController| {
        let from = b.trace().unwrap().len();
        hit(b, croissant);
        let buffs = side_tests::buffs(b);
        let rows = b.trace().unwrap()[from..].iter();
        let sources = rows.filter_map(|row| match &row.event {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } => {
                let (source, key) = buffs[buff];
                key.starts_with("new").then_some(source)
            }
            _ => None,
        });
        sources.collect::<Vec<_>>()
    };
    let mut b = base.clone();
    for (key, source) in [
        ("own", Some(croissant)),
        ("other", Some(rangers)),
        ("none", None),
    ] {
        let new = vec![create(&format!("new_{key}"))];
        b.put(croissant, source, passive(key, BuffEvent::TakeDamage, new));
    }
    let [own, other] = [croissant, rangers].map(|id| b.instance_uid(id));
    assert_eq!(sources(&mut b), [own, other, 0]);
    b.finish_me(rangers, Reason::Withdraw);
    assert_eq!(sources(&mut b), [own, 0, 0]);
}

/// D6: 8C9C4BC. A buff that comes within an event is not among those that a walk within it goes over, so
/// a clear does not end it, and only marks it for the next update (274C0DC).
#[test]
fn a_walk_within_an_event_goes_over_the_buffs_of_the_event() {
    let (mut b, croissant, _) = neighbours();
    let event = BuffEvent::BuffFinish;
    let created = give("BUFF_OWNER", new("new", event, vec![cost(5)]));
    let nodes = vec![created, clear_all(&["clears"])];
    b.put(croissant, None, pays("old", &[(BuffEvent::BuffFinish, 3)]));
    let clears = b.put(
        croissant,
        None,
        passive("clears", BuffEvent::TakeDamage, nodes),
    );
    assert_eq!(costs(&mut b, |b| hit(b, croissant)), [3]);
    assert_eq!(uids(&b, croissant), [clears, clears + 1]);
    assert_eq!(costs(&mut b, |b| run_for(b, 1)), [5]);
    assert_eq!(uids(&b, croissant), [clears]);
    // Outside an event the same clear ends it.
    b.put(croissant, None, pays("new", &[(event, 5)]));
    assert_eq!(costs(&mut b, |b| b.clear_buffs(croissant)), [5]);
}

/// 275AB90 spares only the keys that it is given, so a buff can end itself in its own start. The rest of
/// its list still runs, and it never acts (274D730).
#[test]
fn a_buff_that_clears_itself_in_its_start_is_gone_after_it() {
    let (mut b, croissant, _) = neighbours();
    let old = uids(&b, croissant);
    let lists = [
        (
            BuffEvent::BuffStart,
            vec![cost(1), clear_all(&["old"]), cost(2)],
        ),
        (BuffEvent::BuffFinish, vec![cost(3)]),
    ];
    let atk = b.unit(croissant).atk();
    let kept = b.put(
        croissant,
        None,
        pays("old", &[(BuffEvent::OtherBuffStart, 9)]),
    );
    let from = b.trace().unwrap().len();
    let doubles = buff("clears", &[(Attribute::Atk, Operation::Multiplier, 1.)]);
    let given = costs(&mut b, |b| {
        b.put(croissant, None, with(doubles, &lists));
    });
    assert_eq!(given, [1, 3, 2]);
    assert_eq!(uids(&b, croissant), [kept]);
    assert!(!old.is_empty());
    assert_eq!(b.unit(croissant).atk(), atk);
    let rows = b.trace().unwrap()[from..].iter();
    let given = rows.filter_map(|row| match row.event {
        Event::BuffOn { buff, .. } => Some(buff),
        _ => None,
    });
    assert!(given.eq([0]));
}

/// 275AB44 and 26D9620: a buff that has had its finish is an object until the next frame.
#[test]
fn a_finished_buff_stays_an_object_until_the_next_frame() {
    let (mut b, croissant, _) = neighbours();
    let buff = b
        .add_buff(croissant, None, buff("ends", &[]))
        .unwrap()
        .unwrap();
    assert!(b.remove_buff(buff));
    b.finish_buffs(croissant);
    assert!(!uids(&b, croissant).contains(&buff.uid));
    assert!(b.has_buff(buff));
    b.on_tick(|_, _| {});
    assert!(!b.has_buff(buff));
}

/// The entry of 3, 29, 34 and 4 asks no buff whether it acts, and gives each all of its events before
/// the next one hears of any. Every other entry passes over one that has ended.
#[test]
fn a_leaving_unit_tells_each_buff_everything_at_its_turn() {
    use BuffEvent::{
        OwnerFinish, OwnerKilled, OwnerKilledByMainTarget, OwnerReachExit, TakeDamage,
    };
    let (mut base, croissant, rangers) = neighbours();
    let all = |by: i32| {
        [
            (OwnerKilled, by),
            (OwnerKilledByMainTarget, 2 * by),
            (OwnerReachExit, 3 * by),
            (OwnerFinish, 4 * by),
            (TakeDamage, 5 * by),
        ]
    };
    let ended = base.put(croissant, None, pays("ended", &all(1)));
    base.put(croissant, None, pays("lasts", &all(10)));
    base.end_buff(croissant, ended);
    let told = |reason, killer| {
        let mut b = base.clone();
        costs(&mut b, |b| b.raise_finish(croissant, reason, killer))
    };
    assert_eq!(told(Reason::HpZero, Some(rangers)), [1, 2, 4, 10, 20, 40]);
    assert_eq!(told(Reason::HpZero, None), [1, 4, 10, 40]);
    assert_eq!(told(Reason::ReachExit, None), [3, 4, 30, 40]);
    assert_eq!(told(Reason::Withdraw, None), [4, 40]);
    assert_eq!(costs(&mut base, |b| hit(b, croissant)), [50]);
}

/// 27C2D38 and 27C2D48: each other buff that acts hears of 36, and at once of 45 if the new one can be
/// resisted. The new one hears of neither.
#[test]
fn the_other_buffs_hear_of_a_new_one() {
    use BuffEvent::{OtherBuffStart, OtherResistableBuffStart};
    let (mut b, croissant, _) = neighbours();
    let hears = |key: &str, by| {
        let events = [(OtherBuffStart, by), (OtherResistableBuffStart, 2 * by)];
        pays(key, &events)
    };
    let mut give = |new: AbilityBuff| {
        costs(&mut b, |b| {
            b.put(croissant, None, new);
        })
    };
    assert!(give(hears("one", 1)).is_empty());
    assert_eq!(give(hears("two", 10)), [1]);
    let stun = pays("", &[]).like(stunning());
    assert_eq!(give(stun), [1, 2, 10, 20]);
}

/// 27680D0-2768100: whether a buff acts is asked once, before 36, so that one that ends itself then still
/// hears of 45.
#[test]
fn a_buff_that_ends_itself_at_36_still_hears_of_45() {
    use BuffEvent::{OtherBuffStart, OtherResistableBuffStart};
    let (mut b, croissant, _) = neighbours();
    let events = [
        (OtherBuffStart, vec![finish_buff()]),
        (OtherResistableBuffStart, vec![cost(1)]),
    ];
    let own = with(buff("own", &[]), &events);
    b.put(croissant, None, own);
    let paid = costs(&mut b, |b| {
        b.add_buff(croissant, None, stunning()).unwrap();
    });
    assert_eq!(paid, [1]);
}

/// The guards give back the context and the walk, also after a panic, and a clone that a callback makes
/// is in neither.
#[test]
fn a_panic_leaves_no_layer_and_a_clone_is_in_none() {
    let (mut b, croissant, rangers) = neighbours();
    let target = Some(ObjectPtr::new(&b, rangers));
    let old = uids(&b, croissant);
    let mut copy = None;
    let run = catch_unwind(AssertUnwindSafe(|| {
        b.within(
            |top| top.target = target,
            |b| {
                b.walk(croissant, false, |b, _| {
                    b.add_buff(croissant, None, buff("new", &[])).unwrap();
                    assert_eq!(b.snapshot().target, Some(rangers));
                    copy = Some(b.clone());
                    panic!("a node");
                });
            },
        );
    }));
    assert!(run.is_err());
    for mut b in [b, copy.unwrap()] {
        assert_eq!(b.snapshot().target, None);
        let mut walked = Vec::new();
        b.walk(croissant, false, |_, uid| walked.push(uid));
        assert_eq!(walked.len(), old.len() + 1);
    }
}

/// A part of no class, which panics as long as this counts down, and then changes the cost.
#[derive(Debug)]
struct Breaks(AtomicU32);

impl ActionNode for Breaks {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        assert_eq!(self.0.load(Relaxed), 0, "{}", self.0.fetch_sub(1, Relaxed));
        battle.modify_cost(None, 1);
        true
    }
}

// 2749A8C limits the current list, not the walk or a sibling's first entry.
#[test]
fn a_third_hit_skips_only_the_recursing_buff() {
    use super::modifier_tests::{Log, does};
    let (mut b, _, id) = neighbours();
    let log = Log::default();
    let first = log.clone();
    does(&mut b, id, BuffEvent::TakeDamage, move |b, _| {
        first.say("enter".into());
        b.raise(BuffEvent::TakeDamage, id, Layer::default());
        first.say("leave".into());
    });
    let second = log.clone();
    does(&mut b, id, BuffEvent::TakeDamage, move |_, _| {
        second.say("sibling".into())
    });
    for _ in 0..2 {
        b.raise(BuffEvent::TakeDamage, id, Layer::default());
        assert_eq!(
            log.take(),
            "enter enter sibling leave sibling leave sibling"
        );
    }
}

// 274D7E4 still sweeps after an unobserved always-entry, unlike the conditional entry at 275C270.
#[test]
fn an_unheard_event_can_still_finish_a_marked_buff() {
    let (mut b, _, id) = neighbours();
    let uid = b.put(id, None, pays("ending", &[(BuffEvent::BuffFinish, 7)]));
    b.mark_finish(BuffId { target: id, uid }, false);
    for (event, expected) in [
        (BuffEvent::PalsyOverflow, vec![]),
        (BuffEvent::OwnerBorn, vec![7]),
    ] {
        assert!(!b.unit(id).buffs.hears(event));
        assert_eq!(
            costs(&mut b, |b| {
                b.raise(event, id, Layer::default());
            }),
            expected
        );
    }
}

/// The depth of a buff in an event is given back too: twice is the limit of this one.
#[test]
fn a_panic_leaves_no_depth_behind() {
    let (mut b, _, rangers) = neighbours();
    let list = ActionList::new(vec![Box::new(Breaks(AtomicU32::new(3)))]);
    let mut breaks = pays("breaks", &[]);
    breaks.edit().template = named(Arc::new([(BuffEvent::TakeDamage, list)].into()));
    b.put(rangers, None, breaks);
    for _ in 0..3 {
        assert!(catch_unwind(AssertUnwindSafe(|| hit(&mut b, rangers))).is_err());
    }
    assert_eq!(costs(&mut b, |b| hit(b, rangers)), [1]);
}

/// Entity.OnFinish pushes the killer as the main target, a plain reference. A source with a UID is gone
/// with its object, and what a node still holds of a unit stays until the frame ends.
#[test]
fn a_unit_that_is_recycled_within_a_layer_stays_for_plain_references() {
    let (mut b, _, rangers) = neighbours();
    let own = ObjectPtr::new(&b, rangers);
    let ability = b.unit(rangers).parts[0].clone();
    b.within(
        |top| {
            (top.source, top.main_target) = (Some(own), Some(rangers));
            top.ability = Some(ability.clone());
        },
        |b| {
            let owner = |b: &BattleController| {
                let snapshot = b.snapshot();
                assert_eq!(snapshot.ability, Some(ability.clone()));
                b.action_target(&snapshot, ActionTargetType::AbilityOwner)
            };
            assert_eq!(owner(b), Some(rangers));
            b.finish_me(rangers, Reason::Withdraw);
            // It locks its owner at each question (315CD8C, 268845C).
            assert_eq!(owner(b), None);
            let snapshot = b.snapshot();
            assert_eq!(
                (snapshot.source, snapshot.main_target),
                (None, Some(rangers))
            );
        },
    );
    assert!(b.any_unit(rangers).is_some());
    b.on_tick(|_, _| {});
    assert!(b.any_unit(rangers).is_none());
}

/// 29CEE7C, asked again at 27AA144: a hit that its source has cancelled, or scaled to nothing, is still
/// heard of by the target, but changes no HP and has nothing after it.
#[test]
fn a_hit_that_its_output_has_cancelled_changes_nothing() {
    use BuffEvent::{AfterOutputDamage, OutputDamage, TakeDamage};
    let (base, croissant, rangers) = neighbours();
    let heard = |output: Act| {
        let mut b = base.clone();
        b.put(rangers, None, passive("own", OutputDamage, vec![output]));
        b.put(rangers, None, pays("after", &[(AfterOutputDamage, 1)]));
        b.put(croissant, None, pays("target", &[(TakeDamage, 10)]));
        let before = b.unit(croissant).hp;
        let told = costs(&mut b, |b| {
            let damage = DamageType::Physical;
            struck(b, Some(rangers), croissant, Fp::from(100), damage);
        });
        (told, b.unit(croissant).hp < before)
    };
    assert_eq!(heard(damage_scale(0.5)), (vec![10, 1], true));
    assert_eq!(heard(damage_scale(0.)), (vec![10], false));
    assert_eq!(heard(evade("PHYSICAL", 1.)), (vec![10], false));
}

/// One that changes the cost by this much when it hears of an event, but not of such a change.
fn paid(by: i32) -> Listener {
    Arc::new(move |battle: &mut BattleController, (_, given): Told| {
        let of_cost = |own: &Modifier| own.target_type() == TargetType::Cost;
        if !matches!(&given, Arg::Modifier(own) if of_cost(own)) {
            battle.modify_cost(None, by);
        }
    })
}

/// `buffs` of `id` pay as they stand here, its pool ten more and the pool of the battle a hundred.
pub(super) fn heard(
    b: &mut BattleController,
    id: InstanceId,
    buffs: &[(BuffEvent, i32)],
    unit: &[(UnitEvent, i32)],
    battle: &[(BattleEvent, i32)],
) -> u32 {
    for &(event, by) in unit {
        let pool = &mut b.unit_mut(id).events;
        pool.listen(event, false, &paid(10 + by));
    }
    for &(event, by) in battle {
        b.events.listen(event, false, &paid(100 + by));
    }
    b.put(id, None, pays("hears", buffs))
}

/// ApplyModifier 27A9F3C: the buffs of the unit come first, then its pool, then that of the battle
/// (27C0F14-94, 27C1058-84, 27C1D3C-68, 27C46FC-778, 27C15CC-164C). A heal has no event of a buff while
/// it is taken (27C1960).
#[test]
fn a_change_of_hp_goes_through_the_buffs_and_then_the_pools() {
    let (mut b, croissant, rangers) = neighbours();
    heard(
        &mut b,
        croissant,
        &[
            (BuffEvent::BeforeApplyingModifier, 1),
            (BuffEvent::TakeDamage, 4),
            (BuffEvent::AppliedModifier, 6),
        ],
        &[
            (UnitEvent::BeforeApplyingModifier, 1),
            (UnitEvent::TakeDamage, 4),
            (UnitEvent::TakeHeal, 5),
            (UnitEvent::AppliedModifier, 6),
        ],
        &[
            (BattleEvent::BeforeApplyingModifier, 1),
            (BattleEvent::AppliedModifier, 6),
        ],
    );
    heard(
        &mut b,
        rangers,
        &[
            (BuffEvent::OutputModifier, 2),
            (BuffEvent::OutputDamage, 3),
            (BuffEvent::AfterOutputDamage, 7),
            (BuffEvent::AfterOutputHeal, 8),
        ],
        &[(UnitEvent::OutputModifier, 2), (UnitEvent::OutputDamage, 3)],
        &[],
    );
    let mut changed = |damage| {
        costs(&mut b, |b| {
            struck(b, Some(rangers), croissant, Fp::from(100), damage);
        })
    };
    let hit = [1, 11, 101, 2, 12, 3, 13, 4, 14, 6, 16, 106, 7];
    assert_eq!(changed(DamageType::Physical), hit);
    let heal = [1, 11, 101, 2, 12, 15, 6, 16, 106, 8];
    assert_eq!(changed(DamageType::Heal), heal);
}

/// The pool of a unit hears of its states before its buffs do (27C3E00-14), and of the start and the
/// finish of a buff after the nodes of that (27444B4-F8, 27445B4-620).
#[test]
fn a_change_of_state_goes_through_the_pool_and_then_the_buffs() {
    let (mut b, croissant, _) = neighbours();
    heard(
        &mut b,
        croissant,
        &[(BuffEvent::AbnormalFlagDirty, 3)],
        &[
            (UnitEvent::BuffStart, 2),
            (UnitEvent::AbnormalFlagDirty, 3),
            (UnitEvent::BuffFinish, 5),
        ],
        &[],
    );
    let stun = pays("", &[(BuffEvent::BuffStart, 1), (BuffEvent::BuffFinish, 4)]);
    let stun = stun.like(stunning());
    let mut uid = 0;
    let start = costs(&mut b, |b| uid = b.put(croissant, None, stun));
    assert_eq!(start, [1, 12, 13, 3]);
    b.end_buff(croissant, uid);
    // Its modifier is taken off once more in between (27445D8).
    let finish = costs(&mut b, |b| b.finish_buffs(croissant));
    assert_eq!(finish, [4, 13, 3, 15]);
}

/// Entity.OnFinish 27C0148 and Unit.OnFinish 2BCEC0C: the killer, the pool, the buffs, the finish of
/// these, the pool again and at last the battle. Only a death is one.
#[test]
fn a_unit_leaves_through_the_buffs_and_the_pools() {
    let (mut base, croissant, rangers) = neighbours();
    heard(
        &mut base,
        rangers,
        &[(BuffEvent::TargetKilled, 1)],
        &[],
        &[],
    );
    heard(
        &mut base,
        croissant,
        &[(BuffEvent::OwnerFinish, 3), (BuffEvent::BuffFinish, 4)],
        &[
            (UnitEvent::Death, 2),
            (UnitEvent::BuffFinish, 4),
            (UnitEvent::Finish, 5),
        ],
        &[(BattleEvent::UnitFinish, 6)],
    );
    let gone = |reason, killer| {
        let mut b = base.clone();
        // Those of its talents finish as well.
        let mut told = costs(&mut b, |b| finish(b, croissant, reason, killer));
        told.dedup();
        told
    };
    assert_eq!(
        gone(Reason::HpZero, Some(rangers)),
        [1, 12, 3, 14, 4, 14, 15, 106]
    );
    assert_eq!(gone(Reason::Withdraw, None), [3, 14, 4, 14, 15, 106]);
}

/// Unit.OnBorn 2BCF9F0-FAC4 and Character.OnBorn 2B699FC-A3C (native-2.md, Popukar, #84643-95): 12, the common
/// abilities, the two events of the battle, 35, and only then the trait.
#[test]
fn a_birth_is_heard_of_around_the_common_abilities_and_before_the_trait() {
    use BuffEvent::{BuffStart, OwnerBorn, OwnerPostBorn};
    let heard = |by| {
        [
            (BuffStart, by),
            (OwnerBorn, by + 1),
            (OwnerPostBorn, by + 2),
        ]
    };
    let mut run = load("main_00-01", &[(SPOT, 60, (2, 6), 1)]);
    let op = &mut run.squad[0];
    op.talents = vec![
        op.combat
            .passive_talent(None, true, vec![pays("talent", &heard(10))]),
    ];
    op.combat.commons = vec![op.combat.passive(pays("common", &heard(20)))];
    op.own_trait = vec![op.combat.passive(pays("trait", &heard(30)))];
    let mut b = start(run);
    for (event, by) in [(BattleEvent::UnitBorn, 1), (BattleEvent::UnitPostBorn, 2)] {
        b.events.listen(event, false, &paid(by));
    }
    let deployed = |b: &BattleController| b.operators().next().is_some();
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 59);
    let before = b.trace().unwrap().len();
    advance_until(&mut b, deployed);
    let rows = b.trace().unwrap()[before..].iter();
    let paid = rows.filter_map(|row| match row.event {
        Event::CostMod { delta, .. } if delta > 0 => Some(delta),
        _ => None,
    });
    let mut paid: Vec<_> = paid.collect();
    // An enemy is born with the two of the battle alone.
    while paid.starts_with(&[1, 2]) {
        paid.drain(..2);
    }
    assert_eq!(paid, [11, 20, 1, 2, 12, 22, 30]);
}

/// 27DC83C, the first who hears of the end of a unit, logs who it was and the number of its FinishReason.
#[test]
fn the_end_of_a_unit_is_logged_with_its_reason() {
    let (b, croissant, rangers) = neighbours();
    for (id, key, reason, extra) in [
        (croissant, "char_201_moeshd", Reason::Withdraw, "4"),
        (rangers, "char_503_rang", Reason::HpZero, "2"),
    ] {
        let mut b = b.clone();
        let from = b.trace().unwrap().len();
        let reference = |kind, key: &str, uid| crate::trace::Ref {
            kind,
            key: key.into(),
            uid,
            side: 0,
            layer: 0,
        };
        let expected = Event::Log {
            log_type: 3,
            source: reference(1, key, b.instance_uid(id)),
            target: reference(0, "-", 0),
            delta: 0,
            after: 0,
            extra: extra.into(),
            extra2: "-".into(),
        };
        b.finish_me(id, reason);
        let rows = b.trace().unwrap()[from..].iter().map(|r| r.event.clone());
        let logs = rows.filter(|e| matches!(e, Event::Log { .. }));
        assert_eq!(logs.collect::<Vec<_>>(), [expected]);
    }
}

/// Each unit is born, leaves and, if it is an enemy, is recycled once for the battle.
#[test]
fn the_battle_hears_of_every_unit() {
    use BattleEvent::{EnemyReachedExit, EnemyRecycled, UnitBorn, UnitFinish, UnitPostBorn};
    let mut b = captured_battle(274, MAIN_01_01);
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    for event in [
        UnitBorn,
        UnitPostBorn,
        UnitFinish,
        EnemyReachedExit,
        EnemyRecycled,
    ] {
        let heard = Arc::clone(&heard);
        let listener: Listener =
            Arc::new(move |_, (unit, _)| heard.lock().unwrap().push((event, unit)));
        b.events.listen(event, false, &listener);
    }
    while b.game().unwrap().result().is_none() {
        b.on_tick(|_, _| {});
    }
    let heard = heard.lock().unwrap();
    let count = |event| heard.iter().filter(|(e, _)| *e == event).count();
    let rows = |is: fn(&Event) -> bool| {
        let rows = b.trace().unwrap().iter();
        rows.filter(|row| is(&row.event)).count()
    };
    let born = rows(|e| matches!(e, Event::Deploy { .. } | Event::Create { .. }));
    assert!(born > 0);
    assert_eq!([count(UnitBorn), count(UnitPostBorn)], [born, born]);
    let left = rows(|e| matches!(e, Event::Log { log_type: 3, .. }));
    assert_eq!(count(UnitFinish), left);
    let exits = rows(|e| matches!(e, Event::Log { log_type: 3, extra, .. } if extra == "1"));
    assert_eq!(count(EnemyReachedExit), exits);
    let recycled = rows(|e| matches!(e, Event::Recycle { .. }));
    assert_eq!(count(EnemyRecycled), recycled);
}
