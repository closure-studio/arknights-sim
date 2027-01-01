//! What a unit has beside its HP: the shield, the HP that it can owe, and the elements with their break.
use super::buff_service_tests::alone;
use super::buff_tests::{buff, flagged, run_for};
use super::lifecycle::Reason;
use super::modifier_tests::{Log, brought, does};
use super::node_tests::{Act, act, consume, learn, refused, run, with};
use super::talent_tests::{edited_neighbours, neighbours, passive};
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::{
    Arg, Attribute, BuffId, CancelReason, Flag, Listener, Modifier, ObjectPtr, Operation,
};
use crate::engine::{FIXED_DELTA_TIME_FP, UnitEvent};
use crate::entity::{BattleSide, BuffData, DamageType, ELEMENTS, Element, ElementBreak, LifeType};
use crate::stage::enemy::extra_ep;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;

fn hears(b: &mut BattleController, who: &str, id: InstanceId, events: &[BuffEvent], log: &Log) {
    for &event in events {
        let (log, name) = (log.clone(), format!("{who}{}", event as u32));
        does(b, id, event, move |_, _| log.say(name.clone()));
    }
    for (event, name) in [
        (UnitEvent::EpBreakStart, "start"),
        (UnitEvent::EpBreakFinish, "finish"),
    ] {
        let (log, name) = (log.clone(), format!("e{who}{name}"));
        let listener: Listener = Arc::new(move |_, _| log.say(name.clone()));
        b.unit_mut(id).events.listen(event, false, &listener);
    }
}

const BREAK: [BuffEvent; 7] = [
    BuffEvent::AbnormalFlagDirty,
    BuffEvent::BeforeTrySetEpZero,
    BuffEvent::EpBreakStart,
    BuffEvent::EpBreakFinish,
    BuffEvent::BeforeEpBreakFinish,
    BuffEvent::BeforeEpBreakStart,
    BuffEvent::TakeEpDamage,
];

fn water(b: &mut BattleController, [ally, other]: [f32; 2]) {
    let data = BuffData {
        life: LifeType::Limited,
        duration_key: Some("ep_break_duration".into()),
        alone: true,
        ..buff("ep_break_water", &[]).into()
    };
    let row = ElementBreak {
        ally,
        other,
        buffs: vec![data.key.clone()],
    };
    let run = Arc::make_mut(&mut b.running_game().run);
    run.stage.breaks = BTreeMap::from([(Element::Water, row)]);
    run.breaks.insert(data.key.clone(), data.into());
}

fn left(b: &BattleController, id: InstanceId) -> [Fp; 5] {
    ELEMENTS.map(|element| b.unit(id).ep.left(element))
}

fn whole(left: [i32; 5]) -> [Fp; 5] {
    left.map(Fp::from)
}

fn hurt(
    b: &mut BattleController,
    source: Option<InstanceId>,
    target: InstanceId,
    value: i32,
    force: bool,
) -> (bool, CancelReason, Fp) {
    let mut damage = b.element_damage(Fp::from(value), Element::Water, source, target);
    let applied = b.apply_modifier(target, &mut damage, force);
    (applied, damage.cancel_reason(), damage.real_delta)
}

fn has_left(b: &BattleController, BuffId { target, uid }: BuffId, time: Fp) -> bool {
    let ends = |by| b.unit(target).buffs.clone().shorten(uid, by);
    ends(time) && !ends(time - Fp::from_raw(1))
}

fn element_damage(fields: Value) -> Act {
    let mut all = json!({
        "_elementType": "WATER",
        "_sourceType": "BUFF_OWNER",
        "_targetType": "BUFF_OWNER",
        "_damageValueKey": "value",
        "_damageScaleKey": "scale",
        "_allowNoSourceDamage": false,
        "_isEnvDamage": false,
        "_calculateDamage": false,
    });
    all.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    act("ApplyFixedElementDamage", all).with("value", 95.)
}

fn shielded(hp: i32, es: i32) -> (BattleController, InstanceId, Log) {
    let (mut b, id, _) = neighbours();
    b.unit_mut(id).overwrite(Attribute::MaxHp, Fp::from(100));
    b.unit_mut(id).hp = Fp::from(hp);
    let node = json!({ "_targetType": "BUFF_OWNER", "_blackboardKey": "", "_maxEsRatio": 1. });
    assert!(run(&mut b, id, 0, &[act("SetCharacterMaxEs", node)]));
    b.unit_mut(id).es = Fp::from(es);
    let log = Log::default();
    hears(&mut b, "T", id, &[BuffEvent::EsOverZero], &log);
    (b, id, log)
}

fn changed(b: &mut BattleController, id: InstanceId, by: i32, flags: u32) -> [i32; 3] {
    let own = ObjectPtr::new(b, id);
    let amount = Fp::from(by.abs());
    let mut modifier = if by < 0 {
        let atk = AttackInfo::new(amount, DamageType::Pure, Fp::from(1));
        Modifier::damage(amount, &atk, None, own)
    } else {
        Modifier::heal(amount, None, own)
    };
    modifier.flags = flags;
    assert!(b.apply_modifier(id, &mut modifier, false));
    let unit = b.unit(id);
    [unit.hp, unit.es, modifier.real_delta].map(Fp::as_int)
}

fn owing(hp: i32, debt: i32, ratio: Fp) -> (BattleController, InstanceId, Log) {
    let (mut b, id, _) = neighbours();
    b.unit_mut(id).overwrite(Attribute::MaxHp, Fp::from(100));
    b.unit_mut(id).hp = Fp::from(hp);
    b.unit_mut(id).max_minus_hp_ratio = ratio;
    b.unit_mut(id).minus_hp = Fp::from(debt);
    let log = Log::default();
    hears(&mut b, "T", id, &[BuffEvent::BeforeTrySetHpZero], &log);
    (b, id, log)
}
