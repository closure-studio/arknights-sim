use super::ability_tests::{RANG, SPOT, captured_battle, input};
use super::buff_tests::{buff, flagged, run_for, struck, stunning};
use super::node_tests::{
    Act, New, always_next, atk_scale, consume, cost, create, damage, damage_scale, evade,
    finish_buff, give, heal, if_blocked, if_flies, if_not, is_consumer, learn, new, run_as,
    switch_mode, with,
};
use super::recovery_tests::hurt;
use super::side_tests::{DATA, advance_until, buffs, start};
use super::*;
use crate::engine::action::{BUFF, SourceType};
use crate::engine::context::{AttackInfo, Snapshot};
use crate::engine::{Attribute, Buff, Flag, InstanceId, Operation as Op, TickEvent};
use crate::entity::Character;
use crate::entity::{AbilityBuff, DamageType, Lists, OverrideType};
use crate::stage::{GridPosition, Input, Member, Operation};
use crate::trace::{Event, Record};
use std::collections::BTreeSet;
use std::sync::Arc;

type Hit = (u32, Option<u32>, bool, i64);
const HITS: [Hit; 53] = [
    (562, None, false, 7844757765728),
    (915, None, false, 7816840477888),
    (935, None, false, 7872675053568),
    (960, Some(1049624946), false, 7844757765728),
    (967, Some(1055121514), false, 7816840477888),
    (1011, None, false, 7872675053568),
    (1012, Some(1061212173), false, 7844757765728),
    (1019, Some(1063787352), false, 7816840477888),
    (1064, Some(1032827630), true, 7816840477888),
    (1071, Some(1065119773), false, 7788923190048),
    (1087, None, false, 7872675053568),
    (1116, Some(1065333766), false, 7844757765728),
    (1123, Some(1057749474), false, 7816840477888),
    (1163, None, false, 7872675053568),
    (1168, Some(1052934621), false, 7844757765728),
    (1175, Some(1045174409), true, 7844757765728),
    (1220, Some(1053702694), false, 7816840477888),
    (1227, Some(1015283059), true, 7816840477888),
    (1239, None, false, 7872675053568),
    (1272, Some(1062249312), false, 7844757765728),
    (1279, Some(1062483626), false, 7816840477888),
    (1296, Some(1048617847), false, 7788923190048),
    (1315, None, false, 7872675053568),
    (1324, Some(1059414791), false, 7844757765728),
    (1331, Some(1062770134), false, 7816840477888),
    (1348, Some(1057392273), false, 7788923190048),
    (1376, Some(1042396262), true, 7788923190048),
    (1383, Some(1061295761), false, 7761005902208),
    (1391, None, false, 7872675053568),
    (1400, Some(1063466956), false, 7844757765728),
    (1428, Some(1042401745), true, 7844757765728),
    (1435, Some(1030750931), true, 7844757765728),
    (1452, Some(1015641844), true, 7844757765728),
    (1467, None, false, 7872675053568),
    (1480, Some(1055138766), false, 7844757765728),
    (1487, Some(1058813119), false, 7816840477888),
    (1504, Some(1061309495), false, 7788923190048),
    (1532, Some(1045686397), false, 7761005902208),
    (1539, Some(1016626524), true, 7761005902208),
    (1543, None, false, 7872675053568),
    (1556, Some(1062758995), false, 7844757765728),
    (1584, Some(1063242822), false, 7816840477888),
    (1591, Some(1058673309), false, 7788923190048),
    (1608, Some(1060460339), false, 7761005902208),
    (1619, None, false, 7872675053568),
    (1636, Some(1059902916), false, 7844757765728),
    (1643, Some(1060304054), false, 7816840477888),
    (1660, Some(1050105895), false, 7788923190048),
    (1707, Some(1061187265), false, 7761005902208),
    (1707, Some(1060512858), false, 7733088614368),
    (1712, None, false, 7705171326528),
    (1759, None, false, 7677254038688),
    (1764, None, false, 7649336750848),
];

pub(super) fn passive(key: &str, event: BuffEvent, acts: Vec<Act>) -> AbilityBuff {
    with(buff(key, &[]), &[(event, acts)])
}

type Raw = Vec<(BuffEvent, Vec<Act>)>;

fn holding(mode: usize) -> Raw {
    vec![
        (BuffEvent::BuffStart, vec![switch_mode(Some(mode), false)]),
        (BuffEvent::BuffFinish, vec![switch_mode(None, false)]),
    ]
}

fn outliving(next: &str, start: Vec<Act>) -> Raw {
    let next = give("BUFF_OWNER", new(next, BuffEvent::BuffStart, start));
    vec![
        (BuffEvent::BeforeTrySetHpZero, vec![consume()]),
        (
            BuffEvent::PostTrySetHpZero,
            vec![is_consumer(), next, finish_buff()],
        ),
    ]
}

fn reborn(share: i32, next: &str) -> Raw {
    outliving(next, vec![heal(share as f32)])
}

pub(super) fn uids(b: &BattleController, id: InstanceId) -> Vec<u32> {
    b.unit(id).buffs.clone().begin_walk().to_vec()
}

pub(super) fn keyed(b: &BattleController, id: InstanceId, key: &str) -> Vec<u32> {
    let mut uids = uids(b, id);
    let buffs = &b.unit(id).buffs;
    uids.retain(|&uid| !buffs.is_finished(uid) && buffs.data(uid).unwrap().key == key);
    uids
}

fn acting(b: &BattleController, id: InstanceId) -> Vec<Lists> {
    let buffs = &b.unit(id).buffs;
    let acting = uids(b, id).into_iter().filter(|&uid| buffs.acts(uid));
    let lists = acting.filter_map(|uid| buffs.lists(uid).cloned());
    lists.filter(|lists| !lists.is_empty()).collect()
}

const BUBBLE: &str = "char_381_bubble";
const STEWARD: &str = "char_210_stward";

fn heal_in_flight() -> (BattleController, InstanceId, InstanceId) {
    let mut input = input(&[(SPOT, 1, (2, 2), 1), (BUBBLE, 4, (2, 3), 1)]);
    let spot = &mut input.squad[0];
    (spot.phase, spot.skill, spot.skill_level) = (1, 0, 1);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    assert!(b.switch_mode(ids[0], 1).unwrap());
    b.unit_mut(ids[1]).hp = Fp::from(100);
    let launched = |b: &BattleController| {
        let mut rows = b.trace().unwrap().iter();
        rows.any(|r| matches!(r.event, Event::Launch { .. }))
    };
    advance_until(&mut b, launched);
    (b, ids[0], ids[1])
}

fn arrivals(b: &mut BattleController, unit: u32) -> Vec<String> {
    let from = b.trace().unwrap().len();
    run_for(b, 10);
    let buffs = buffs(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match &r.event {
        Event::BuffOn {
            uid,
            buff: buff @ 1..,
        } if *uid == unit => {
            let (source, key) = buffs[buff];
            Some(format!("{key} of {source}"))
        }
        Event::Modify {
            uid, applied: 0, ..
        } if *uid == unit => Some("cancel".into()),
        Event::Modify {
            target_type: 0,
            uid,
            ..
        } if *uid == unit => Some("hp".into()),
        _ => None,
    });
    rows.collect()
}

pub(super) fn neighbours() -> (BattleController, InstanceId, InstanceId) {
    edited_neighbours(|_| {})
}

pub(crate) fn edited_neighbours(
    edit: impl FnOnce(&mut Run),
) -> (BattleController, InstanceId, InstanceId) {
    let mut input = input(&[("char_201_moeshd", 330, (3, 5), 3), (RANG, 690, (4, 5), 2)]);
    input.squad[0].phase = 1;
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_01-01", prefabs, &input).unwrap();
    edit(&mut run);
    let mut b = start(run);
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 700);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    (b, ids[0], ids[1])
}

fn started(
    b: &mut BattleController,
    act: impl FnOnce(&mut BattleController),
) -> Vec<(u32, String)> {
    let from = b.trace().unwrap().len();
    act(b);
    let buffs = buffs(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match r.event {
        Event::BuffOn {
            buff: buff @ 1.., ..
        } => Some((buff, buffs[&buff].1.to_owned())),
        _ => None,
    });
    rows.collect()
}

fn end_of_a_mode(kept: bool) -> (BattleController, InstanceId, Vec<String>) {
    let (mut b, croissant, _) = neighbours();
    if kept {
        let kept = reborn(1, "next");
        b.put(croissant, None, with(buff("kept", &[]), &kept));
    }
    let larger = buff("mode", &[(Attribute::MaxHp, Op::Multiplier, 99.)]);
    b.put(croissant, None, with(larger, &holding(1)));
    b.unit_mut(croissant).hp = Fp::from_raw(50000);
    let from = b.trace().unwrap().len();
    assert!(b.remove_buff_by_key(croissant, "mode"));
    let uid = b.instance_uid(croissant);
    let buffs = buffs(&b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match &r.event {
        Event::BuffOn {
            uid: on,
            buff: buff @ 1..,
        } if *on == uid => Some(format!("on {}", buffs[buff].1)),
        Event::BuffOff { uid: on, buff } if *on == uid => Some(format!("off {}", buffs[buff].1)),
        Event::HpZero { .. } => Some("zero".into()),
        Event::UnitState {
            uid: on,
            to: Character::DEAD,
            ..
        } if *on == uid => Some("die".into()),
        _ => None,
    });
    let rows = rows.collect();
    (b, croissant, rows)
}

fn returned(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<u32> {
    let from = b.trace().unwrap().len();
    act(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match r.event {
        Event::BuffOn { buff, .. } => Some(buff),
        _ => None,
    });
    rows.collect()
}

fn changes(
    b: &mut BattleController,
    id: InstanceId,
    act: impl FnOnce(&mut BattleController),
) -> Vec<String> {
    let (from, own) = (b.trace().unwrap().len(), b.instance_uid(id));
    act(b);
    let buffs = buffs(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match &r.event {
        Event::BuffOn {
            uid,
            buff: buff @ 1..,
        } if *uid == own => Some(format!("on {}", buffs[buff].1)),
        Event::BuffOff { uid, buff } if *uid == own => Some(format!("off {buff}")),
        Event::Hp { uid, after, .. } if *uid == own => Some(format!("hp {after}")),
        Event::HpZero { uid, .. } if *uid == own => Some("zero".into()),
        _ => None,
    });
    rows.collect()
}

fn hit(
    b: &mut BattleController,
    source: Option<InstanceId>,
    target: InstanceId,
    atk: i64,
    damage: DamageType,
) -> (i64, i64) {
    let from = b.trace().unwrap().len();
    struck(b, source, target, Fp::from_raw(atk), damage);
    let mut rows = b.trace().unwrap()[from..].iter();
    let hit = rows.find_map(|r| match r.event {
        Event::Modify {
            target_type: 0,
            amount,
            real,
            ..
        } => Some((amount, real)),
        _ => None,
    });
    hit.unwrap()
}

fn counts_as(
    b: &mut BattleController,
    (source, target): (InstanceId, InstanceId),
    damage: DamageType,
    atk: i32,
) -> bool {
    b.unit_mut(source).overwrite(Attribute::Atk, Fp::from(100));
    let hit = if damage == DamageType::Heal {
        let info = AttackInfo::new(b.unit(source).atk(), damage, Fp::from(1));
        crate::engine::Modifier::heal(
            b.unit(target).calculate(&info, None),
            Some(crate::engine::ObjectPtr::new(b, source)),
            crate::engine::ObjectPtr::new(b, target),
        )
    } else {
        b.test_damage(Some(source), target, damage, None, Fp::from(0), Fp::from(1))
    };
    let info = AttackInfo::new(Fp::from(atk), damage, Fp::from(1));
    hit.value() == b.unit(target).calculate(&info, None)
}

fn lethal(b: &mut BattleController, id: InstanceId) -> Vec<String> {
    changes(b, id, |b| {
        struck(b, None, id, Fp::from(99999), DamageType::Arts);
    })
}
