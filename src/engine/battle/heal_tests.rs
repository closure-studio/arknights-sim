use super::ability_tests::{SPOT, input, load};
use super::buff_tests::{buff, flagged, stunning};
use super::side_tests::{DATA, advance_until, start, targets};
use super::*;
use crate::engine::{Attribute, Buff, Flag, InstanceId, Operation, Shape};
use crate::entity::DamageType;
use crate::trace::Trace;

const BUBBLE: &str = "char_381_bubble";
const TUYE: &str = "char_402_tuye";

fn beside(skill: i32, tile: (i32, i32)) -> (BattleController, InstanceId, InstanceId) {
    let mut input = input(&[(SPOT, 1, (2, 2), 1), (BUBBLE, 4, tile, 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (skill, skill + 1);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut battle = start(run);
    advance_until(&mut battle, |b| b.operators().count() == 2);
    let ids: Vec<_> = battle.operators().map(|(id, _)| id).collect();
    assert!(battle.switch_mode(ids[0], 1).unwrap());
    (battle, ids[0], ids[1])
}

fn pair() -> (BattleController, InstanceId, InstanceId) {
    beside(0, (2, 3))
}

fn set_hp(battle: &mut BattleController, id: InstanceId, hp: Fp, max: i32) {
    let unit = battle.unit_mut(id);
    unit.overwrite(Attribute::MaxHp, Fp::from(max));
    unit.hp = hp;
}

fn heal(battle: &BattleController, id: InstanceId) -> Option<InstanceId> {
    let mut battle = battle.clone();
    let trigger = battle.unit(id).triggers[1].clone();
    let found = battle.search_trigger(&trigger, true);
    found.then(|| battle.trigger_target(&trigger)).flatten()
}

fn run_for(battle: &mut BattleController, frames: u32) {
    for _ in 0..frames {
        battle.on_tick(|_, _| {});
    }
}

fn log(battle: &BattleController, id: InstanceId, from: u32) -> Vec<(u32, String)> {
    let unit = battle.instance_uid(id);
    let word = |event: &Event| {
        Some(match *event {
            Event::UnitState { uid, from, to } if uid == unit => format!("{from}>{to}"),
            Event::Cast { uid, .. } if uid == unit => "cast".into(),
            Event::Effect { uid, .. } if uid == unit => "effect".into(),
            Event::Modify { target_type: 0, .. } => "hp".into(),
            Event::CastEnd { uid, reason, .. } if uid == unit => format!("end {reason}"),
            _ => return None,
        })
    };
    let records = battle.trace().unwrap().iter().filter(|r| r.frame > from);
    let words = records.filter_map(|r| Some((r.frame - from, word(&r.event)?)));
    words.collect()
}

pub(super) fn cast_at_bubble() -> (BattleController, InstanceId, InstanceId, u32) {
    let (mut b, spot, bubble) = pair();
    run_for(&mut b, 40);
    let max = b.unit(bubble).max_hp();
    b.unit_mut(bubble).hp = max - Fp::from(13);
    advance_until(&mut b, |b| b.part(spot, 1).cast.active);
    let frame = b.fixed_frame_cnt();
    let uids = [spot, bubble].map(|id| b.instance_uid(id));
    assert_eq!(targets(&b, uids[0]), [uids[1]]);
    (b, spot, bubble, frame)
}

fn words(expected: &[(u32, &str)]) -> Vec<(u32, String)> {
    let words = expected.iter().map(|&(frame, word)| (frame, word.into()));
    words.collect()
}

fn settled(b: &BattleController, from: u32) -> Vec<Event> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame > from);
    let rows = records.map(|r| r.event.clone());
    rows.filter(|e| matches!(e, Event::Hp { .. } | Event::Modify { target_type: 0, .. }))
        .collect()
}

fn tuye_casts() -> (BattleController, InstanceId, InstanceId, u32) {
    let input = input(&[(TUYE, 1, (1, 2), 1), (BUBBLE, 4, (2, 3), 1)]);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    run_for(&mut b, 40);
    b.unit_mut(ids[1]).hp = b.unit(ids[1]).max_hp() - Fp::from(13);
    let casts = |b: &BattleController| {
        b.unit(ids[0])
            .parts
            .iter()
            .map(|a| b.ability(a))
            .any(|a| a.cast.active)
    };
    advance_until(&mut b, casts);
    let frame = b.fixed_frame_cnt();
    (b, ids[0], ids[1], frame)
}
