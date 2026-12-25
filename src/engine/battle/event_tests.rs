//! Chapters 8 and 10 of P5_BATTLE_FRAMEWORK.md: the context, the walks and the entries of the events.
use super::buff_tests::{buff, struck, stunning};
use super::lifecycle::Reason;
use super::node_tests::{Act, clear_all, cost, create, damage_scale, evade, give, new, with};
use super::talent_tests::{neighbours, passive, uids};
use super::*;
use crate::engine::{InstanceId, ObjectPtr};
use crate::entity::{DamageType, Passive};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// What `act` changes the cost by, one change after another. Only nodes do that here.
fn costs(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<i32> {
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

/// A buff without a group that pays for each of these events.
fn pays(key: &str, events: &[(BuffEvent, i32)]) -> Passive {
    Passive {
        group: None,
        ..with(buff(key, &[]), &paying(events))
    }
}

fn paying(events: &[(BuffEvent, i32)]) -> Vec<(BuffEvent, Vec<Act>)> {
    let events = events.iter();
    events.map(|&(event, by)| (event, vec![cost(by)])).collect()
}

/// D2: 2749B90 takes the source of the buff itself, who need not be its owner and can be gone.
#[test]
fn a_list_runs_with_the_source_of_its_own_buff() {
    let (base, croissant, rangers) = neighbours();
    let sources = |b: &mut BattleController| {
        let from = b.trace().unwrap().len();
        hit(b, croissant);
        let rows = b.trace().unwrap()[from..].iter();
        let sources = rows.filter_map(|row| match &row.event {
            Event::BuffOn { source, key, .. } if key.starts_with("new") => Some(*source),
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
        b.new_buff(croissant, source, passive(key, BuffEvent::TakeDamage, new));
    }
    let [own, other] = [croissant, rangers].map(|id| b.instance_uid(id));
    assert_eq!(sources(&mut b), [own, other, 0]);
    b.finish_me(rangers, Reason::Withdraw);
    assert_eq!(sources(&mut b), [own, 0, 0]);
}

/// D6: 8C9C4BC. A buff that comes within an event is not among those that a walk within it goes over, so
/// a clear does not end it, and only drops it at last (275B480-574).
#[test]
fn a_walk_within_an_event_goes_over_the_buffs_of_the_event() {
    let (mut b, croissant, _) = neighbours();
    let event = BuffEvent::BuffFinish;
    let created = give("BUFF_OWNER", new("new", event, vec![cost(5)]));
    let nodes = vec![created, clear_all(&["clears"])];
    b.new_buff(croissant, None, pays("old", &[(BuffEvent::BuffFinish, 3)]));
    let clears = b.new_buff(
        croissant,
        None,
        passive("clears", BuffEvent::TakeDamage, nodes),
    );
    assert_eq!(costs(&mut b, |b| hit(b, croissant)), [3]);
    assert_eq!(uids(&b, croissant), [clears]);
    // Outside an event the same clear ends it.
    b.new_buff(croissant, None, pays("new", &[(event, 5)]));
    assert_eq!(costs(&mut b, |b| b.clear_but(croissant, &[])), [5]);
}

/// 275AB44 and 26D9620: a buff that has had its finish is an object until the next frame.
#[test]
fn a_finished_buff_stays_an_object_until_the_next_frame() {
    let (mut b, croissant, _) = neighbours();
    let buff = b.add_buff(croissant, None, buff("ends", &[])).unwrap();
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
    let ended = base.new_buff(croissant, None, pays("ended", &all(1)));
    base.new_buff(croissant, None, pays("lasts", &all(10)));
    base.end_buff(croissant, ended);
    let told = |reason, killer| {
        let mut b = base.clone();
        costs(&mut b, |b| b.raise_finish(croissant, reason, killer))
    };
    assert_eq!(told(Reason::Death, Some(rangers)), [1, 2, 4, 10, 20, 40]);
    assert_eq!(told(Reason::Death, None), [1, 4, 10, 40]);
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
    let mut give = |new: Passive| {
        costs(&mut b, |b| {
            b.new_buff(croissant, None, new);
        })
    };
    assert!(give(hears("one", 1)).is_empty());
    assert_eq!(give(hears("two", 10)), [1]);
    let stun = Passive {
        buff: stunning(),
        ..pays("", &[])
    };
    assert_eq!(give(stun), [1, 2, 10, 20]);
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

/// Entity.OnFinish pushes the killer as the main target, a plain reference. A source with a UID is gone
/// with its object, and what a node still holds of a unit stays until the outermost layer ends.
#[test]
fn a_unit_that_is_recycled_within_a_layer_stays_for_plain_references() {
    let (mut b, _, rangers) = neighbours();
    let own = ObjectPtr::new(&b, rangers);
    b.within(
        |top| (top.source, top.main_target) = (Some(own), Some(rangers)),
        |b| {
            b.finish_me(rangers, Reason::Withdraw);
            let snapshot = b.snapshot();
            assert_eq!(
                (snapshot.source, snapshot.main_target),
                (None, Some(rangers))
            );
            assert!(b.any_unit(rangers).is_some());
        },
    );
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
        b.new_buff(rangers, None, passive("own", OutputDamage, vec![output]));
        b.new_buff(rangers, None, pays("after", &[(AfterOutputDamage, 1)]));
        b.new_buff(croissant, None, pays("target", &[(TakeDamage, 10)]));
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
