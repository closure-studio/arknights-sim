use super::ability_tests::{RANG, input};
use super::buff_tests::{buff, flagged, run_for, struck};
use super::side_tests::{DATA, advance_until, start};
use super::*;
use crate::engine::{Attribute, Buff, Flag, InstanceId, ObjectPtr, Operation as Op};
use crate::entity::DamageType;
use crate::stage::{Module, Operation};

const MATOIMARU: &str = "char_289_gyuki";
const PLUME: &str = "char_192_falco";
#[test]
fn a_separate_trait_gets_no_range_from_the_default_mode() {
    let run = super::ability_tests::load("main_00-01", &[(PLUME, 1, (3, 5), 0)]);
    let op = &run.squad[0];
    let [key] = op.own_trait.as_slice() else {
        panic!("expected one separate trait")
    };
    let (_, data) = op.combat.assigned.iter().find(|(k, _)| k == key).unwrap();
    assert!(
        op.combat.modes[op.combat.default_mode]
            .data
            .range
            .id
            .is_some()
    );
    assert_eq!(data.family, crate::entity::Family::Attack);
    assert_eq!(data.range.id, None);
    assert_eq!(data.range.radius, -1.);
    let key = *key;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().next().is_some());
    let id = operator(&b);
    assert_eq!(
        b.own_trait_ability(id).as_ref(),
        Some(&b.unit(id).parts[key.0])
    );
}

/// The attack of the enemies that hit Matoimaru in 94-p56c battle 3.
const ATK: Fp = Fp::from_raw(2576980377600);

/// Matoimaru as in that battle: E2 L40 without a skill, her module at level 1. Her card is ready a
/// second after she has left. Returns the enemy that is there too.
fn matoimaru(redeployed: bool) -> (BattleController, InstanceId) {
    let mut input = input(&[(MATOIMARU, 1, (3, 5), 0)]);
    let member = &mut input.squad[0];
    (member.phase, member.level) = (2, 40);
    member.module = Some(Module {
        id: "uniequip_002_gyuki".into(),
        level: 1,
    });
    if redeployed {
        let again = Operation {
            stamp: 20f32.to_bits(),
            ..input.operations[0]
        };
        input.operations.push(again);
    }
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.squad[0].panel.set(Attribute::RespawnTime, Fp::from(1));
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() > 0
    });
    let enemy = b.enemies().next().unwrap().0;
    (b, enemy)
}

fn operator(b: &BattleController) -> InstanceId {
    b.operators().next().unwrap().0
}

/// What `act` records, without what other units and the cards do.
fn told(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<String> {
    let from = b.trace().unwrap().len();
    let units: Vec<u32> = b.operators().map(|(id, _)| b.instance_uid(id)).collect();
    act(b);
    let buffs = side_tests::buffs(b);
    let word = |event: &Event| {
        Some(match event {
            Event::Modify {
                applied: 0, reason, ..
            } => format!("cancel {reason}"),
            Event::Modify {
                source,
                target_type: 0,
                amount,
                real,
                ..
            } => {
                let own = units.contains(source);
                let by = if own { "own" } else { "enemy" };
                format!("{by} {amount} {real}")
            }
            Event::Hp { before, after, .. } => format!("hp {before} {after}"),
            Event::BuffOn {
                buff: buff @ 1.., ..
            } => format!("on {}", buffs[buff].1),
            Event::BuffOff { .. } => "off".into(),
            Event::HpZero { .. } => "zero".into(),
            Event::Log {
                log_type: 3, extra, ..
            } => format!("finish {extra}"),
            Event::Card { to, .. } => format!("card {to}"),
            Event::Log {
                log_type: 9, after, ..
            } => format!("cost {}", f32::from_bits(*after)),
            Event::CostMod { delta, .. } => format!("change {delta}"),
            Event::UnitState { to, .. } => format!("state {to}"),
            _ => return None,
        })
    };
    let rows = &b.trace().unwrap()[from..];
    rows.iter().filter_map(|r| word(&r.event)).collect()
}

fn hit(b: &mut BattleController, enemy: InstanceId, target: InstanceId) -> Vec<String> {
    told(b, |b| {
        struck(b, Some(enemy), target, ATK, DamageType::Physical)
    })
}

/// The hits on UID 161 from F848 to F1796 and on UID 321 from F4796 to F5744, which are the same:
/// (before, delta, after) of the damage rows, each of 2078764173120.
const HITS: [(i64, i64, i64); 13] = [
    (18028554766464, -2078764173120, 15949790593344),
    (15949790593344, -2078764173120, 13871026420224),
    (13871026420224, -2078764173120, 11792262247104),
    (11792262247104, -2078764173120, 9713498073984),
    (9713498073984, -2078764173120, 7634733900864),
    (7634733900864, -2078764173120, 5555969727744),
    (5555969727744, -2078764173120, 3477205554624),
    (3477205554624, -2078764173120, 1398441381504),
    // F1480 #1597946-80 and F5428 #2112629.
    (1398441381504, 5812980632540, 7211422014044),
    (7211422014044, -2078764173120, 5132657840924),
    (5132657840924, -2078764173120, 3053893667804),
    (3053893667804, -2078764173120, 975129494684),
    // F1796 #1627479-533 and F5744 #2174741-95.
    (975129494684, -975129494684, 0),
];

#[test]
fn matoimaru_outlives_one_lethal_hit_of_each_deployment_as_captured() {
    let (mut b, enemy) = matoimaru(true);
    for _ in 0..2 {
        advance_until(&mut b, |b| b.operators().count() == 1);
        let id = operator(&b);
        let attack = b.channel(id, super::ability::Channel::Attack).unwrap();
        for (i, (before, delta, after)) in HITS.into_iter().enumerate() {
            if i == 8 {
                // time54 at #1597971.
                b.ability_mut(&attack).cooldown.remaining = Fp::from_raw(3579142144);
            }
            let written = format!("hp {before} {after}");
            let row = format!("enemy 2078764173120 {delta}");
            let expected: Vec<String> = match i {
                8 => vec![
                    HEAL[0].into(),
                    HEAL[1].into(),
                    LOWER.into(),
                    REBORN.into(),
                    "off".into(),
                    written,
                    row,
                ],
                12 => [
                    "zero", "state 6", "state -1", "off", "off", "finish 2", "card 3", &written,
                    &row,
                ]
                .map(Into::into)
                .into(),
                _ => vec![written, row],
            };
            assert_eq!(hit(&mut b, enemy, id), expected, "hit {i}");
            if i == 8 {
                let unit = b.unit(id);
                let ability = b.ability(&attack);
                assert_eq!(unit.max_hp().raw_value(), 7211422014044);
                assert_eq!(unit.get(Attribute::AttackSpeed), Fp::from(130));
                assert_eq!(ability.cooldown.period.raw_value(), 4955731495);
                assert_eq!(ability.cooldown.remaining.raw_value(), 2753186265);
            }
        }
    }
}

#[test]
fn an_undeadable_unit_keeps_the_buff_for_a_later_attempt() {
    let (mut b, enemy) = matoimaru(false);
    let id = operator(&b);
    let flag = b.add_buff(id, None, flagged("kept", Flag::Undeadable));
    b.unit_mut(id).hp = Fp::from(5);
    let written = format!("hp {} {}", 5i64 << 32, 1i64 << 32);
    let row = |real: i64| format!("enemy 2078764173120 {}", real << 32);
    assert_eq!(hit(&mut b, enemy, id), [written, row(-4)]);
    assert_eq!(hit(&mut b, enemy, id), [row(0)]);
    b.remove_buff(flag.unwrap().unwrap());
    assert_eq!(hit(&mut b, enemy, id).len(), 7);
    assert_eq!(b.unit(id).hp.raw_value(), 7211422014044);
}

/// The heal skips the events of ApplyModifier (27AA080-90), one of which cancels others.
#[test]
fn heal_free_does_not_cancel_the_heal_of_the_attempt() {
    let (mut b, enemy) = matoimaru(false);
    let id = operator(&b);
    b.add_buff(id, None, flagged("free", Flag::HealFree))
        .unwrap();
    b.unit_mut(id).hp = Fp::from(5);
    let rows = hit(&mut b, enemy, id);
    assert_eq!(rows[..2], HEAL);
    assert!(
        !rows.iter().any(|row| row.starts_with("cancel")),
        "{rows:?}"
    );
    assert_eq!(b.unit(id).hp.raw_value(), 7211422014044);
    let other =
        |b: &mut BattleController| told(b, |b| struck(b, None, id, Fp::from(1), DamageType::Heal));
    assert_eq!(other(&mut b).last().unwrap(), "cancel 0");
}

const HEAL: [&str; 2] = [
    "hp 4294967296 18028554766464",
    "own 18028554766464 18024259799168",
];
const LOWER: &str = "hp 18028554766464 7211422014044";
const REBORN: &str = "on gyuki_e_muso[reborn_effect]";

fn second(buff: Buff) -> Buff {
    Buff {
        lifetime: Some(Fp::from(1)),
        ..buff
    }
}

/// Matoimaru with a buff of a second whose end leaves her HP within the tolerance, once
/// [`Unit::hp`] is 50000 raw.
fn swollen(modifiers: &[(Attribute, Op, f32)]) -> (BattleController, InstanceId, BuffId) {
    let (mut b, _) = matoimaru(false);
    let id = operator(&b);
    let modifiers = [&[(Attribute::MaxHp, Op::Multiplier, 99.)], modifiers].concat();
    let larger = second(buff("larger", &modifiers));
    let larger = b.add_buff(id, None, larger).unwrap().unwrap();
    (b, id, larger)
}

/// MarkFinish 274199C marks a buff as finished (2741AAC) only after the update that brings the attempt
/// (2741AA4). So neither sweep of the attempt finishes it (274D540, 276C108), and its later
/// attributes change once the new buff counts (26FF128-58).
#[test]
fn a_buff_whose_end_brings_the_attempt_outlasts_it() {
    let (mut b, id, larger) = swollen(&[(Attribute::AttackSpeed, Op::Addition, 100.)]);
    let attack = b.channel(id, super::ability::Channel::Attack).unwrap();
    b.ability_mut(&attack).cooldown.remaining = Fp::from_raw(1234567891);
    b.unit_mut(id).hp = Fp::from_raw(50000);
    let ability = b.ability(&attack).clone();
    let base = b.unit(id).get(Attribute::BaseAttackTime);
    let after = |speeds: &[i32]| {
        let mut ability = ability.clone();
        for &speed in speeds {
            ability
                .cooldown
                .retime(base / (Fp::from(speed) / Fp::from(100)));
        }
        ability.cooldown.remaining
    };
    let (native, other) = (after(&[230, 130]), after(&[100, 130]));
    assert_ne!(native, other);
    let rows = told(&mut b, |b| assert!(b.remove_buff(larger)));
    // The write that brings the attempt returns last.
    let write = "hp 50000 7211422014044";
    let expected = ["off", HEAL[0], HEAL[1], LOWER, REBORN, "off", write];
    assert_eq!(rows, expected);
    assert_eq!(b.ability(&attack).cooldown.remaining, native);
    assert!(b.unit(id).buffs.has_ended());
    assert!(told(&mut b, |b| b.finish_buffs(id)).is_empty());
    assert!(!b.unit(id).buffs.has_ended());
}

/// NewBuff returns, which is the last row of its buff, once all that its start brings about is over.
#[test]
fn the_row_of_a_buff_whose_start_brings_the_attempt_comes_last() {
    let (mut b, _) = matoimaru(false);
    let id = operator(&b);
    // A quarter of them is left, which is a change beyond the tolerance.
    b.unit_mut(id).hp = Fp::from_raw(80000);
    let lower = buff("lower", &[(Attribute::MaxHp, Op::Multiplier, -0.9)]);
    let rows = told(&mut b, |b| {
        b.add_buff(id, None, lower).unwrap();
    });
    let kinds = rows[..3].iter().map(|row| row.split(' ').next().unwrap());
    assert_eq!(kinds.collect::<Vec<_>>(), ["hp", "own", "hp"]);
    assert!(rows[0].starts_with("hp 4294967296 "), "{rows:?}");
    let write = format!("hp 80000 {}", b.unit(id).hp.raw_value());
    assert_eq!(rows[3..], [REBORN, "off", &write, "on lower"]);
}

/// The end of a buff can set the HP to zero too, here within the first pass of the container: the pass
/// goes on with the buff after it, and none ends twice.
#[test]
fn an_attempt_within_the_walk_over_the_buffs_skips_and_doubles_none() {
    let (mut b, _) = matoimaru(false);
    let id = operator(&b);
    let larger = buff("larger", &[(Attribute::MaxHp, Op::Multiplier, 99.)]);
    let first = b.add_buff(id, None, second(larger)).unwrap().unwrap();
    let last = b
        .add_buff(id, None, second(buff("last", &[])))
        .unwrap()
        .unwrap();
    // Beyond the tolerance now, and within it at the former maximum.
    b.unit_mut(id).hp = Fp::from_raw(50000);
    let from = b.trace().unwrap().len();
    run_for(&mut b, 32);
    let on = |r: &Record| matches!(r.event, Event::BuffOn { buff: 1.., .. });
    let off = |r: &Record| match r.event {
        Event::BuffOff { buff, .. } => Some((r.frame, buff)),
        _ => None,
    };
    let rows = &b.trace().unwrap()[from..];
    let ends: Vec<_> = rows.iter().filter_map(off).collect();
    let [larger, taken, other] = ends[..] else {
        panic!("{ends:?}")
    };
    assert_eq!(rows.iter().filter(|r| on(r)).count(), 1);
    assert!(larger.0 == taken.0 && taken.0 == other.0, "{ends:?}");
    assert!(taken.1 < larger.1 && larger.1 < other.1, "{ends:?}");
    assert!(!rows.iter().any(|r| matches!(r.event, Event::HpZero { .. })));
    assert!(!b.remove_buff(first) && !b.remove_buff(last));
    assert_eq!(b.unit(id).hp.raw_value(), 7211422014044);
}

/// ModifyCost 26D45A8 asks whether the battle is going on before it asks the source, whose
/// OnOutputModifier comes even for a change of zero, which reaches no SetCost (26ED310-31C).
#[test]
fn a_change_of_zero_only_asks_the_source_and_none_does_after_the_end() {
    let (base, _) = matoimaru(false);
    let id = operator(&base);
    let change = |ended: bool, delta| {
        let mut b = base.clone();
        if ended {
            b.modify_life_point(None, -i32::MAX, crate::engine::PlayerSide::Default, false);
        }
        let over = b.add_buff(id, None, buff("over", &[])).unwrap().unwrap();
        assert!(b.remove_buff(over));
        let rows = told(&mut b, |b| b.modify_cost(Some(id), delta));
        // Whether the buff that has ended still waits for the next event of its unit.
        (rows, b.unit(id).buffs.has_ended())
    };
    let cost = base.game().unwrap().cost();
    assert_eq!(change(false, 0), (vec!["change 0".into()], false));
    let expected = vec!["change -1".into(), format!("cost {}", cost - 1)];
    assert_eq!(change(false, -1), (expected, false));
    for delta in [0, -1] {
        assert_eq!(change(true, delta), (vec![format!("change {delta}")], true));
    }
}

/// 93-p56b battle 1, #516529-61: the reward comes when the state machine has stopped and before the
/// rows of the hit. The other rows are the hit of #483812 and the kill of Rangers at #484841.
#[test]
fn only_a_kill_of_plume_brings_cost_after_the_end_of_the_enemy() {
    let mut input = input(&[(PLUME, 1, (3, 5), 0), (RANG, 2, (4, 5), 0)]);
    (input.squad[0].phase, input.squad[0].level) = (1, 55);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = 40;
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 2 && b.enemies().count() > 0
    });
    let units: Vec<_> = b.operators().map(|(id, _)| id).collect();
    let enemy = b.enemies().next().unwrap().0;
    // As an ability does, whose owner is on top of the sources.
    let strike = |b: &mut BattleController, source: Option<InstanceId>, atk| {
        let top = source.map(|id| ObjectPtr::new(b, id));
        told(b, |b| {
            b.within(
                |layer| layer.source = top,
                |b| struck(b, source, enemy, Fp::from(atk), DamageType::Physical),
            );
        })
    };
    assert_eq!(strike(&mut b, Some(units[0]), 1).len(), 2);
    let cost = b.game().unwrap().cost();
    for source in [Some(units[1]), None] {
        let rows = strike(&mut b.clone(), source, 9999);
        assert!(!rows.iter().any(|row| row.starts_with("c")), "{rows:?}");
    }
    // The frame goes on after the end of the battle, and a kill in it still settles.
    let mut lost = b.clone();
    lost.modify_life_point(None, -i32::MAX, crate::engine::PlayerSide::Default, false);
    let rows = strike(&mut lost, Some(units[0]), 9999);
    let expected = ["zero", "state 5", "state -1", "change 1", "finish 2"];
    assert_eq!(rows[..5], expected);
    assert!(
        rows.len() == 7 && rows[5].starts_with("hp") && rows[6].starts_with("own"),
        "{rows:?}"
    );
    assert_eq!(lost.game().unwrap().cost(), cost);

    let rows = strike(&mut b, Some(units[0]), 9999);
    let expected = [
        "zero".into(),
        "state 5".into(),
        "state -1".into(),
        "change 1".into(),
        format!("cost {}", cost + 1),
        "finish 2".into(),
    ];
    assert_eq!(rows[..6], expected);
    assert!(
        rows.len() == 8 && rows[6].starts_with("hp") && rows[7].starts_with("own"),
        "{rows:?}"
    );
}
