//! What a buff does with the time of an update: its triggers come before its end.
use super::BattleController;
use super::buff_tests::{buff, flagged, run_for};
use super::event_tests::{costs, pays};
use super::node_tests::{cost, finish_buff, learn, with};
use super::talent_tests::{edited_neighbours, neighbours, passive};
use crate::engine::{
    Arg, Blackboard, BlackboardValue, Buff, BuffEvent, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId,
    Listener, UnitEvent,
};
use crate::entity::{AbilityBuff, Attribute, LifeType, Operation, Trigger};
use crate::trace::Event;
use std::sync::Arc;

use BuffEvent::{
    BuffDisable, BuffEnable, BuffFinish, BuffLateEnable, BuffStart, BuffTrigger,
    OtherBuffLateEnable, OtherBuffStart,
};

/// So many updates.
fn steps(count: i32) -> Fp {
    FIXED_DELTA_TIME_FP * Fp::from(count)
}

/// Every three updates without a limit, for the first time after a whole interval.
const EACH_THIRD: fn() -> Trigger = || Trigger {
    count: -1,
    interval: steps(3),
    first: Fp::from(-1),
    waits: true,
};

/// It pays 1 for a trigger and 2 for its finish.
fn triggering(trigger: Trigger) -> AbilityBuff {
    let mut buff = pays("own", &[(BuffTrigger, 1), (BuffFinish, 2)]);
    buff.edit().trigger = Some(trigger);
    buff
}

/// What each of the next updates pays, by its number from 1 on.
fn paid(b: &mut BattleController, updates: u32) -> Vec<(u32, i32)> {
    let mut paid = Vec::new();
    for update in 1..=updates {
        let costs = costs(b, |b| run_for(b, 1));
        paid.extend(costs.into_iter().map(|cost| (update, cost)));
    }
    paid
}

/// The updates of the first ten in which `given` triggers.
fn updates(base: &(BattleController, InstanceId, InstanceId), given: &AbilityBuff) -> Vec<u32> {
    let (mut b, _, rangers) = base.clone();
    b.put(rangers, None, given.clone());
    let paid = paid(&mut b, 10).into_iter();
    let triggers = paid.map(|(update, cost)| {
        assert_eq!(cost, 1);
        update
    });
    triggers.collect()
}

/// 273F8EC-273FA40 and PeriodicTimer.Reset 3E6EBD4: without `waitFirstTriggerInterval` the first update is
/// ready, and what it takes counts for the next interval (3E6F36C). Once no buff could trigger at all.
#[test]
fn last_trigger_publishes_false_before_actions() {
    use super::node_tests::{run, shipped_act};
    let check = shipped_act("c2e_cold", "CheckTriggerable");
    let (base, _, id) = neighbours();
    for count in [-1, 0, 1, 2] {
        let mut b = base.clone();
        let mut given = with(
            buff("trigger", &[]),
            &[(BuffTrigger, vec![check.clone(), cost(1)])],
        );
        given.edit().trigger = Some(Trigger {
            count,
            interval: steps(1),
            first: steps(1),
            waits: true,
        });
        let f = b.bring(id, None, given).unwrap();
        assert_eq!(
            run(&mut b, id, f.uid, std::slice::from_ref(&check)),
            count > 0
        );
        let mut fork = b.clone();
        let paid = costs(&mut fork, |b| b.trigger_buff(f));
        assert_eq!(paid.len(), usize::from(count > 1));
        assert_eq!(
            run(&mut fork, id, f.uid, std::slice::from_ref(&check)),
            count > 1
        );
        assert_eq!(
            run(&mut b, id, f.uid, std::slice::from_ref(&check)),
            count > 0
        );
    }
}

#[test]
fn a_buff_triggers_after_its_first_interval_and_then_by_its_interval() {
    let base = neighbours();
    for (what, trigger, expected) in [
        ("waits", EACH_THIRD(), &[3, 6, 9][..]),
        (
            "is ready at once",
            Trigger {
                waits: false,
                ..EACH_THIRD()
            },
            &[1, 3, 6, 9],
        ),
        (
            "has a first interval, which wins over the wait",
            Trigger {
                first: steps(2),
                ..EACH_THIRD()
            },
            &[2, 5, 8],
        ),
        (
            "has none of zero either (GE)",
            Trigger {
                first: Fp::from(0),
                ..EACH_THIRD()
            },
            &[1, 3, 6, 9],
        ),
        (
            "has a first interval above the interval (3E6EF74)",
            Trigger {
                first: steps(8),
                ..EACH_THIRD()
            },
            &[3, 6, 9],
        ),
        (
            "is limited",
            Trigger {
                count: 2,
                ..EACH_THIRD()
            },
            &[3, 6],
        ),
        (
            "has no triggers left from the start",
            Trigger {
                count: 0,
                ..EACH_THIRD()
            },
            &[],
        ),
        (
            "has no interval (3E6E8EC)",
            Trigger {
                interval: Fp::from(0),
                waits: false,
                ..EACH_THIRD()
            },
            &[],
        ),
        (
            "is due twice in an update, but triggers once",
            Trigger {
                interval: steps(1) / Fp::from(2),
                ..EACH_THIRD()
            },
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        ),
    ] {
        assert_eq!(updates(&base, &triggering(trigger)), expected, "{what}");
    }
    // `triggerLifeType` IMMEDIATELY.
    assert!(updates(&base, &pays("own", &[(BuffTrigger, 1)])).is_empty());
}

/// 273F948, 273F974 and 273F9DC read the board of the buff before its data, and only for a buff with a
/// periodic trigger.
#[test]
fn the_board_has_the_interval_the_count_and_the_first_interval_of_a_trigger() {
    let base = neighbours();
    let mut given = triggering(EACH_THIRD());
    for (entry, value, expected) in [
        ("interval", 1. / 15., &[2, 4, 6, 8, 10][..]),
        ("first_trigger_interval", 1. / 30., &[1, 4, 7, 10]),
        // TryGetInt 4352404 rounds down.
        ("trig_cnt", 2.9, &[1, 4]),
    ] {
        if entry == "first_trigger_interval" {
            given.board = Arc::default();
        }
        let mut board = Blackboard::clone(&given.board);
        board.put(entry, BlackboardValue::Number(value));
        given.board = board.into();
        let (mut b, _, id) = base.clone();
        let uid = b.put(id, None, given.clone());
        let state = b.unit(id).buffs.state(uid).unwrap();
        let period = if entry == "interval" {
            Fp::from_float(value)
        } else {
            steps(3)
        };
        assert_eq!(state.trigger_interval(), period, "{entry}");
        assert_eq!(updates(&base, &given), expected, "{entry}");
    }
    given.edit().trigger = None;
    assert!(updates(&base, &given).is_empty());
}

/// 274478C-274485C: one update triggers a buff and then ends it. The time that is left is over without a
/// tolerance, while a trigger has one, so a raw more lasts another update and triggers no later.
#[test]
fn a_buff_triggers_before_the_same_update_ends_it() {
    let (base, _, rangers) = neighbours();
    for (more, expected) in [(0, [(3, 1), (3, 2)]), (1, [(3, 1), (4, 2)])] {
        let mut given = triggering(EACH_THIRD());
        let data = given.edit();
        (data.life, data.lifetime) = (LifeType::Limited, steps(3) + Fp::from_raw(more));
        let mut b = base.clone();
        b.put(rangers, None, given);
        assert_eq!(paid(&mut b, 6), expected, "{more}");
    }
}

/// A trigger can end its own buff, whose finish the event of the next node brings (27A9F3C). The nodes go on,
/// and the end of its time in the same update adds nothing (2741A2C). A request has its row before it is heard.
#[test]
fn a_trigger_can_end_its_buff() {
    let (mut b, _, rangers) = neighbours();
    let lists = [
        (BuffTrigger, vec![cost(1), finish_buff(), cost(3)]),
        (BuffFinish, vec![cost(2)]),
    ];
    let mut given = with(buff("own", &[]), &lists).lasts(0.1);
    given.edit().lifetime = steps(3);
    given.edit().trigger = Some(EACH_THIRD());
    b.put(rangers, None, given);
    assert_eq!(paid(&mut b, 8), [(3, 1), (3, 3), (3, 2)]);
}

/// 2744734 and 27447C0: a buff that waits for another one of its group does not trigger, and its timer
/// stands still. Its lifetime runs all the same.
#[test]
fn a_buff_that_does_not_act_keeps_its_timer_and_loses_its_time() {
    let (mut b, _, rangers) = neighbours();
    let mut given = triggering(EACH_THIRD());
    let data = given.edit();
    (data.life, data.lifetime) = (LifeType::Limited, steps(12));
    (data.alone, data.priority) = (false, Some(1));
    b.put(rangers, None, given);
    assert_eq!(paid(&mut b, 4), [(3, 1)]);
    let mut other = pays("other", &[]);
    let data = other.edit();
    (data.alone, data.priority) = (false, Some(2));
    data.named = Some("own".into());
    b.put(rangers, None, other);
    assert_eq!(paid(&mut b, 4), []);
    assert!(b.remove_buff_by_key(rangers, "other"));
    // The fifth one of its own, and the twelfth since its start.
    assert_eq!(paid(&mut b, 6), [(2, 1), (4, 2)]);
}

/// 27446F8: what a status takes off its time is also what its timer takes.
#[test]
fn resistance_shortens_the_interval_of_a_status_as_well() {
    let (mut b, _, rangers) = neighbours();
    let unit = b.unit_mut(rangers);
    unit.overwrite(Attribute::OneMinusStatusResistance, Fp::from_float(0.5));
    let trigger = Trigger {
        interval: steps(6),
        ..EACH_THIRD()
    };
    let mut plain = triggering(trigger.clone());
    b.put(rangers, None, plain.clone());
    assert_eq!(paid(&mut b.clone(), 7), [(6, 1)]);
    plain = plain.like(flagged("own", Flag::Stunned));
    plain.edit().trigger = Some(trigger);
    b.put(rangers, None, plain);
    assert_eq!(paid(&mut b, 7), [(3, 1), (6, 1), (6, 1)]);
}

/// 27418A8-27418D0: its nodes, then whoever listens to its owner, and only then the count.
#[test]
fn the_owner_hears_of_a_trigger_after_its_nodes() {
    let (mut b, _, rangers) = neighbours();
    let listener: Listener = Arc::new(move |b, (unit, given)| {
        assert_eq!(unit, Some(rangers));
        assert!(matches!(given, Arg::Buff(own) if own.target == rangers));
        b.modify_cost(None, 5);
    });
    let own = &mut b.unit_mut(rangers).events;
    own.listen(UnitEvent::BuffTrigger, false, &listener);
    b.put(
        rangers,
        None,
        triggering(Trigger {
            count: 1,
            ..EACH_THIRD()
        }),
    );
    assert_eq!(paid(&mut b, 7), [(3, 1), (3, 5)]);
}

/// 274D6F8 and 27446E0: the buffs of a talent come before their unit is on the field, so that they start
/// with its first update, one after the other. One without a lifetime is over only then. Loading refused
/// nodes for the start of such a buff.
#[test]
fn a_buff_of_a_talent_starts_in_the_first_update_of_its_unit() {
    let mut over = pays("over", &[(BuffStart, 3), (BuffFinish, 4)]);
    over.edit().life = LifeType::Immediately;
    let passives = vec![
        pays("first", &[(BuffStart, 1), (OtherBuffStart, 10)]),
        pays("second", &[(BuffStart, 2)]),
        over,
    ];
    let (b, ..) = edited_neighbours(|run| {
        learn(run);
        let op = &mut run.squad[1];
        let talent = op.combat.passive_talent(None, true, passives);
        op.talents.push(talent);
    });
    let buffs = super::side_tests::buffs(&b);
    let rows = b.trace().unwrap().iter();
    let rows = rows.filter_map(|r| {
        let row = match &r.event {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } => buffs[buff].1.to_owned(),
            Event::BuffOff { .. } => "off".to_owned(),
            Event::CostMod { delta, .. } => delta.to_string(),
            _ => return None,
        };
        (r.frame >= 690).then_some((r.frame, row))
    });
    // With the cost of the deployment and the aura of the other one, whose start the first one hears.
    let expected = [
        (690, "first"),
        (690, "second"),
        (690, "over"),
        (690, "-7"),
        (690, "10"),
        (690, "moeshd_t_1[aura]"),
        (691, "1"),
        (691, "2"),
        (691, "10"),
        (691, "3"),
        // Nothing has marked it yet (2767C8C).
        (691, "10"),
        (691, "off"),
        (691, "4"),
    ];
    let expected = expected.map(|(frame, row)| (frame, row.to_owned()));
    assert_eq!(rows.collect::<Vec<_>>(), expected);
}

/// 2744700-28 and 273E670-AC: with `isStunnable` a buff finds in its own update that its unit is stunned,
/// or no longer is. It stops acting meanwhile, but its time goes on. Loading refused the field.
#[test]
fn a_stun_stops_a_stunnable_buff_but_not_its_time() {
    let (base, _, rangers) = neighbours();
    let modifiers = [(Attribute::Atk, Operation::Addition, 10.)];
    let events = [(BuffEnable, 1), (BuffDisable, 2), (BuffFinish, 3)];
    let own = pays("own", &events).like(buff("own", &modifiers));
    for (stunnable, expected) in [
        // The stun leaves after it in the third update, so that it acts again in the fourth.
        (true, vec![(1, 2), (4, 1), (6, 2), (6, 3)]),
        (false, vec![(6, 2), (6, 3)]),
    ] {
        let mut b = base.clone();
        let mut own = own.clone().lasts(5.5 / 30.);
        own.edit().stoppers = u64::from(stunnable) * Flag::Stunned.bit();
        let plain = b.unit(rangers).atk();
        assert_eq!(costs(&mut b, |b| _ = b.put(rangers, None, own)), [1]);
        let stun = Buff {
            lifetime: Some(steps(3)),
            ..flagged("stun", Flag::Stunned)
        };
        b.add_buff(rangers, None, stun).unwrap();
        // Nothing asks before the update.
        assert_eq!(b.unit(rangers).atk(), plain + Fp::from(10));
        let mut stopped = b.clone();
        run_for(&mut stopped, 1);
        let adds = Fp::from(if stunnable { 0 } else { 10 });
        assert_eq!(stopped.unit(rangers).atk(), plain + adds);
        assert_eq!(paid(&mut b, 7), expected);
    }
}

/// 2759E30-F58 and 2744B54: the second pass of an update tells each buff that it has come to act, and
/// then the others, also of one that has come in the first pass. No update had a second pass.
#[test]
fn a_buff_and_then_the_others_hear_late_that_it_acts() {
    let (mut b, _, rangers) = neighbours();
    run_for(&mut b, 1);
    let events = [(BuffLateEnable, 1), (OtherBuffLateEnable, 10)];
    let first = b.put(rangers, None, pays("first", &events));
    let next = passive("next", BuffLateEnable, vec![cost(2)]);
    let listener: Listener = Arc::new(move |b, _| _ = b.new_buff(rangers, None, &next, None));
    let mut brings = triggering(Trigger {
        count: 1,
        ..EACH_THIRD()
    });
    brings.edit().template = pays("own", &[]).data.template.clone();
    b.put(rangers, None, brings);
    let own = &mut b.unit_mut(rangers).events;
    own.listen(UnitEvent::BuffTrigger, false, &listener);
    // `first` hears of itself, of "own" and in the third update of "next".
    assert_eq!(paid(&mut b, 5), [(1, 1), (1, 10), (3, 2), (3, 10)]);

    // One that does not act by then is told only once it does.
    let mut high = pays("high", &[(BuffLateEnable, 4)]);
    high.edit().alone = false;
    high.edit().named = Some("group".into());
    let mut low = high.clone().like(buff("low", &[]));
    low.edit().template = pays("low", &[(BuffLateEnable, 5)]).data.template.clone();
    low.edit().alone = false;
    low.edit().named = Some("group".into());
    high.edit().priority = Some(1);
    b.end_buff(rangers, first);
    b.put(rangers, None, low);
    let high = b.put(rangers, None, high);
    assert_eq!(paid(&mut b, 2), [(1, 4)]);
    b.end_buff(rangers, high);
    assert_eq!(paid(&mut b, 2), [(1, 5)]);
}
