use super::ability_tests::{SPOT, load};
use super::buff_service_tests::alone;
use super::flag_tests::masked;
use super::push_tests::{push, put};
use super::recovery_tests::{gains, hurt};
use super::side_tests::{advance_until, start};
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::{
    Attribute, AttributeModifier, Buff, EnemyState, Flag, InstanceId, Modifier, ObjectPtr,
    Operation, TickEvent,
};
use crate::entity::{Character, DamageType, Masks};
use crate::math::nds;
use crate::stage::map::MotionMode;
use Attribute::*;
use Operation::*;

pub(super) fn buff(key: &str, modifiers: &[(Attribute, Operation, f32)]) -> Buff {
    let modifiers = modifiers.iter();
    Buff {
        key: key.into(),
        lifetime: None,
        modifiers: modifiers
            .map(|&(attribute, operation, value)| AttributeModifier {
                attribute,
                operation,
                value: Fp::from_float(value),
            })
            .collect(),
        flags: vec![],
    }
}

pub(super) fn struck(
    b: &mut BattleController,
    source: Option<InstanceId>,
    id: InstanceId,
    atk: Fp,
    damage: DamageType,
) {
    strike(b, source, id, &AttackInfo::new(atk, damage, Fp::from(1)));
}

pub(super) fn strike(
    b: &mut BattleController,
    source: Option<InstanceId>,
    id: InstanceId,
    info: &AttackInfo,
) -> bool {
    let value = b.unit(id).calculate(info, None);
    let source = source.map(|id| ObjectPtr::new(b, id));
    let target = ObjectPtr::new(b, id);
    let mut modifier = match info.damage {
        Some(DamageType::Heal) => Modifier::heal(value, source, target),
        _ => Modifier::damage(value, info, source, target),
    };
    b.apply_modifier(id, &mut modifier, false)
}

pub(super) fn stunning() -> Buff {
    flagged("stun", Flag::Stunned)
}

pub(super) fn flagged(key: &str, flag: Flag) -> Buff {
    Buff {
        flags: vec![flag],
        ..buff(key, &[])
    }
}

fn lasting(seconds: f32, buff: Buff) -> Buff {
    Buff {
        lifetime: Some(Fp::from_float(seconds)),
        ..buff
    }
}

fn add(b: &mut BattleController, id: InstanceId, buff: Buff) -> BuffId {
    b.add_buff(id, None, buff).unwrap().unwrap()
}

pub(super) fn run_for(b: &mut BattleController, ticks: u32) {
    for _ in 0..ticks {
        b.on_tick(|_, _| {});
    }
}

fn raw(b: &BattleController, id: InstanceId, attribute: Attribute) -> i64 {
    b.unit(id).get(attribute).raw_value()
}

pub(super) fn keys(b: &BattleController, id: InstanceId) -> Vec<&str> {
    b.unit(id)
        .buffs
        .iter()
        .map(|buff| buff.data.key.as_str())
        .collect()
}

const ONE: i64 = 1 << 32;

fn healing(base: Fp) -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    run.squad[0].panel.set(Attribute::BaseAttackTime, base);
    let mut b = start(run);
    b.on_tick(|_, _| {});
    let (id, _) = b.operators().next().unwrap();
    assert!(b.switch_mode(id, 1).unwrap());
    b.unit_mut(id).hp = Fp::from(500);
    advance_until(&mut b, |b| b.part(id, 1).cast.active);
    (b, id)
}

fn cooldown(b: &BattleController, id: InstanceId, ability: usize) -> i64 {
    b.part(id, ability).cooldown.remaining.raw_value()
}

fn events(b: &BattleController) -> impl Iterator<Item = &Event> {
    super::side_tests::events(b)
}

fn damage(b: &BattleController) -> Vec<(i64, i64, i64)> {
    let mut hp = (0, 0);
    let rows = events(b).filter_map(|e| match *e {
        Event::Hp { before, after, .. } => {
            hp = (before, after);
            None
        }
        Event::Modify {
            target_type: 0,
            real,
            ..
        } => {
            let (before, after) = std::mem::take(&mut hp);
            Some((before, real, after))
        }
        _ => None,
    });
    rows.collect()
}

fn deadly(b: &BattleController) -> bool {
    let mut events = events(b);
    events.any(|e| matches!(e, Event::HpZero { .. } | Event::Modify { applied: 0, .. }))
}

fn slow_down(b: &mut BattleController, id: InstanceId) {
    let base = 2. - Fp::from_raw(raw(b, id, Attribute::HpRecovery)).as_float();
    add(b, id, buff("base", &[(HpRecovery, Addition, base)]));
    add(b, id, buff("slow", &[(HpRecovery, Addition, -1.)]));
}

fn speed_up(b: &mut BattleController, id: InstanceId) {
    let before = b.unit(id).hp;
    assert!(b.remove_buff_by_key(id, "slow"));
    assert_eq!(b.unit(id).hp, before);
}

fn paid<const N: usize>(b: &BattleController, from: usize, ids: [InstanceId; N]) -> [usize; N] {
    let payers = payers(b, from);
    let uids = ids.map(|id| b.instance_uid(id));
    uids.map(|uid| payers.iter().filter(|&&own| own == uid).count())
}

fn struck_rows(uid: u32, before: i64, amount: i64, real: i64, cancel: Option<i32>) -> Vec<Event> {
    let write = Event::Hp {
        uid,
        before,
        after: before + real,
    };
    let end = Event::Modify {
        uid,
        source: 0,
        target_type: 0,
        damage_type: DamageType::Physical as i32,
        amount,
        real,
        applied: cancel.is_none().into(),
        reason: cancel.unwrap_or(0),
    };
    (real != 0)
        .then_some(write)
        .into_iter()
        .chain([end])
        .collect()
}

fn doubled(b: &BattleController, id: InstanceId, ticks: i32) -> Buff {
    let step = b.delta_play_time_fp();
    Buff {
        lifetime: Some(step * Fp::from(ticks + 1)),
        ..buff("max", &[(MaxHp, Addition, b.unit(id).max_hp().as_float())])
    }
}

pub(super) fn crowd() -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 300, (2, 2), 1)]);
    let enemies = run.enemies.iter_mut().map(|enemy| &mut enemy.panel);
    for panel in enemies.chain([&mut run.squad[0].panel]) {
        panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    run.squad[0].panel.set(Attribute::BlockCnt, Fp::from(3));
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().next().is_some());
    let (spot, _) = b.operators().next().unwrap();
    advance_until(&mut b, |b| b.blocked_by(spot).len() == 3);
    (b, spot)
}

fn acts(b: &BattleController, from: usize, id: InstanceId) -> Vec<(u32, String)> {
    let own = b.instance_uid(id);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| {
        let word = match r.event {
            Event::Cast { uid, .. } if uid == own => "cast".into(),
            Event::Effect { uid, .. } if uid == own => "effect".into(),
            Event::CastEnd { uid, reason, .. } if uid == own => format!("end {reason}"),
            Event::UnitState { uid, from, to } if uid == own => format!("{from}>{to}"),
            _ => return None,
        };
        Some((r.frame, word))
    });
    rows.collect()
}

fn payers(b: &BattleController, from: usize) -> Vec<u32> {
    let mut writes = Vec::new();
    for r in &b.trace().unwrap()[from..] {
        match r.event {
            Event::Hp { uid, before, after } => writes.push((uid, after - before)),
            // Its own write is the last one before its end.
            Event::Modify {
                uid,
                target_type: 0,
                real,
                ..
            } if real != 0 => assert_eq!(writes.pop(), Some((uid, real))),
            _ => {}
        }
    }
    assert!(writes.iter().all(|&(_, by)| by == ONE), "{writes:?}");
    writes.into_iter().map(|(uid, _)| uid).collect()
}
