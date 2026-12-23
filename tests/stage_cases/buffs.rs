//! Buffs on units in fights, on edited data through the production loader.
use crate::common::{ID, PREFABS, replay};
use crate::slots::{DEMON, NCBOW, SPOT, arena, attack_time, input};
use crate::stun::{BLOCKER, ENEMY, OPERATOR, assert_log, find, stunning};
use arknights_sim::engine::{Attribute, BattleController, Buff, Fp, Modifier, Operation};
use arknights_sim::stage::{GameData, Run};
use arknights_sim::trace::Event;
use serde_json::json;
use std::sync::Arc;

fn begin(data: &GameData) -> BattleController {
    let run = Run::load(data, ID, &PREFABS, &input(&[BLOCKER])).unwrap();
    replay::recorded(Arc::new(run), 0)
}

fn adding(key: &str, attribute: Attribute, value: f32) -> Buff {
    Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![Modifier {
            attribute,
            operation: Operation::Addition,
            value: Fp::from_float(value),
        }],
        flags: vec![],
    }
}

#[test]
fn a_running_cast_keeps_its_event_and_end_when_the_attack_speed_changes() {
    let (_root, data) = arena(NCBOW, |_| {});
    // Spot casts at F90: event +16, damage +17 and end +33, a clip of 1.1 s, as 55-a battle 3
    // (#775363) has them. Without a change the next cast comes at F127.
    let cast = [(90, "1>2"), (90, "cast"), (106, "event"), (107, "damage")];
    // In the wind-up and after the hit.
    for on in [95, 110] {
        let mut b = begin(&data);
        replay::advance_to(&mut b, on);
        let id = find(&b, OPERATOR);
        let fast = adding("fast", Attribute::AttackSpeed, 100.);
        b.add_buff(id, None, fast).unwrap();
        replay::advance_to(&mut b, 123);
        let next = [(123, "cast"), (123, "end 0")];
        assert_log(&b, OPERATOR, 90, &[&cast[..], &next].concat());
        replay::advance_to(&mut b, 141);
        // The cooldown is over by then, and the next cast lasts 0.6 s, which are 18 ticks.
        let log: Vec<_> = b.trace().unwrap().iter().collect();
        let casts = log.iter().filter_map(|r| match r.event {
            Event::Cast {
                uid: OPERATOR,
                cooldown,
                ..
            } if r.frame >= 90 => Some((r.frame, cooldown)),
            _ => None,
        });
        let casts: Vec<_> = casts.take(2).collect();
        assert_eq!(casts, [(90, 5_153_960_960), (123, 2_576_980_480)], "{on}");
        let ends = log.iter().filter_map(|r| match r.event {
            Event::CastEnd {
                uid: OPERATOR,
                reason: 0,
                ..
            } => Some(r.frame),
            _ => None,
        });
        assert_eq!(ends.collect::<Vec<_>>(), [123, 141], "{on}");
    }
}

#[test]
fn a_unit_is_stunned_until_the_last_of_its_stuns_ends() {
    let (_root, data) = arena(NCBOW, |_| {});
    let seconds = |n| Some(Fp::from(n));
    for keys in [["short", "long"], ["long", "short"]] {
        let mut b = begin(&data);
        replay::advance_to(&mut b, 99);
        let id = find(&b, OPERATOR);
        for key in keys {
            let lifetime = seconds(if key == "short" { 1 } else { 2 });
            b.add_buff(id, None, stunning(key, lifetime)).unwrap();
        }
        // 2 s are 61 updates, F100 to F160, and leave the last state poll stunned.
        replay::advance_to(&mut b, 160);
        let stunned = [(100, "end 1"), (100, "2>5"), (100, "free all")];
        assert_log(&b, OPERATOR, 91, &stunned);
        replay::advance_to(&mut b, 161);
        assert_log(&b, OPERATOR, 161, &[(161, "5>1"), (161, "block")]);
    }
}

#[test]
fn an_attack_time_that_cuts_a_clip_before_its_event_is_refused() {
    // At speed 600 three ticks for 0.6 s are enough and two for 0.4 s are not, as at load.
    let (_root, data) = arena(DEMON, |enemy| {
        attack_time(0.6)(enemy);
        for (name, value) in [("baseAttackTime", 0.6), ("attackSpeed", 600.)] {
            enemy["attributes"][name] = json!({ "m_defined": true, "m_value": value });
        }
    });
    let run = Run::load(&data, ID, &PREFABS, &input(&[(SPOT, 1, (1, 1), 2)])).unwrap();
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 20);
    let id = find(&b, ENEMY);
    let time = |key, value| adding(key, Attribute::BaseAttackTime, value);
    let mut plain = b.clone();
    let refused = |b: &mut BattleController| {
        let error = b.add_buff(id, None, time("short", -0.2)).unwrap_err();
        assert_eq!((error.key.as_str(), error.field), ("short", "modifiers"));
    };
    refused(&mut b);
    // The operator has no such animation.
    let operator = find(&b, OPERATOR);
    let mut other = b.clone();
    other.add_buff(operator, None, time("short", -0.9)).unwrap();
    for battle in [&mut b, &mut plain] {
        replay::advance_to(battle, 60);
    }
    assert_eq!(b.trace(), plain.trace());
    // With a longer time the sum is long enough, but the other buff can end first.
    b.add_buff(id, None, time("long", 0.4)).unwrap();
    refused(&mut b);
    b.add_buff(id, None, adding("atk", Attribute::Atk, 1.))
        .unwrap();
}
